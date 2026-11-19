//! The price search on a state file (`src/server/search.ts`, `src/lib/search-sql.ts`): the stores in the area, every
//! matching price with the price that counts after sales, your discounts and tax, compared with the typical price
//! nearby, sorted, grouped and counted as today's SQL does. The result is the same JSON the search API returns, so the
//! two can be compared row for row.
//!
//! The state file is the state lock: only its stores are read. Every matching row is found; `limit` only trims what's
//! returned (none returns them all).
//!
//! Product merges come with the state file: each item's product key is already the one it was merged into.
//!
//! Drive-time areas, drive minutes and the Drive sort take the roads from the caller (`Roads`, which the phone answers
//! with `route`); `search` alone has none.
//!
//! Not here yet: user-reported prices (none exist today). A drawn shape grown by miles is measured to its edges on a flat local
//! projection, and a shape's centre is near PostGIS's `ST_PointOnSurface`, not the same point.

use model::{Eligibility, Form, License, PotencyUnit, ProductType, Service, Source, StrainType};
use normalize::pg::{fast_round, round_f, Dec};
use pack::{tri_of, ArchivedStateFile, NONE, NO_TIME};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// FxHash (rustc's): the search's own maps are keyed by small numbers it made itself, so they don't need SipHash's
/// guard against chosen keys. No map's iteration order reaches the answer (facets keep first-seen order and sort by
/// count; medians and terpenes are sorted).
#[derive(Default, Clone, Copy)]
struct Fx(u64);

impl Fx {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Fx {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(b));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
}

type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;
type FxSet<K> = HashSet<K, BuildHasherDefault<Fx>>;

pub mod query;
pub mod shape;

pub const MILES: f64 = 1609.344;
const DAY_MS: f64 = 86_400_000.0;

#[derive(Debug)]
pub struct SearchError(pub String);

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SearchError {}

fn err<T>(m: impl Into<String>) -> Result<T, SearchError> {
    Err(SearchError(m.into()))
}

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "type")]
pub enum Geometry {
    Point { coordinates: Vec<f64> },
    MultiPoint { coordinates: Vec<Vec<f64>> },
    Polygon { coordinates: Vec<Vec<Vec<f64>>> },
    MultiPolygon { coordinates: Vec<Vec<Vec<Vec<f64>>>> },
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Filters {
    pub product_types: Option<Vec<String>>,
    pub sizes_g: Option<Vec<f64>>,
    pub text: Option<String>,
    pub brand: Option<String>,
    pub forms: Option<Vec<String>>,
    pub strain_types: Option<Vec<String>>,
    pub infused: Option<String>,
    pub min_thc_pct: Option<f64>,
    pub max_price: Option<f64>,
    /// Prices under this aren't offers (the phone sets $1: some menus list placeholder items at $0.01).
    pub min_price: Option<f64>,
    pub max_price_per_g: Option<f64>,
    pub on_sale_only: Option<bool>,
    pub license: Option<String>,
    pub hide_flagged: Option<bool>,
    pub store_ids: Option<Vec<u32>>,
    pub exclude_store_ids: Option<Vec<u32>>,
    /// Products by key (the merged key, or "item:<id>" for one with none): a price tracker's one product.
    pub product_keys: Option<Vec<String>>,
    pub brands: Option<Vec<String>>,
    pub exclude_brands: Option<Vec<String>>,
    pub services: Option<Vec<String>>,
    pub terpenes: Option<Vec<String>>,
    pub deal_kinds: Option<Vec<String>>,
    pub flower_kinds: Option<Vec<String>>,
    pub exclude_flower_kinds: Option<Vec<String>>,
    pub tiers: Option<Vec<String>>,
    pub open_now: Option<bool>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Discount {
    pub store_id: Option<u32>,
    pub brand: Option<String>,
    pub pct: f64,
}

fn default_sort() -> String {
    "price_per_g".into()
}

fn default_basis() -> String {
    "best".into()
}

/// The search API's body (`SearchBody`).
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    pub area: Option<Geometry>,
    #[serde(default)]
    pub areas: Vec<Geometry>,
    #[serde(default)]
    pub travel_miles: f64,
    pub travel_minutes: Option<f64>,
    pub nearest: Option<usize>,
    pub state: Option<String>,
    pub q: Option<String>,
    #[serde(default)]
    pub filters: Filters,
    #[serde(default = "default_sort")]
    pub sort: String,
    #[serde(default)]
    pub sort_desc: bool,
    #[serde(default)]
    pub group: bool,
    #[serde(default = "default_basis")]
    pub price_basis: String,
    #[serde(default)]
    pub discounts: Vec<Discount>,
    #[serde(default)]
    pub eligibility: Vec<String>,
    #[serde(default)]
    pub drive_times: bool,
    /// Where drive times are measured from; the first area's centre when none.
    pub drive_from: Option<LatLonIn>,
    pub limit: Option<usize>,
    /// The phone's search: each store with only what the phone reads (id, name, city, place, miles, drive minutes,
    /// matches, best price per gram and its deals), not its listings, events, hours, flags or contact details.
    #[serde(default)]
    pub lean: bool,
    /// Each step's time comes back as the last warning ("Step times: ..."), for measuring on a phone, which has no
    /// `POTHOLE_SEARCH_TIMES` to set.
    #[serde(default)]
    pub times: bool,
}

#[derive(Deserialize, Debug, Clone, Copy)]
pub struct LatLonIn {
    pub lat: f64,
    pub lon: f64,
}

/// The roads, for drive-time areas and drive minutes (`route`, through whatever the caller has). Points are
/// longitude, latitude.
pub trait Roads {
    /// The area reachable within `minutes` of driving from a point, as Polygon and MultiPolygon geometries.
    fn isochrone(&self, from: (f64, f64), minutes: f64) -> Result<Vec<Geometry>, String>;
    /// Drive minutes from a point to each target, None where no road route was found.
    fn minutes_from(&self, from: (f64, f64), targets: &[(f64, f64)]) -> Result<Vec<Option<f64>>, String>;
}

/// `samplePoints` in `src/lib/geo.ts`: a few points of a shape to start drive-time areas from: a pin itself, or each
/// polygon's average point and points spaced along its outer ring, `max` in all.
fn sample_points(g: &Geometry, max: usize) -> Vec<(f64, f64)> {
    let rings: Vec<&Vec<Vec<f64>>> = match g {
        Geometry::Point { coordinates: c } => return vec![(c[0], c[1])],
        Geometry::MultiPoint { coordinates } => return coordinates.iter().take(max).map(|c| (c[0], c[1])).collect(),
        Geometry::Polygon { coordinates } => coordinates.first().into_iter().collect(),
        Geometry::MultiPolygon { coordinates } => coordinates.iter().filter_map(|p| p.first()).collect(),
    };
    let mut out = Vec::new();
    for ring in &rings {
        let n = ring.len().saturating_sub(1);
        if n < 3 {
            continue;
        }
        let mid = ring[..n].iter().fold((0.0, 0.0), |a, c| (a.0 + c[0] / n as f64, a.1 + c[1] / n as f64));
        out.push(mid);
        let step = (n / ((max - 1) / rings.len()).max(1)).max(1);
        let mut i = 0;
        while i < n && out.len() < max {
            out.push((ring[i][0], ring[i][1]));
            i += step;
        }
    }
    out.truncate(max);
    out
}

/// One part of the area: a pin, or a drawn polygon (outer ring, then holes; lon, lat).
enum Part {
    Pin(f64, f64),
    Shape(Vec<Vec<[f64; 2]>>),
}

fn parts(shapes: &[Geometry]) -> Vec<Part> {
    let ring = |r: &Vec<Vec<f64>>| r.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>();
    let mut out = Vec::new();
    for s in shapes {
        match s {
            Geometry::Point { coordinates: c } => out.push(Part::Pin(c[0], c[1])),
            Geometry::MultiPoint { coordinates } => out.extend(coordinates.iter().map(|c| Part::Pin(c[0], c[1]))),
            Geometry::Polygon { coordinates } => out.push(Part::Shape(coordinates.iter().map(ring).collect())),
            Geometry::MultiPolygon { coordinates } => {
                out.extend(coordinates.iter().map(|p| Part::Shape(p.iter().map(ring).collect())));
            }
        }
    }
    out
}

/// Metres between two points on the WGS 84 ellipsoid, as PostGIS measures geography.
pub fn metres(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    use geographiclib_rs::{Geodesic, InverseGeodesic};
    static G: std::sync::LazyLock<Geodesic> = std::sync::LazyLock::new(Geodesic::wgs84);
    let d: f64 = G.inverse(lat1, lon1, lat2, lon2);
    d
}

fn in_ring(lon: f64, lat: f64, ring: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let mut j = ring.len().wrapping_sub(1);
    for i in 0..ring.len() {
        let ([xi, yi], [xj, yj]) = (ring[i], ring[j]);
        if (yi > lat) != (yj > lat) && lon < (xj - xi) * (lat - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// A point inside a polygon (outer ring, then holes; longitude, latitude).
pub fn in_shape(lon: f64, lat: f64, rings: &[Vec<[f64; 2]>]) -> bool {
    rings.first().is_some_and(|o| in_ring(lon, lat, o)) && !rings.iter().skip(1).any(|h| in_ring(lon, lat, h))
}

/// Metres from a point to the nearest edge of a shape, on a flat local projection.
fn metres_to_edge(lon: f64, lat: f64, rings: &[Vec<[f64; 2]>]) -> f64 {
    let kx = 111_320.0 * lat.to_radians().cos();
    let ky = 110_540.0;
    let mut best = f64::INFINITY;
    for r in rings {
        for w in r.windows(2) {
            let (ax, ay) = ((w[0][0] - lon) * kx, (w[0][1] - lat) * ky);
            let (bx, by) = ((w[1][0] - lon) * kx, (w[1][1] - lat) * ky);
            let (dx, dy) = (bx - ax, by - ay);
            let t = if dx != 0.0 || dy != 0.0 { (-(ax * dx + ay * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0) } else { 0.0 };
            best = best.min((ax + t * dx).hypot(ay + t * dy));
        }
    }
    best
}

/// A point inside a drawn shape for its distances: the outer ring's average point when that's inside, else the
/// middle of the widest crossing at that latitude.
fn point_on(rings: &[Vec<[f64; 2]>]) -> (f64, f64) {
    let outer = &rings[0];
    let n = outer.len().max(1) as f64;
    let (lon, lat) = (outer.iter().map(|p| p[0]).sum::<f64>() / n, outer.iter().map(|p| p[1]).sum::<f64>() / n);
    if in_shape(lon, lat, rings) {
        return (lon, lat);
    }
    let mut xs: Vec<f64> = Vec::new();
    for w in outer.windows(2) {
        let ([x1, y1], [x2, y2]) = (w[0], w[1]);
        if (y1 > lat) != (y2 > lat) {
            xs.push(x1 + (lat - y1) / (y2 - y1) * (x2 - x1));
        }
    }
    xs.sort_by(f64::total_cmp);
    let best = xs.chunks(2).filter(|c| c.len() == 2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
    best.map_or((outer[0][0], outer[0][1]), |c| ((c[0] + c[1]) / 2.0, lat))
}

/// `textWords`: the text as words matched on their own, a plural also matching the singular.
fn text_words(text: Option<&str>) -> Vec<String> {
    const GENERIC: [&str; 7] = ["cannabis", "marijuana", "weed", "marihuana", "product", "products", "dispensary"];
    text.unwrap_or("")
        .to_lowercase()
        .split(|c: char| normalize::js::is_space(c) || c == '-')
        .filter(|w| !w.is_empty() && !GENERIC.contains(w))
        .map(|w| {
            let n = normalize::js::len16(w);
            if n > 3 && w.ends_with('s') && !w.ends_with("ss") { w[..w.len() - 1].to_owned() } else { w.to_owned() }
        })
        .collect()
}

/// For each of `words`, the texts (string ids, as bits) with it inside one of their words, from the state file's word
/// index: what `text ILIKE '%word%'` matches, since a word has no spaces. The index's (text, word) pairs are read once
/// for up to eight typed words together, and only the word column until a pair matches.
fn texts_with(f: &ArchivedStateFile, words: &[String]) -> Vec<Vec<u64>> {
    let ix = &f.text;
    let mut bits = vec![vec![0u64; f.strings.ends.len().div_ceil(64)]; words.len()];
    for (n, some) in words.chunks(8).enumerate() {
        // Which of the typed words each of the file's words holds, a bit each.
        let holds: Vec<u8> = (0..ix.words.ends.len() as u32)
            .map(|i| {
                let w = ix.words.get(i);
                some.iter().enumerate().fold(0u8, |m, (k, typed)| if w.contains(typed.as_str()) { m | 1 << k } else { m })
            })
            .collect();
        if holds.iter().all(|m| *m == 0) {
            continue;
        }
        for (pair, w) in ix.word.iter().enumerate() {
            let m = holds[w.to_native() as usize];
            if m == 0 {
                continue;
            }
            let t = ix.text[pair].to_native() as usize;
            for k in 0..some.len() {
                if m & (1 << k) != 0 {
                    bits[n * 8 + k][t / 64] |= 1 << (t % 64);
                }
            }
        }
    }
    bits
}

fn has_text(bits: &[u64], id: u32) -> bool {
    id != NONE && bits.get(id as usize / 64).is_some_and(|b| (b >> (id % 64)) & 1 == 1)
}

fn type_text(code: u8) -> Option<&'static str> {
    ProductType::from_code(code).map(ProductType::text)
}

fn is_weight_type(code: u8) -> bool {
    matches!(
        ProductType::from_code(code),
        Some(ProductType::Flower | ProductType::PreRolls | ProductType::InfusedPreRolls | ProductType::Concentrates | ProductType::VapePens)
    )
}

fn is_dose_type(code: u8) -> bool {
    matches!(ProductType::from_code(code), Some(ProductType::Edibles | ProductType::Drinks))
}

/// The package's THC in mg: for edibles and drinks, the total their name gives ("100mg | 10ct"), else the source's;
/// for other types, the source's.
fn dose_mg(f: &pack::ArchivedStateFile, item: usize, ty: u8) -> Option<f64> {
    let stored = opt(f.items.thc_mg[item].to_native());
    if !is_dose_type(ty) {
        return stored;
    }
    normalize::dose::package_mg(f.strings.get(f.items.name[item].to_native())).or(stored)
}

fn opt(x: f64) -> Option<f64> {
    (!x.is_nan()).then_some(x)
}

fn num(x: Option<f64>) -> Value {
    x.filter(|v| v.is_finite()).map_or(Value::Null, |v| json!(v))
}

fn iso(ms: i64) -> Value {
    if ms == NO_TIME { Value::Null } else { Value::String(normalize::deals::iso(ms)) }
}

/// `percentile_cont(0.5)` over values sorted ascending.
fn median(sorted: &[f64]) -> f64 {
    let pos = 0.5 * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    if lo == hi { sorted[lo] } else { sorted[lo] + (pos - lo as f64) * (sorted[hi] - sorted[lo]) }
}

/// A column's comparison: ascending (or turned round), rows without a value last either way.
fn col(a: Option<f64>, b: Option<f64>, desc: bool) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => {
            if desc {
                y.total_cmp(&x)
            } else {
                x.total_cmp(&y)
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn asc(a: Option<f64>, b: Option<f64>) -> Ordering {
    col(a, b, false)
}

/// A store in the area.
struct AreaStore {
    row: u32,
    miles: f64,
    tax_all: f64,
    tax_med: f64,
    tax_rec: f64,
    tax_included: bool,
    elig_pct: f64,
    open_now: Option<bool>,
    drive_min: Option<f64>,
}

/// One price row that passes the filters (the SQL's `m`), with what grouping, the facets and the usual sorts need.
/// The rest (`Extra`) is worked out only for the rows shown and for the sorts that use it: a whole state is hundreds
/// of thousands of rows, and a small row keeps the walk in cache.
struct Row {
    price: u32,
    item: u32,
    store: usize,
    disc_pct: f64,
    eff: f64,
    eff_ppg: Option<f64>,
    eff_per100: Option<f64>,
    /// The facet choices it meets, a bit each: type, form, strain, brand, store, flower kind, shelf, size.
    fm: u8,
}

/// Every facet choice met.
const FM_ALL: u8 = 0xFF;
/// What a row's price comes to beyond `Row`, worked out from it (`extra` in `run`).
struct Extra {
    tax_rate: f64,
    after_tax: f64,
    typ_ppg: Option<f64>,
    typ_per100: Option<f64>,
    off_pct: f64,
    vs_typical: Option<f64>,
    age_h: f64,
    deal_score: f64,
}

const FM_TYPE: usize = 0;
const FM_FORM: usize = 1;
const FM_STRAIN: usize = 2;
const FM_BRAND: usize = 3;
const FM_STORE: usize = 4;
const FM_KIND: usize = 5;
const FM_TIER: usize = 6;
/// The size chosen (Joseph: the sizes under a type, per state): counted like the other facets, so the Size choices
/// show every size the area sells for the chosen type.
const FM_SIZE: usize = 7;

/// The medians a search compares prices with ("typical prices nearby"): price per gram by type and size, by type, form
/// and size, and price per 100 mg THC by type.
struct Typical {
    by_size: FxMap<(u8, u64), f64>,
    by_form: FxMap<(u8, u8, u64), f64>,
    per100: FxMap<u8, f64>,
}

/// The medians the rows shown read: their types, and their type and size pairs.
struct Need {
    types: [bool; 256],
    sizes: FxSet<(u8, u64)>,
}

/// What an item's price per 100 mg THC is worked out from: its type, THC and THCa, whether they're percents, and for
/// an edible or a drink the package's THC in mg.
struct Dose {
    ty: u8,
    thc: Option<f64>,
    thca: Option<f64>,
    percent: bool,
    mg: Option<f64>,
}

/// The search's sorts, read from the body's text once (the rows are compared many times).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Price,
    AfterTax,
    Per100,
    Distance,
    DistanceThenPrice,
    Drive,
    DealScore,
    Store,
    Product,
    Size,
    Thc,
    PpgThc,
    Source,
    /// Price per gram, and any sort not known.
    Ppg,
}

impl SortBy {
    fn of(sort: &str) -> SortBy {
        match sort {
            "price" | "price_then_distance" => SortBy::Price,
            "after_tax" => SortBy::AfterTax,
            "price_per_100mg_thc" => SortBy::Per100,
            "distance" => SortBy::Distance,
            "distance_then_price" => SortBy::DistanceThenPrice,
            "drive" => SortBy::Drive,
            "deal_score" => SortBy::DealScore,
            "store" => SortBy::Store,
            "product" => SortBy::Product,
            "size" => SortBy::Size,
            "thc" => SortBy::Thc,
            "price_per_g_thc" => SortBy::PpgThc,
            "source" => SortBy::Source,
            _ => SortBy::Ppg,
        }
    }
}

/// `a.to_lowercase().cmp(&b.to_lowercase())` without making the two texts, for the Store and Product sorts.
fn lower_cmp(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.bytes().map(|c| c.to_ascii_lowercase()).cmp(b.bytes().map(|c| c.to_ascii_lowercase()));
    }
    // A capital sigma's lower case depends on where it is in its word, which only `str::to_lowercase` looks at.
    if a.contains('\u{3a3}') || b.contains('\u{3a3}') {
        return a.to_lowercase().cmp(&b.to_lowercase());
    }
    a.chars().flat_map(char::to_lowercase).cmp(b.chars().flat_map(char::to_lowercase))
}

/// The first `k` of `v` in `cmp`'s order, in that order: what sorting all of `v` and cutting it at `k` gives (no two
/// rows compare equal), without sorting the rest.
fn first_k<F: Fn(usize, usize) -> Ordering>(mut v: Vec<usize>, k: usize, cmp: &F) -> Vec<usize> {
    if k == 0 {
        return Vec::new();
    }
    if k < v.len() {
        v.select_nth_unstable_by(k - 1, |a, b| cmp(*a, *b));
        v.truncate(k);
    }
    v.sort_unstable_by(|a, b| cmp(*a, *b));
    v
}

/// A store's deals still running at `now`, by title, as the search's store list gives them. The phone's search
/// (`lean`) leaves them out of its list; its Deals screen asks for them here when it opens.
pub fn store_deals(f: &ArchivedStateFile, store_row: usize, now: i64) -> Vec<Value> {
    let (s, strings) = (&f.stores, &f.strings);
    let run = &s.deals[store_row];
    let run = run.start.to_native() as usize..(run.start.to_native() + run.len.to_native()) as usize;
    let mut deals: Vec<&pack::ArchivedDeal> = f.deals[run].iter().filter(|d| d.ends_at.to_native() == NO_TIME || d.ends_at.to_native() > now).collect();
    deals.sort_by(|a, b| strings.get(a.title.to_native()).cmp(strings.get(b.title.to_native())));
    deals
        .iter()
        .map(|d| {
            let elig: Vec<&str> = Eligibility::ALL.iter().filter(|e| d.eligibility.to_native() & (1 << (e.code() - 1)) != 0).map(|e| e.text()).collect();
            let days: Vec<u8> = (0..7).filter(|x| d.weekdays & (1 << x) != 0).collect();
            json!({
                "title": strings.get(d.title.to_native()),
                "kind": model::DealKind::from_code(d.kind).map(model::DealKind::text),
                "discountLabel": strings.opt(d.discount_label.to_native()),
                "pct": num(opt(d.pct.to_native())),
                "eligibility": elig,
                "weekdays": days,
                "endsAt": iso(d.ends_at.to_native()),
                "source": Source::from_code(d.source).map_or("", Source::text),
                "detail": strings.opt(d.detail.to_native()),
            })
        })
        .collect()
}

/// The hours of the store in row `i` of a state file; None when it has none.
pub fn store_hours(f: &ArchivedStateFile, i: usize) -> Option<model::WeekHours> {
    let s = &f.stores;
    let closed = s.closed_days[i];
    if closed == 0xFF {
        return None;
    }
    let mut days: [Option<Vec<model::Span>>; 7] = Default::default();
    for (d, day) in days.iter_mut().enumerate() {
        if closed & (1 << d) != 0 {
            *day = Some(vec![]);
        }
    }
    let r = &s.hours[i];
    let (start, len) = (r.start.to_native() as usize, r.len.to_native() as usize);
    for sp in &f.spans[start..start + len] {
        days[sp.day as usize].get_or_insert_with(Vec::new).push(model::Span { open: sp.open.to_native(), close: sp.close.to_native() });
    }
    Some(model::WeekHours { days })
}

/// Whether a store's prices include tax: one of its listings says "out the door" or flags taxes as included.
pub fn store_tax_included(f: &ArchivedStateFile, i: usize) -> bool {
    let r = &f.stores.listings[i];
    let (start, len) = (r.start.to_native() as usize, r.len.to_native() as usize);
    f.listings[start..start + len].iter().any(|l| tri_of(l.says_out_the_door) == Some(true) || tri_of(l.taxes_included_flag) == Some(true))
}

/// Runs a search on a state file at `now` (ms since 1970), with no roads: no drive-time areas or drive minutes.
pub fn search(f: &ArchivedStateFile, b: &Query, now: i64) -> Result<Value, SearchError> {
    search_with(f, b, now, None)
}

/// One matching offer (`matches`): its price and item rows, its store's row, and the price that counts with its price
/// per gram and per 100 mg THC.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub price: u32,
    pub item: u32,
    pub store: u32,
    pub eff: f64,
    pub eff_ppg: Option<f64>,
    pub eff_per100: Option<f64>,
}

/// Every offer a search matches, without sorting, grouping or the rows' JSON: what a price tracker counts.
pub fn matches(f: &ArchivedStateFile, b: &Query, now: i64, roads: Option<&dyn Roads>) -> Result<Vec<Hit>, SearchError> {
    let mut hits = Vec::new();
    run(f, b, now, roads, Some(&mut hits))?;
    Ok(hits)
}

/// `search` with the roads for drive-time areas, drive minutes and the Drive sort.
pub fn search_with(f: &ArchivedStateFile, b: &Query, now: i64, roads: Option<&dyn Roads>) -> Result<Value, SearchError> {
    run(f, b, now, roads, None)
}

/// The search; with `hits`, it stops once the matching offers are known and gives them there.
fn run(f: &ArchivedStateFile, b: &Query, now: i64, roads: Option<&dyn Roads>, hits: Option<&mut Vec<Hit>>) -> Result<Value, SearchError> {
    // POTHOLE_SEARCH_TIMES=1 prints how long each step takes.
    let t0 = std::time::Instant::now();
    let timed = std::env::var_os("POTHOLE_SEARCH_TIMES").is_some();
    let laps: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
    let lap = |label: &str| {
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if timed {
            eprintln!("search: {label} at {ms:.1} ms");
        }
        if b.times {
            laps.borrow_mut().push(format!("{label} {ms:.0}"));
        }
    };
    // Free text fills the filters the body leaves unset, and the sort when the body keeps the default.
    let with_q;
    let b = match b.q.as_deref().filter(|q| !q.is_empty()) {
        Some(q) => {
            let parsed = query::parse(q);
            let mut nb = b.clone();
            if let Some(sort) = parsed.sort.clone()
                && b.sort == "price_per_g"
            {
                nb.sort = sort;
            }
            nb.filters = parsed.under(&b.filters);
            with_q = nb;
            &with_q
        }
        None => b,
    };
    let st = model::State::from_code(f.state).ok_or_else(|| SearchError("the state file has no state".into()))?;
    if let Some(s) = &b.state
        && !s.eq_ignore_ascii_case(st.usps())
    {
        return err(format!("State {} is not loaded", s.to_uppercase()));
    }
    let shapes: Vec<Geometry> = b.area.iter().cloned().chain(b.areas.iter().cloned()).collect();
    if shapes.is_empty() {
        return err("Drop a pin or draw an area on the map first.");
    }
    let only_pins = shapes.iter().all(|s| matches!(s, Geometry::Point { .. } | Geometry::MultiPoint { .. }));
    if only_pins && b.travel_miles <= 0.0 && b.travel_minutes.is_none_or(|m| m <= 0.0) && b.nearest.is_none() {
        return err("A pin needs a travel distance, a drive time or a number of nearest stores");
    }
    // Drive-time areas: what's reachable in the minutes from a few points of each shape, on top of the shapes.
    let mut drive_areas: Vec<Geometry> = Vec::new();
    if let Some(minutes) = b.travel_minutes.filter(|m| *m > 0.0) {
        let Some(roads) = roads else { return err("Drive-time areas need a routing server") };
        for s in &shapes {
            for p in sample_points(s, if matches!(s, Geometry::Point { .. }) { 1 } else { 6 }) {
                drive_areas.extend(roads.isochrone(p, minutes).map_err(|e| SearchError(format!("Drive-time area: {e}")))?);
            }
        }
    }
    let reach: Vec<Vec<Vec<[f64; 2]>>> = parts(&drive_areas)
        .into_iter()
        .filter_map(|p| match p {
            Part::Shape(r) => Some(r),
            Part::Pin(..) => None,
        })
        .collect();
    let parts = parts(&shapes);
    let centers: Vec<(f64, f64)> = parts
        .iter()
        .map(|p| match p {
            Part::Pin(lon, lat) => (*lon, *lat),
            Part::Shape(r) => point_on(r),
        })
        .collect();
    let s = &f.stores;
    let strings = &f.strings;
    let n_stores = s.id.len();
    let lat = |i: usize| s.lat[i].to_native();
    let lon = |i: usize| s.lon[i].to_native();
    let nearest_m = |i: usize| centers.iter().map(|(clon, clat)| metres(lat(i), lon(i), *clat, *clon)).fold(f64::INFINITY, f64::min);
    let outline: Vec<Vec<Vec<[f64; 2]>>> =
        f.outline.iter().map(|p| p.iter().map(|r| r.iter().map(|x| [x[0].to_native(), x[1].to_native()]).collect()).collect()).collect();
    let in_state = |i: usize| outline.is_empty() || outline.iter().any(|p| in_shape(lon(i), lat(i), p));
    let r_m = b.travel_miles * MILES;
    let covers = |i: usize| {
        parts.iter().any(|p| match p {
            Part::Pin(plon, plat) => r_m > 0.0 && metres(lat(i), lon(i), *plat, *plon) <= r_m,
            Part::Shape(rings) => in_shape(lon(i), lat(i), rings) || (r_m > 0.0 && metres_to_edge(lon(i), lat(i), rings) <= r_m),
        }) || reach.iter().any(|r| in_shape(lon(i), lat(i), r))
    };
    let by_store_id = |a: &(u32, f64, f64), b: &(u32, f64, f64)| a.1.total_cmp(&b.1).then(s.id[a.0 as usize].to_native().cmp(&s.id[b.0 as usize].to_native()));
    let mut area: Vec<(u32, f64, f64)> = Vec::new();
    if let Some(n) = b.nearest {
        area = (0..n_stores).map(|i| { let d = nearest_m(i); (i as u32, d, round_f(d / MILES, 1)) }).collect();
        area.sort_by(by_store_id);
        area.truncate(n);
    } else {
        for i in 0..n_stores {
            if covers(i) && in_state(i) {
                let d = nearest_m(i);
                area.push((i as u32, d, round_f(d / MILES, 1)));
            }
        }
        area.sort_by(|a, b| a.2.total_cmp(&b.2).then(by_store_id(a, b)));
    }

    lap("before per-store extras");
    // ---- per-store extras: hours, drive minutes, tax, deals you qualify for ----
    let mut warnings: Vec<String> = Vec::new();
    let mut drive: Vec<Option<f64>> = vec![None; area.len()];
    if (b.drive_times || b.sort == "drive") && !area.is_empty() {
        let from = b.drive_from.map_or(centers[0], |p| (p.lon, p.lat));
        let targets: Vec<(f64, f64)> = area.iter().map(|&(row, ..)| (lon(row as usize), lat(row as usize))).collect();
        match roads.map(|r| r.minutes_from(from, &targets)) {
            Some(Ok(m)) if m.len() == targets.len() => drive = m,
            Some(Ok(_)) => warnings.push("Drive times not available: the routing server's answer was short".into()),
            Some(Err(e)) => warnings.push(format!("Drive times not available: {e}")),
            None => warnings.push("Drive times not available: no routing server".into()),
        }
    }
    lap("drive times done");
    let eligibility: Vec<Eligibility> = b.eligibility.iter().filter_map(|e| Eligibility::from_text(e)).collect();
    let run_of = |r: &pack::ArchivedRun| r.start.to_native() as usize..(r.start.to_native() + r.len.to_native()) as usize;
    let hours_of = |i: usize| store_hours(f, i);
    let tz_of = |i: usize| strings.opt(s.timezone[i].to_native());
    let deals_of = |i: usize| f.deals[run_of(&s.deals[i])].iter().filter(|d| d.ends_at.to_native() == NO_TIME || d.ends_at.to_native() > now);
    let listings_of = |i: usize| &f.listings[run_of(&s.listings[i])];
    let mut stores: Vec<AreaStore> = Vec::new();
    for (k, &(row, _, miles)) in area.iter().enumerate() {
        let i = row as usize;
        let drive_min = drive[k];
        let city = strings.get(s.city[i].to_native()).to_lowercase();
        let (mut all, mut med, mut rec) = (0.0, 0.0, 0.0);
        for t in f.tax.iter() {
            let tc = strings.get(t.city.to_native());
            if !tc.is_empty() && tc.to_lowercase() != city {
                continue;
            }
            let rate = t.rate.to_native();
            match strings.get(t.applies_to.to_native()) {
                "all" => {
                    all += rate;
                    med += rate;
                    rec += rate;
                }
                "medical" => med += rate,
                "recreational" => rec += rate,
                _ => {}
            }
        }
        let tax_included = store_tax_included(f, i);
        let hours = hours_of(i);
        let open_now = normalize::hours::is_open_at(hours.as_ref(), tz_of(i), now as f64);
        let elig_pct = if eligibility.is_empty() || b.price_basis != "best" {
            0.0
        } else {
            let dow = normalize::hours::local_parts(now as f64, tz_of(i).unwrap_or("America/Chicago")).map_or(0, |p| p.dow);
            deals_of(i)
                .filter(|d| opt(d.pct.to_native()).is_some_and(|p| p != 0.0))
                .filter(|d| eligibility.iter().any(|e| d.eligibility.to_native() & (1 << (e.code() - 1)) != 0))
                .filter(|d| d.weekdays == 0 || d.weekdays & (1 << dow) != 0)
                .map(|d| d.pct.to_native())
                .fold(0.0, f64::max)
        };
        stores.push(AreaStore { row, miles, tax_all: all, tax_med: med, tax_rec: rec, tax_included, elig_pct, open_now, drive_min });
    }
    let pick: Vec<usize> = (0..stores.len()).filter(|&k| b.filters.open_now != Some(true) || stores[k].open_now == Some(true)).collect();

    lap("before the prices");
    // ---- typical prices nearby: medians at the stores searched ----
    // Worked out after the prices are walked, and only for the types and sizes of the rows shown (every one for the
    // Deal sort, which ranks all the rows by them): a median nobody reads still costs every price in the area.
    let it = &f.items;
    let p = &f.prices;
    let item_run = |row: u32| run_of(&s.items[row as usize]);
    let price_run = |item: usize| run_of(&it.prices[item]);
    fn medians<K: std::hash::Hash + Eq>(m: FxMap<K, Vec<f64>>, least: usize) -> FxMap<K, f64> {
        m.into_iter()
            .filter(|(_, v)| v.len() >= least)
            .map(|(k, mut v)| {
                v.sort_by(f64::total_cmp);
                let med = median(&v);
                (k, med)
            })
            .collect()
    }
    let typical = |need: Option<&Need>| -> Typical {
        let mut by_tw: FxMap<(u8, u64), Vec<f64>> = FxMap::default();
        let mut by_tfw: FxMap<(u8, u8, u64), Vec<f64>> = FxMap::default();
        let mut by_t100: FxMap<u8, Vec<f64>> = FxMap::default();
        for &k in &pick {
            for item in item_run(stores[k].row) {
                let ty = it.product_type[item];
                if need.is_some_and(|n| !n.types[ty as usize]) {
                    continue;
                }
                for pr in price_run(item) {
                    if p.auto_flags[pr].len.to_native() != 0 {
                        continue;
                    }
                    let w = p.weight_g[pr].to_native();
                    if let Some(ppg) = opt(p.price_per_g[pr].to_native())
                        && !w.is_nan()
                        && need.is_none_or(|n| n.sizes.contains(&(ty, w.to_bits())))
                    {
                        by_tw.entry((ty, w.to_bits())).or_default().push(ppg);
                        if it.form[item] != 0 {
                            by_tfw.entry((ty, it.form[item], w.to_bits())).or_default().push(ppg);
                        }
                    }
                    if let Some(x) = opt(p.price_per_100mg[pr].to_native()) {
                        by_t100.entry(ty).or_default().push(x);
                    }
                }
            }
        }
        Typical { by_size: medians(by_tw, 3), by_form: medians(by_tfw, 5), per100: medians(by_t100, 3) }
    };

    // ---- the prices ----
    let fl = &b.filters;
    let lower_set = |v: &Option<Vec<String>>| v.as_ref().filter(|x| !x.is_empty()).map(|x| x.iter().map(|s| s.to_lowercase()).collect::<HashSet<_>>());
    let set = |v: &Option<Vec<String>>| v.as_ref().filter(|x| !x.is_empty()).map(|x| x.iter().cloned().collect::<HashSet<_>>());
    let words: Vec<Vec<u64>> = texts_with(f, &text_words(fl.text.as_deref()));
    let brand_like = fl.brand.as_ref().map(|b| b.to_lowercase());
    let (forms, strains, types) = (set(&fl.forms), set(&fl.strain_types), set(&fl.product_types));
    let (brands, exclude_brands, terpenes) = (lower_set(&fl.brands), lower_set(&fl.exclude_brands), lower_set(&fl.terpenes));
    let (deal_kinds, flower_kinds, exclude_kinds, tiers) = (set(&fl.deal_kinds), set(&fl.flower_kinds), set(&fl.exclude_flower_kinds), set(&fl.tiers));
    let services: Option<Vec<Service>> =
        fl.services.as_ref().filter(|x| !x.is_empty()).map(|x| x.iter().filter_map(|s| Service::from_text(s)).collect());
    let sizes: Option<Vec<Dec>> = fl.sizes_g.as_ref().filter(|x| !x.is_empty()).map(|x| x.iter().map(|s| Dec::stored(*s)).collect());
    let product_keys = set(&fl.product_keys);
    let store_ids: Option<HashSet<u32>> = fl.store_ids.as_ref().filter(|x| !x.is_empty()).map(|x| x.iter().copied().collect());
    let exclude_ids: Option<HashSet<u32>> = fl.exclude_store_ids.as_ref().filter(|x| !x.is_empty()).map(|x| x.iter().copied().collect());
    let license_filter = fl.license.as_deref();
    let flag_count = |pr: usize| f64::from(p.flags[pr].len.to_native() + p.auto_flags[pr].len.to_native());
    let point05 = Dec { digits: 5, scale: 2 };
    let (basis_best, basis_regular) = (b.price_basis == "best", b.price_basis == "regular");
    let (infused_only, infused_exclude) = (fl.infused.as_deref() == Some("only"), fl.infused.as_deref() == Some("exclude"));
    let rec_only = license_filter == Some("recreational");
    let sort_by = SortBy::of(&b.sort);
    // What an item's price per 100 mg THC is worked out from. An edible's or drink's package THC is what its name says
    // first (stage 2026-11-12, `normalize::dose`), which is read off the name each time.
    let dose_of = |item: usize| -> Dose {
        let ty = it.product_type[item];
        Dose {
            ty,
            thc: opt(it.thc[item].to_native()),
            thca: opt(it.thca[item].to_native()),
            percent: PotencyUnit::from_code(it.thc_unit[item]) == Some(PotencyUnit::Percent),
            mg: if is_dose_type(ty) { dose_mg(f, item, ty) } else { None },
        }
    };
    let per100 = |d: &Dose, w: Option<f64>, eff: f64| -> Option<f64> {
        if is_dose_type(d.ty) {
            return d.mg.filter(|mg| *mg > 0.0).map(|mg| round_f(eff / mg * 100.0, 2));
        }
        // Total THC: THC plus THCa × 0.877 when the source lists THCa. The SQL works it out as an exact numeric;
        // the f64 is used unless the result lands near a rounding half.
        let total_thc: Option<f64> = match (d.thc, d.thca) {
            (t, Some(a)) => Some(t.unwrap_or(0.0) + a * 0.877),
            (Some(t), None) => Some(t),
            (None, None) => None,
        };
        match (w, total_thc) {
            (Some(w), Some(t)) if is_weight_type(d.ty) && d.percent && w > 0.0 && t > -1e-9 => {
                let total_dec = || match (d.thc, d.thca) {
                    (t, Some(a)) => Some(Dec::stored(t.unwrap_or(0.0)).add(Dec::stored(a).mul(Dec::stored(0.877)))),
                    (Some(t), None) => Some(Dec::stored(t)),
                    (None, None) => None,
                };
                let exact = || {
                    let t = total_dec()?;
                    t.is_positive().then(|| round_f(eff / Dec::stored(w).mul(Dec::int(10)).mul(t).to_f64() * 100.0, 2))
                };
                // Near zero the f64 sum may not have the numeric's sign, so that's worked out exactly.
                if t < 1e-9 { exact() } else { fast_round(eff / (w * 10.0 * t) * 100.0, 2).or_else(exact) }
            }
            _ => None,
        }
    };
    // Every row's price per 100 mg THC is read only by the trackers (`hits`), its own sort and the Deal sort; any
    // other search works it out for the rows shown, after the walk.
    let per100_all = hits.is_some() || matches!(sort_by, SortBy::Per100 | SortBy::DealScore);
    let mut any_discount = false;
    // A discounted price is worked out as an exact decimal, which is slow, and an area has few different prices: each
    // (discount, price) is worked out once.
    let mut discounted: FxMap<(u64, u64), f64> = FxMap::default();
    let mut rows: Vec<Row> = Vec::with_capacity(pick.iter().map(|&k| item_run(stores[k].row).len()).sum::<usize>() * 3 / 2);
    for &k in &pick {
        let sto = &stores[k];
        let si = sto.row as usize;
        let store_id = s.id[si].to_native();
        let store_license = License::from_code(s.license[si]);
        let store_services = s.services[si];
        // The where clauses (`itemWhere`) that are the store's: the same for every one of its items.
        if exclude_ids.as_ref().is_some_and(|x| x.contains(&store_id)) {
            continue;
        }
        if let Some(sv) = &services
            && !(store_services != 0xFF && sv.iter().any(|x| store_services & (1 << (x.code() - 1)) != 0))
        {
            continue;
        }
        let store_chosen = store_ids.as_ref().is_none_or(|x| x.contains(&store_id));
        for item in item_run(sto.row) {
            // Typed words first: three bit tests an item, and most items don't hold them.
            if !words.iter().all(|b| has_text(b, it.name[item].to_native()) || has_text(b, it.subtype[item].to_native()) || has_text(b, it.brand[item].to_native())) {
                continue;
            }
            // Texts are read from the file only by the filters that look at them.
            let brand = || strings.opt(it.brand[item].to_native());
            let brand_lower = || strings.opt(it.brand_lower[item].to_native());
            let flower_kind = || strings.opt(it.flower_kind[item].to_native());
            let (kind, ty) = (it.kind[item], it.product_type[item]);
            // The where clauses that don't depend on the size.
            if brand_like.as_ref().is_some_and(|bl| !brand().is_some_and(|x| x.to_lowercase().contains(bl.as_str()))) {
                continue;
            }
            if let Some(keys) = &product_keys {
                let k = it.product_key[item].to_native();
                let key = if k == NONE { format!("item:{}", it.id[item].to_native()) } else { strings.get(k).to_owned() };
                if !keys.contains(&key) {
                    continue;
                }
            }
            if infused_only || infused_exclude {
                let infused = tri_of(it.infused[item]);
                if (infused_only && infused != Some(true)) || (infused_exclude && infused == Some(true)) {
                    continue;
                }
            }
            if let Some(min) = fl.min_thc_pct
                && !(PotencyUnit::from_code(it.thc_unit[item]) == Some(PotencyUnit::Percent) && opt(it.thc[item].to_native()).is_some_and(|t| t >= min))
            {
                continue;
            }
            if rec_only {
                let item_license = License::from_code(it.license[item]);
                let ok = item_license == Some(License::Recreational)
                    || (item_license.is_none()
                        && (store_license.is_none_or(|l| l != License::Medical && l != License::Recreational)
                            || store_license == Some(License::Recreational)));
                if !ok {
                    continue;
                }
            }
            if exclude_brands.as_ref().is_some_and(|x| brand_lower().is_some_and(|b| x.contains(b))) {
                continue;
            }
            if let Some(tp) = &terpenes
                && !f.terpenes[run_of(&it.terpenes[item])].iter().any(|t| tp.contains(&strings.get(t.to_native()).to_lowercase()))
            {
                continue;
            }
            if exclude_kinds.as_ref().is_some_and(|x| flower_kind().is_some_and(|k| x.contains(k))) {
                continue;
            }
            // The facet choices are counted, not filtered, so each facet can show what its other choices leave.
            let fm = u8::from(types.as_ref().is_none_or(|x| type_text(kind).is_some_and(|t| x.contains(t)))) << FM_TYPE
                | u8::from(forms.as_ref().is_none_or(|x| Form::from_code(it.form[item]).is_some_and(|v| x.contains(v.text())))) << FM_FORM
                | u8::from(strains.as_ref().is_none_or(|x| StrainType::from_code(it.strain[item]).is_some_and(|v| x.contains(v.text())))) << FM_STRAIN
                | u8::from(brands.as_ref().is_none_or(|x| brand_lower().is_some_and(|b| x.contains(b)))) << FM_BRAND
                | u8::from(store_chosen) << FM_STORE
                | u8::from(flower_kinds.as_ref().is_none_or(|x| flower_kind().is_some_and(|k| x.contains(k)))) << FM_KIND
                | u8::from(tiers.as_ref().is_none_or(|x| strings.opt(it.shelf[item].to_native()).is_some_and(|k| x.contains(k)))) << FM_TIER;
            // Discounts that apply: the best of yours for this store and brand, or a deal for people like you.
            let disc_pct = if basis_best {
                let mine = b
                    .discounts
                    .iter()
                    .filter(|d| d.store_id.is_none_or(|x| x == store_id))
                    .filter(|d| d.brand.as_ref().is_none_or(|x| brand().is_some_and(|b| b.to_lowercase() == x.to_lowercase())))
                    .map(|d| d.pct)
                    .fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.max(x))));
                mine.unwrap_or(0.0).max(sto.elig_pct)
            } else {
                0.0
            };
            // A percent that came through as NaN counts as no discount.
            let factor = || if disc_pct.is_finite() { Dec::from_float8(1.0 - disc_pct / 100.0) } else { Dec::int(1) };
            let dose = per100_all.then(|| dose_of(item));
            for pr in price_run(item) {
                let price = p.price[pr].to_native();
                let on_sale = tri_of(p.on_sale[pr]);
                let w = opt(p.weight_g[pr].to_native());
                let size_ok = if let Some(sz) = &sizes {
                    let near = |w: f64| {
                        let wd = Dec::stored(w);
                        sz.iter().any(|s| {
                            let d = wd.sub(*s);
                            let d = Dec { digits: d.digits.abs(), scale: d.scale };
                            !point05.sub(d).digits.is_negative()
                        })
                    };
                    w.is_some_and(near)
                } else {
                    true
                };
                if fl.max_price.is_some_and(|m| price > m) || fl.min_price.is_some_and(|m| price < m) {
                    continue;
                }
                if let Some(m) = fl.max_price_per_g
                    && !opt(p.price_per_g[pr].to_native()).is_some_and(|x| x <= m)
                {
                    continue;
                }
                if fl.on_sale_only == Some(true) && on_sale != Some(true) {
                    continue;
                }
                if fl.hide_flagged == Some(true) && flag_count(pr) > 0.0 {
                    continue;
                }
                if let Some(dk) = &deal_kinds {
                    let deal_kind = model::DealKind::from_code(it.deal_kind[item]).map(model::DealKind::text);
                    let ok = deal_kind.is_some_and(|k| dk.contains(k)) || (dk.contains("sale") && on_sale == Some(true) && deal_kind.is_none());
                    if !ok {
                        continue;
                    }
                }
                let base = if basis_regular { opt(p.original[pr].to_native()).unwrap_or(price) } else { price };
                let eff = if disc_pct == 0.0 {
                    fast_round(base, 2).unwrap_or_else(|| Dec::stored(base).round(2).to_f64())
                } else {
                    *discounted.entry((disc_pct.to_bits(), base.to_bits())).or_insert_with(|| Dec::stored(base).mul(factor()).round(2).to_f64())
                };
                let eff_ppg = match w {
                    Some(w) if is_weight_type(ty) && w > 0.0 => Some(round_f(eff / w, 2)),
                    _ => None,
                };
                let eff_per100 = dose.as_ref().and_then(|d| per100(d, w, eff));
                any_discount |= disc_pct != 0.0;
                rows.push(Row { price: pr as u32, item: item as u32, store: k, disc_pct, eff, eff_ppg, eff_per100, fm: fm | (u8::from(size_ok) << FM_SIZE) });
            }
        }
    }
    // What `Row` leaves out, from the same columns and the same sums as the walk had them.
    let after_tax_of = |r: &Row| -> (f64, f64) {
        let sto = &stores[r.store];
        let store_license = License::from_code(s.license[sto.row as usize]);
        let item_license = License::from_code(it.license[r.item as usize]);
        let license_for_tax = license_filter.or(item_license.map(License::text)).or(store_license.map(License::text));
        let rate = match license_for_tax {
            Some("medical") => sto.tax_med,
            Some("recreational") => sto.tax_rec,
            _ => sto.tax_all,
        };
        (rate, if sto.tax_included { r.eff } else { round_f(r.eff * (1.0 + rate / 100.0), 2) })
    };
    let extra = |r: &Row, typ: &Typical| -> Extra {
        let (item, pr, sto) = (r.item as usize, r.price as usize, &stores[r.store]);
        let (eff, eff_ppg, eff_per100) = (r.eff, r.eff_ppg, r.eff_per100);
        let ty = it.product_type[item];
        let w = opt(p.weight_g[pr].to_native());
        let original = opt(p.original[pr].to_native());
        let age_h = (now - it.fetched_at[item].to_native()) as f64 / 3_600_000.0;
        let (rate, after_tax) = after_tax_of(r);
        let typ_ppg = w.and_then(|w| typ.by_form.get(&(ty, it.form[item], w.to_bits())).or_else(|| typ.by_size.get(&(ty, w.to_bits()))).copied());
        let typ_per100 = typ.per100.get(&ty).copied();
        let off_pct = match original {
            Some(o) if o > eff => round_f((o - eff) / o * 100.0, 0),
            _ => 0.0,
        };
        let vs_typical = match (eff_ppg, typ_ppg, eff_per100, typ_per100) {
            (Some(e), Some(t), _, _) if t > 0.0 => Some(round_f((t - e) / t * 100.0, 0)),
            (None, _, Some(e), Some(t)) if t > 0.0 && is_dose_type(ty) => Some(round_f((t - e) / t * 100.0, 0)),
            _ => None,
        };
        let deal_score = round_f(
            0.4 * off_pct.min(60.0) + 0.6 * vs_typical.unwrap_or(0.0).clamp(-80.0, 80.0)
                - 0.3 * sto.miles.min(60.0)
                - (age_h / 24.0).min(14.0)
                - 10.0 * flag_count(pr),
            1,
        );
        Extra { tax_rate: rate, after_tax, typ_ppg, typ_per100, off_pct, vs_typical, age_h, deal_score }
    };
    let hit: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].fm == FM_ALL).collect();
    if let Some(out) = hits {
        out.extend(hit.iter().map(|&i| {
            let r = &rows[i];
            Hit { price: r.price, item: r.item, store: stores[r.store].row, eff: r.eff, eff_ppg: r.eff_ppg, eff_per100: r.eff_per100 }
        }));
        return Ok(Value::Null);
    }

    lap("before order");
    // ---- order: the sort, then item id and tier; only the rows shown are put in order ----
    let desc = b.sort_desc;
    let item_id = |r: &Row| it.id[r.item as usize].to_native();
    let tier = |r: &Row| p.tier[r.price as usize];
    let miles = |r: &Row| Some(stores[r.store].miles);
    let turned = |o: Ordering| if desc { o.reverse() } else { o };
    let store_name = |r: &Row| strings.get(s.name[stores[r.store].row as usize].to_native());
    let item_name = |r: &Row| strings.get(it.name[r.item as usize].to_native());
    let source_name = |r: &Row| Source::from_code(it.source[r.item as usize]).map_or("", Source::text);
    let flagged = |r: &Row| p.auto_flags[r.price as usize].len.to_native() != 0;
    // The Deal sort ranks every row by its typical price, so it has every median; the other sorts get the ones their
    // shown rows read.
    let typ_all: Option<Typical> = (sort_by == SortBy::DealScore).then(|| typical(None));
    // The sorts on what `Row` leaves out get it worked out once per matching row.
    let key: Vec<f64> = match sort_by {
        SortBy::AfterTax | SortBy::DealScore => {
            let mut v = vec![f64::NAN; rows.len()];
            for &i in &hit {
                v[i] = match &typ_all {
                    Some(typ) => extra(&rows[i], typ).deal_score,
                    None => after_tax_of(&rows[i]).1,
                };
            }
            v
        }
        _ => Vec::new(),
    };
    let order = |xi: usize, yi: usize| -> Ordering {
        let (x, y) = (&rows[xi], &rows[yi]);
        let o = match sort_by {
            SortBy::Price => col(Some(x.eff), Some(y.eff), desc).then(asc(miles(x), miles(y))),
            SortBy::AfterTax => col(Some(key[xi]), Some(key[yi]), desc).then(asc(miles(x), miles(y))),
            // Flagged prices (a mislabelled "10,000mg" gummy for $6) after the clean ones, so the cheapest real dose is first.
            SortBy::Per100 => flagged(x).cmp(&flagged(y)).then(col(x.eff_per100, y.eff_per100, desc)).then(asc(Some(x.eff), Some(y.eff))),
            SortBy::Distance => col(miles(x), miles(y), desc).then(asc(x.eff_ppg, y.eff_ppg)),
            SortBy::DistanceThenPrice => col(miles(x), miles(y), desc).then(asc(Some(x.eff), Some(y.eff))),
            SortBy::Drive => col(stores[x.store].drive_min, stores[y.store].drive_min, desc).then(asc(x.eff_ppg, y.eff_ppg)),
            SortBy::DealScore => col(Some(key[xi]), Some(key[yi]), !desc).then(asc(x.eff_ppg, y.eff_ppg)),
            SortBy::Store => turned(lower_cmp(store_name(x), store_name(y))).then(asc(x.eff_ppg, y.eff_ppg)),
            SortBy::Product => turned(lower_cmp(item_name(x), item_name(y))).then(asc(x.eff_ppg, y.eff_ppg)),
            SortBy::Size => col(opt(p.weight_g[x.price as usize].to_native()), opt(p.weight_g[y.price as usize].to_native()), desc)
                .then(asc(x.eff_ppg, y.eff_ppg)),
            SortBy::Thc => col(opt(it.thc[x.item as usize].to_native()), opt(it.thc[y.item as usize].to_native()), desc).then(asc(x.eff_ppg, y.eff_ppg)),
            // Price per gram of THC: per gram over the THC share, so a $25 eighth at 30% beats a $20 one at 15%.
            // Flagged prices after the clean ones; no THC percent goes last.
            SortBy::PpgThc => {
                let v = |r: &Row| {
                    let thc = opt(it.thc[r.item as usize].to_native()).filter(|t| *t > 1.0 && *t <= 100.0);
                    let pct = PotencyUnit::from_code(it.thc_unit[r.item as usize]) == Some(PotencyUnit::Percent);
                    r.eff_ppg.zip(thc.filter(|_| pct)).map(|(g, t)| g / (t / 100.0))
                };
                flagged(x).cmp(&flagged(y)).then(col(v(x), v(y), desc)).then(asc(Some(x.eff), Some(y.eff)))
            }
            SortBy::Source => turned(source_name(x).cmp(source_name(y))).then(asc(x.eff_ppg, y.eff_ppg)),
            // Flagged prices after the clean ones, the order the state file keeps (`store::packing`).
            SortBy::Ppg => flagged(x).cmp(&flagged(y)).then(col(x.eff_ppg, y.eff_ppg, desc)).then(asc(Some(x.eff), Some(y.eff))),
        };
        // Rows that tie all the way stay in the order the walk found them, as a stable sort leaves them.
        o.then(item_id(x).cmp(&item_id(y))).then(tier(x).cmp(&tier(y))).then(xi.cmp(&yi))
    };
    let limit = b.limit.unwrap_or(usize::MAX);
    let n_groups = f.groups.to_native() as usize;
    let group_key = |r: &Row| p.group[r.price as usize].to_native() as usize;
    // The rows shown, in order: with "each product once", the first row of each group (the same product at the same
    // size). The total, the facets and the groups' counts are counted from every match, whatever its place, so only
    // these rows need their place found: the first `limit` are picked out and sorted, not every match.
    let default_order = b.sort == "price_per_g" && !desc && !basis_regular && !any_discount;
    let shown: Vec<usize> = if default_order {
        // Cheapest per gram first with no discounts is the order the state file keeps: walk it, and stop at the last
        // row shown.
        let mut is_hit = vec![0u64; p.item.len().div_ceil(64)];
        let mut at = vec![u32::MAX; p.item.len()];
        for &i in &hit {
            let pr = rows[i].price as usize;
            is_hit[pr / 64] |= 1 << (pr % 64);
            at[pr] = i as u32;
        }
        let mut seen = vec![0u64; if b.group { n_groups.div_ceil(64) } else { 0 }];
        let mut out = Vec::new();
        for x in f.order.iter() {
            if out.len() >= limit {
                break;
            }
            let pr = x.to_native() as usize;
            if (is_hit[pr / 64] >> (pr % 64)) & 1 == 0 {
                continue;
            }
            if b.group {
                let g = p.group[pr].to_native() as usize;
                if (seen[g / 64] >> (g % 64)) & 1 == 1 {
                    continue;
                }
                seen[g / 64] |= 1 << (g % 64);
            }
            out.push(at[pr] as usize);
        }
        out
    } else if b.group {
        let mut best = vec![u32::MAX; n_groups];
        let mut found: Vec<usize> = Vec::new();
        for &i in &hit {
            let g = group_key(&rows[i]);
            if best[g] == u32::MAX {
                found.push(g);
                best[g] = i as u32;
            } else if order(i, best[g] as usize) == Ordering::Less {
                best[g] = i as u32;
            }
        }
        first_k(found.into_iter().map(|g| best[g] as usize).collect(), limit, &order)
    } else {
        first_k(hit.clone(), limit, &order)
    };

    lap("before groups");
    // ---- groups: the same product at the same size, counted for the rows shown ----
    struct Group {
        offers: usize,
        min: f64,
        max: f64,
        /// The stores with it: the first kept inline (most groups are at one store, so no list is made for them),
        /// the rest in a list, which beats a set at a few.
        store: usize,
        more: Vec<usize>,
    }
    let mut group_at = vec![u32::MAX; n_groups];
    let mut groups: Vec<Group> = Vec::with_capacity(shown.len());
    for &i in &shown {
        let g = group_key(&rows[i]);
        if group_at[g] == u32::MAX {
            group_at[g] = groups.len() as u32;
            groups.push(Group { offers: 0, min: f64::INFINITY, max: f64::NEG_INFINITY, store: usize::MAX, more: Vec::new() });
        }
    }
    for &i in &hit {
        let r = &rows[i];
        let at = group_at[group_key(r)];
        if at == u32::MAX {
            continue;
        }
        let g = &mut groups[at as usize];
        g.offers += 1;
        g.min = g.min.min(r.eff);
        g.max = g.max.max(r.eff);
        if g.store == usize::MAX {
            g.store = r.store;
        } else if g.store != r.store && !g.more.contains(&r.store) {
            g.more.push(r.store);
        }
    }

    lap("before per store");
    // ---- per store: best price per gram and matches ----
    let mut per_store: Vec<(Option<f64>, usize)> = vec![(None, 0); stores.len()];
    for &i in &hit {
        let r = &rows[i];
        let e = &mut per_store[r.store];
        e.1 += 1;
        if let Some(x) = r.eff_ppg {
            e.0 = Some(e.0.map_or(x, |b: f64| b.min(x)));
        }
    }

    lap("before the rows shown");
    // ---- the rows shown ----
    if !per100_all {
        for &i in &shown {
            let (item, pr, eff) = (rows[i].item as usize, rows[i].price as usize, rows[i].eff);
            rows[i].eff_per100 = per100(&dose_of(item), opt(p.weight_g[pr].to_native()), eff);
        }
    }
    let typ = typ_all.unwrap_or_else(|| {
        let mut need = Need { types: [false; 256], sizes: FxSet::default() };
        for &i in &shown {
            let ty = it.product_type[rows[i].item as usize];
            need.types[ty as usize] = true;
            if let Some(w) = opt(p.weight_g[rows[i].price as usize].to_native()) {
                need.sizes.insert((ty, w.to_bits()));
            }
        }
        typical(Some(&need))
    });
    // The phone's search (`lean`) gets the fields its screens read; the API's and the CLI's rows have them all.
    let full = !b.lean;
    let n = normalize::js::num_text;
    let mut items = Vec::with_capacity(shown.len());
    for &i in &shown {
        let r = &rows[i];
        let e = extra(r, &typ);
        let g = &groups[group_at[group_key(r)] as usize];
        let (ii, pr, sto) = (r.item as usize, r.price as usize, &stores[r.store]);
        let si = sto.row as usize;
        let price = p.price[pr].to_native();
        let tracked = p.tracked_since[pr].to_native();
        let (min30, max30) = (opt(p.min30[pr].to_native()), opt(p.max30[pr].to_native()));
        let tracked_days = if tracked == NO_TIME { 0.0 } else { (now - tracked) as f64 / DAY_MS };
        let lowest_days = (tracked_days >= 7.0 && min30.is_some_and(|m| price <= m) && max30.unwrap_or(0.0) > price).then(|| tracked_days.floor().min(30.0));
        let mut reasons: Vec<String> = Vec::new();
        if e.off_pct > 0.0 {
            reasons.push(format!("{}% off", n(e.off_pct)));
        }
        if let Some(v) = e.vs_typical {
            if v >= 10.0 {
                reasons.push(format!("{}% under the typical price nearby", n(v)));
            }
            if v <= -10.0 {
                reasons.push(format!("{}% over the typical price nearby", n(-v)));
            }
        }
        if r.disc_pct > 0.0 {
            reasons.push(format!("your {}% discount", n(r.disc_pct)));
        }
        reasons.push(format!("{} mi away", n(sto.miles)));
        let days_old = n(normalize::js::round(e.age_h / 24.0));
        reasons.push(if e.age_h < 24.0 { "menu checked today".into() } else { format!("menu {days_old} d old") });
        if let Some(d) = lowest_days {
            reasons.push(format!("lowest price in {} days", n(d)));
        }
        let mut notes: Vec<String> = Vec::new();
        let mut conf = 100.0;
        if e.age_h > 24.0 {
            conf -= normalize::js::round(((e.age_h - 24.0) / 24.0) * 3.0).min(40.0);
            notes.push(format!("menu {days_old} d old"));
        }
        let source = it.source[ii];
        if listings_of(si).iter().find(|l| l.source == source).is_some_and(|l| strings.opt(l.menu_status.to_native()) == Some("kept")) {
            conf -= 20.0;
            notes.push("last refresh was kept back".into());
        }
        let fc = (p.flags[pr].len.to_native() + p.auto_flags[pr].len.to_native()) as usize;
        if fc > 0 {
            conf -= 15.0 * fc as f64;
            notes.push(format!("{fc} data problem{}", if fc > 1 { "s" } else { "" }));
        }
        let weight_source = strings.opt(p.weight_source[pr].to_native());
        if weight_source == Some("parsed from name") {
            conf -= 10.0;
            notes.push("size read from the name".into());
        }
        let on_sale = tri_of(p.on_sale[pr]);
        let stock = p.stock[pr].to_native();
        let typ_of = |x: Option<f64>| x.map(|v| normalize::js::round(v * 100.0) / 100.0);
        let mut o = Map::new();
        let mut put = |k: &str, v: Value| {
            o.insert(k.into(), v);
        };
        put("id", json!(it.id[ii].to_native()));
        put("source", json!(Source::from_code(source).map_or("", Source::text)));
        put("name", json!(strings.get(it.name[ii].to_native())));
        put("brand", json!(strings.opt(it.brand[ii].to_native())));
        put("productType", json!(type_text(it.kind[ii])));
        put("licenseType", json!(License::from_code(it.license[ii]).map(License::text)));
        put("thc", num(opt(it.thc[ii].to_native())));
        put("thcUnit", json!(PotencyUnit::from_code(it.thc_unit[ii]).map(PotencyUnit::text)));
        put("thcMg", num(dose_mg(f, ii, it.product_type[ii])));
        put("tier", json!(p.tier[pr]));
        put("price", json!(price));
        put("originalPrice", num(opt(p.original[pr].to_native())));
        put("onSale", json!(on_sale));
        put("label", json!(strings.opt(p.label[pr].to_native())));
        put("weightG", num(opt(p.weight_g[pr].to_native())));
        put("stock", if stock < 0 { Value::Null } else { json!(stock) });
        put("effPrice", json!(r.eff));
        put("effPricePerG", num(r.eff_ppg));
        put("effPricePer100mgThc", num(r.eff_per100));
        put("afterTax", json!(e.after_tax));
        put("taxRate", json!(e.tax_rate));
        put("taxIncluded", json!(sto.tax_included));
        put("typicalPricePerG", num(typ_of(e.typ_ppg)));
        put("typicalPricePer100mg", num(typ_of(e.typ_per100)));
        put("dealReasons", json!(reasons));
        put("confidence", json!(f64::max(conf, 0.0)));
        put("confidenceNotes", json!(notes));
        put("storeId", json!(s.id[si].to_native()));
        put("storeName", json!(strings.get(s.name[si].to_native())));
        put("city", json!(strings.opt(s.city[si].to_native())));
        put("miles", json!(sto.miles));
        put("driveMin", num(sto.drive_min));
        put("groupOffers", json!(g.offers));
        put("groupStores", json!(1 + g.more.len()));
        if full {
            let flag_texts = |run: &pack::ArchivedRun| f.flags[run_of(run)].iter().map(|x| strings.get(x.to_native()).to_owned()).collect::<Vec<_>>();
            let k = it.product_key[ii].to_native();
            put("subtype", json!(strings.opt(it.subtype[ii].to_native())));
            put("strainType", json!(StrainType::from_code(it.strain[ii]).map(StrainType::text)));
            put("strainSource", json!(model::StrainSource::from_code(it.strain_source[ii]).map(model::StrainSource::text)));
            put("form", json!(Form::from_code(it.form[ii]).map(Form::text)));
            put("infused", json!(tri_of(it.infused[ii])));
            put("thca", num(opt(it.thca[ii].to_native())));
            put("itemUrl", json!(f.item_url(ii)));
            put("imageUrl", json!(f.image_url(ii)));
            put("fetchedAt", iso(it.fetched_at[ii].to_native()));
            put("dealTitle", json!(strings.opt(it.deal_title[ii].to_native())));
            put("productKey", json!(if k == NONE { format!("item:{}", it.id[ii].to_native()) } else { strings.get(k).to_owned() }));
            put("weightSource", json!(weight_source));
            put("flags", json!(flag_texts(&p.flags[pr])));
            put("autoFlags", json!(flag_texts(&p.auto_flags[pr])));
            put("discountPct", json!(r.disc_pct));
            put("userPrice", Value::Null);
            put("userPriceAt", Value::Null);
            put("dealScore", json!(e.deal_score));
            put("groupMin", json!(g.min));
            put("groupMax", json!(g.max));
            put("lowestDays", num(lowest_days));
            put("saleSince", if on_sale == Some(true) { iso(p.sale_since[pr].to_native()) } else { Value::Null });
            put("openReports", json!(0));
        }
        items.push(Value::Object(o));
    }

    lap("before facets");
    // ---- facets: each one's counts ignore its own choice ----
    // Counted by a number standing for the value (a string id, a code, a store's place in the area), named at the end.
    // One pass over the rows counts all eight: a row counts for a facet when every other facet's choice is met, so a
    // row that misses two counts for none, one that misses one counts for that one, and a match counts for all.
    #[derive(Default)]
    struct Tally {
        /// Each value's place in `values` and `counts`, which are in the order the values were first seen: by a list
        /// when the values are small numbers (`small`: codes and store rows), else by a map (text ids, sizes).
        small: Vec<u32>,
        place: FxMap<u32, u32>,
        values: Vec<u32>,
        counts: Vec<usize>,
        /// The last value counted and its place: rows come store by store and item by item, so the next row's value
        /// is often the same.
        last: Option<(u32, u32)>,
    }
    impl Tally {
        /// For values under `n`.
        fn small(n: usize) -> Tally {
            Tally { small: vec![u32::MAX; n], ..Default::default() }
        }
        fn add(&mut self, v: Option<u32>) {
            let Some(v) = v else { return };
            let at = match self.last {
                Some((last, at)) if last == v => at,
                _ => {
                    let next = self.values.len() as u32;
                    let at = match self.small.get_mut(v as usize) {
                        Some(at) => {
                            if *at == u32::MAX {
                                *at = next;
                            }
                            *at
                        }
                        None => *self.place.entry(v).or_insert(next),
                    };
                    if at == next {
                        self.values.push(v);
                        self.counts.push(0);
                    }
                    self.last = Some((v, at));
                    at
                }
            };
            self.counts[at as usize] += 1;
        }
        fn list(self, top: usize, name: &dyn Fn(u32) -> String) -> Vec<Value> {
            let mut list: Vec<(String, usize)> = self.values.iter().zip(&self.counts).map(|(v, c)| (name(*v), *c)).filter(|(v, _)| !v.is_empty()).collect();
            list.sort_by(|a, b| b.1.cmp(&a.1));
            list.into_iter().take(top).map(|(value, count)| json!({ "value": value, "count": count })).collect()
        }
    }
    let text_id = |id: u32| (id != NONE).then_some(id);
    let text_name = |id: u32| strings.get(id).to_owned();
    let code = |c: u8| (c != 0).then_some(u32::from(c));
    let mut tally: [Tally; 8] = Default::default();
    for own in [FM_TYPE, FM_FORM, FM_STRAIN] {
        tally[own] = Tally::small(256);
    }
    tally[FM_STORE] = Tally::small(n_stores);
    for r in &rows {
        let miss = !r.fm;
        if miss & miss.wrapping_sub(1) != 0 {
            continue;
        }
        let (item, counts) = (r.item as usize, |own: usize| miss == 0 || miss == 1u8 << own);
        if counts(FM_TYPE) {
            tally[FM_TYPE].add(code(it.kind[item]));
        }
        if counts(FM_FORM) {
            tally[FM_FORM].add(code(it.form[item]));
        }
        if counts(FM_STRAIN) {
            tally[FM_STRAIN].add(code(it.strain[item]));
        }
        if counts(FM_BRAND) {
            tally[FM_BRAND].add(text_id(it.brand[item].to_native()));
        }
        if counts(FM_STORE) {
            tally[FM_STORE].add(Some(stores[r.store].row));
        }
        if counts(FM_KIND) {
            tally[FM_KIND].add(text_id(it.flower_kind[item].to_native()));
        }
        if counts(FM_TIER) {
            tally[FM_TIER].add(text_id(it.shelf[item].to_native()));
        }
        if counts(FM_SIZE) {
            // Sizes in thousandths of a gram, named as grams ("3.5"); edibles and drinks by their package mg are in
            // the type's own terms already (their weight is rarely given).
            tally[FM_SIZE].add(opt(p.weight_g[r.price as usize].to_native()).filter(|w| *w > 0.0 && *w < 1e6).map(|w| (w * 1000.0).round() as u32));
        }
    }
    let [by_type, by_form, by_strain, by_brand, by_store, by_kind, by_tier, by_size] = tally;
    let names: FxMap<String, &str> =
        stores.iter().map(|x| (s.id[x.row as usize].to_native().to_string(), strings.get(s.name[x.row as usize].to_native()))).collect();
    let store_facet: Vec<Value> = by_store
        .list(200, &|row| s.id[row as usize].to_native().to_string())
        .into_iter()
        .map(|mut x| {
            let label = names.get(x["value"].as_str().unwrap_or("")).copied();
            x["label"] = json!(label);
            x
        })
        .collect();
    // Terpenes by how many matching products have each: counted by the file's text first (an item's rows come
    // together, so its terpene is taken once), then by name, since two texts can spell one name.
    let mut terp_items: FxMap<u32, Vec<u32>> = FxMap::default();
    for &i in &hit {
        let r = &rows[i];
        for t in &f.terpenes[run_of(&it.terpenes[r.item as usize])] {
            let items = terp_items.entry(t.to_native()).or_default();
            if items.last() != Some(&r.item) {
                items.push(r.item);
            }
        }
    }
    let mut terp_names: FxMap<String, Vec<u32>> = FxMap::default();
    for (id, items) in terp_items {
        terp_names.entry(initcap(&strings.get(id).to_lowercase())).or_default().extend(items);
    }
    let mut terps: Vec<(String, usize)> = terp_names
        .into_iter()
        .map(|(k, mut v)| {
            v.sort_unstable();
            v.dedup();
            (k, v.len())
        })
        .collect();
    terps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let facets = json!({
        "productTypes": by_type.list(60, &|c| type_text(c as u8).unwrap_or("").to_owned()),
        "forms": by_form.list(60, &|c| Form::from_code(c as u8).map_or("", Form::text).to_owned()),
        "strainTypes": by_strain.list(60, &|c| StrainType::from_code(c as u8).map_or("", StrainType::text).to_owned()),
        "brands": by_brand.list(80, &text_name),
        "stores": store_facet,
        "flowerKinds": by_kind.list(60, &text_name),
        "tiers": by_tier.list(60, &text_name),
        "sizesG": by_size.list(40, &|v| normalize::js::num_text(v as f64 / 1000.0)),
        "terpenes": terps.into_iter().take(20).map(|(value, count)| json!({ "value": value, "count": count })).collect::<Vec<_>>(),
    });

    lap("before the stores");
    // ---- the stores ----
    let mut fetched: Vec<i64> = Vec::new();
    let mut store_list = Vec::with_capacity(stores.len());
    for (k, sto) in stores.iter().enumerate() {
        let i = sto.row as usize;
        let ps = Some(&per_store[k]).filter(|x| x.1 > 0);
        if b.lean {
            // The phone's list: what its map and screens read. A store's deals are read when the Deals screen opens
            // (`store_deals`), not written out for every store at every search.
            let newest = listings_of(i).iter().map(|l| l.menu_fetched_at.to_native()).filter(|at| *at != NO_TIME).inspect(|at| fetched.push(*at)).max();
            store_list.push(json!({
                "id": s.id[i].to_native(),
                "name": strings.get(s.name[i].to_native()),
                "city": strings.opt(s.city[i].to_native()),
                "lat": lat(i), "lon": lon(i),
                "miles": sto.miles,
                "driveMin": num(sto.drive_min),
                "menuFetchedMs": newest,
                "bestPricePerG": num(ps.and_then(|x| x.0)),
                "matches": ps.map_or(0, |x| x.1),
            }));
            continue;
        }
        let hours = hours_of(i);
        let tz = tz_of(i);
        let listings: Vec<Value> = listings_of(i)
            .iter()
            .map(|l| {
                let at = l.menu_fetched_at.to_native();
                if at != NO_TIME {
                    fetched.push(at);
                }
                json!({
                    "source": Source::from_code(l.source).map_or("", Source::text),
                    "name": strings.opt(l.name.to_native()),
                    "url": strings.opt(l.menu_url.to_native()),
                    "taxesIncludedFlag": tri_of(l.taxes_included_flag),
                    "saysOutTheDoor": tri_of(l.says_out_the_door),
                    "menuFetchedAt": iso(at),
                    "menuStatus": strings.opt(l.menu_status.to_native()),
                    "menuNote": strings.opt(l.menu_note.to_native()),
                    "paidPlacement": strings.opt(l.paid_placement.to_native()),
                })
            })
            .collect();
        let paid: Vec<&str> = listings_of(i).iter().filter_map(|l| strings.opt(l.paid_placement.to_native())).filter(|x| !x.is_empty()).collect();
        let flags: Vec<&str> = f.flags[run_of(&s.flags[i])].iter().map(|x| strings.get(x.to_native())).collect();
        let deals = store_deals(f, i, now);
        let events: Vec<Value> = f.events[run_of(&s.events[i])]
            .iter()
            .filter(|e| e.at.to_native() as f64 > now as f64 - 60.0 * DAY_MS)
            .map(|e| json!({
                "kind": strings.get(e.kind.to_native()),
                // An event with no detail is stored with an empty one.
                "detail": Some(strings.get(e.detail.to_native())).filter(|d| !d.is_empty()),
                "at": iso(e.at.to_native()),
            }))
            .collect();
        let services: Option<Vec<&str>> =
            (s.services[i] != 0xFF).then(|| Service::ALL.iter().filter(|x| s.services[i] & (1 << (x.code() - 1)) != 0).map(|x| x.text()).collect());
        store_list.push(json!({
            "id": s.id[i].to_native(),
            "name": strings.get(s.name[i].to_native()),
            "address": strings.opt(s.address[i].to_native()),
            "city": strings.opt(s.city[i].to_native()),
            "state": st.usps(),
            "zip": strings.opt(s.zip[i].to_native()),
            "phone": strings.opt(s.phone[i].to_native()),
            "lat": lat(i), "lon": lon(i),
            "miles": sto.miles,
            "driveMin": num(sto.drive_min),
            "menuItems": s.menu_items[i].to_native(),
            "flags": if flags.is_empty() { Value::Null } else { json!(flags) },
            "licenseType": License::from_code(s.license[i]).map(License::text),
            "licenseNumber": strings.opt(s.license_number[i].to_native()),
            "services": services,
            "paidPlacement": if paid.is_empty() { Value::Null } else { json!(paid.join(", ")) },
            "openNow": sto.open_now,
            "status": normalize::hours::status_text(hours.as_ref(), tz, now as f64),
            "week": normalize::hours::week_text(hours.as_ref()),
            "sources": listings,
            "deals": deals,
            "events": events,
            "taxRate": { "all": sto.tax_all, "medical": sto.tax_med, "recreational": sto.tax_rec },
            "taxIncluded": sto.tax_included,
            "bestPricePerG": num(ps.and_then(|x| x.0)),
            "matches": ps.map_or(0, |x| x.1),
        }));
    }
    fetched.sort_unstable();
    lap("done");
    if b.times {
        warnings.push(format!("Step times (ms since the start): {}", laps.borrow().join(", ")));
    }
    let distinct = {
        let mut seen = vec![false; stores.len()];
        hit.iter().filter(|&&i| !std::mem::replace(&mut seen[rows[i].store], true)).count()
    };
    // The area as searched: the shapes, and the drive-time areas grown from them.
    let all_shapes: Vec<&Geometry> = shapes.iter().chain(&drive_areas).collect();
    let area_json = if all_shapes.len() == 1 {
        shape_json(all_shapes[0])
    } else {
        json!({ "type": "GeometryCollection", "geometries": all_shapes.iter().map(|g| shape_json(g)).collect::<Vec<_>>() })
    };
    Ok(json!({
        "area": area_json,
        "areaSqMi": Value::Null,
        "centers": centers.iter().map(|(lon, lat)| json!({ "lat": lat, "lon": lon })).collect::<Vec<_>>(),
        "stores": store_list,
        "items": items,
        "total": { "offers": hit.len(), "stores": distinct },
        "facets": facets,
        "refreshed": { "newest": fetched.last().map_or(Value::Null, |x| iso(*x)), "oldest": fetched.first().map_or(Value::Null, |x| iso(*x)) },
        "warnings": warnings,
    }))
}

fn shape_json(g: &Geometry) -> Value {
    match g {
        Geometry::Point { coordinates } => json!({ "type": "Point", "coordinates": coordinates }),
        Geometry::MultiPoint { coordinates } => json!({ "type": "MultiPoint", "coordinates": coordinates }),
        Geometry::Polygon { coordinates } => json!({ "type": "Polygon", "coordinates": coordinates }),
        Geometry::MultiPolygon { coordinates } => json!({ "type": "MultiPolygon", "coordinates": coordinates }),
    }
}

/// Postgres's `initcap`: each word's first letter upper case, the rest lower.
fn initcap(s: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

/// Suggestions for the "What?" box as it's typed: brands, then product names, whose words start with every typed
/// word, the ones on the most menus first, `limit` in all. Empty under two letters.
pub fn suggest(f: &ArchivedStateFile, typed: &str, limit: usize) -> Vec<String> {
    let want: Vec<String> = typed.to_lowercase().split_whitespace().map(str::to_owned).collect();
    if want.iter().map(|w| w.chars().count()).sum::<usize>() < 2 {
        return Vec::new();
    }
    let (it, strings) = (&f.items, &f.strings);
    let mut brands: FxMap<u32, u32> = FxMap::default();
    let mut names: FxMap<u32, u32> = FxMap::default();
    for i in 0..it.id.len() {
        *brands.entry(it.brand[i].to_native()).or_default() += 1;
        *names.entry(it.name[i].to_native()).or_default() += 1;
    }
    let fits = |text: &str| {
        let lower = text.to_lowercase();
        let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        want.iter().all(|w| words.iter().any(|x| x.starts_with(w.as_str())))
    };
    let pick = |counts: &FxMap<u32, u32>| -> Vec<(String, u32)> {
        let mut out: Vec<(String, u32)> = counts
            .iter()
            .filter(|(id, _)| **id != NONE)
            .filter_map(|(id, n)| strings.opt(*id).filter(|t| !t.is_empty() && fits(t)).map(|t| (t.to_owned(), *n)))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    // Product names come without their size and pack count ("3.5g | Blue Dream" -> "Blue Dream"), since the
    // search matches every size anyway; a name that's nothing but a size keeps it.
    let bare = |t: String| {
        let p = normalize::products::split_name(&unhyphen_counts(&t), None, None).product;
        if !p.is_empty() && fits(&p) { p } else { t }
    };
    let names = pick(&names).into_iter().map(|(t, n)| (bare(t), n));
    for (t, _) in pick(&brands).into_iter().take(3).chain(names) {
        if out.len() >= limit {
            break;
        }
        if seen.insert(t.to_lowercase()) {
            out.push(t);
        }
    }
    out
}

/// "10-Pack" -> "10 Pack" (and -pk, -ct, -count), so the name splitter takes the count off a suggestion too.
fn unhyphen_counts(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    for (i, c) in t.char_indices() {
        if c == '-' && i > 0 && b[i - 1].is_ascii_digit() {
            let rest = t[i + 1..].to_ascii_lowercase();
            if ["pack", "pk", "ct", "count"].iter().any(|w| rest.starts_with(w)) {
                out.push(' ');
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// One store's page from a state file (the website's store panel): its address, phone, website, hours and whether
/// it's open, license, services, flags, how each source lists it (with its menu link and when the menu was fetched),
/// its live deals and its events of the last 60 days. None when the store isn't in the file.
pub fn store_page(f: &ArchivedStateFile, store_id: u32, now: i64) -> Option<Value> {
    let (s, strings) = (&f.stores, &f.strings);
    let i = (0..s.id.len()).find(|&i| s.id[i].to_native() == store_id)?;
    let run = |r: &pack::ArchivedRun| r.start.to_native() as usize..(r.start.to_native() + r.len.to_native()) as usize;
    let hours = store_hours(f, i);
    let tz = strings.opt(s.timezone[i].to_native());
    let sources: Vec<Value> = f.listings[run(&s.listings[i])]
        .iter()
        .map(|l| json!({
            "source": Source::from_code(l.source).map_or("", Source::text),
            "name": strings.opt(l.name.to_native()),
            "url": strings.opt(l.menu_url.to_native()),
            "menuFetchedAt": iso(l.menu_fetched_at.to_native()),
            "menuFetchedMs": l.menu_fetched_at.to_native(),
            "menuStatus": strings.opt(l.menu_status.to_native()),
            "menuNote": strings.opt(l.menu_note.to_native()),
        }))
        .collect();
    let mut deals: Vec<&pack::ArchivedDeal> =
        f.deals[run(&s.deals[i])].iter().filter(|d| d.ends_at.to_native() == NO_TIME || d.ends_at.to_native() > now).collect();
    deals.sort_by(|a, b| strings.get(a.title.to_native()).cmp(strings.get(b.title.to_native())));
    let deals: Vec<Value> = deals
        .iter()
        .map(|d| {
            let elig: Vec<&str> = Eligibility::ALL.iter().filter(|e| d.eligibility.to_native() & (1 << (e.code() - 1)) != 0).map(|e| e.text()).collect();
            let days: Vec<u8> = (0..7).filter(|x| d.weekdays & (1 << x) != 0).collect();
            json!({
                "title": strings.get(d.title.to_native()),
                "kind": model::DealKind::from_code(d.kind).map(model::DealKind::text),
                "discountLabel": strings.opt(d.discount_label.to_native()),
                "eligibility": elig,
                "weekdays": days,
                "endsAt": iso(d.ends_at.to_native()),
                "endsMs": d.ends_at.to_native(),
                "source": Source::from_code(d.source).map_or("", Source::text),
                "detail": strings.opt(d.detail.to_native()),
            })
        })
        .collect();
    let events: Vec<Value> = f.events[run(&s.events[i])]
        .iter()
        .filter(|e| e.at.to_native() as f64 > now as f64 - 60.0 * DAY_MS)
        .map(|e| json!({
            "kind": strings.get(e.kind.to_native()),
            "detail": Some(strings.get(e.detail.to_native())).filter(|d| !d.is_empty()),
            "at": iso(e.at.to_native()),
            "atMs": e.at.to_native(),
        }))
        .collect();
    let flags: Vec<&str> = f.flags[run(&s.flags[i])].iter().map(|x| strings.get(x.to_native())).collect();
    let services: Option<Vec<&str>> =
        (s.services[i] != 0xFF).then(|| Service::ALL.iter().filter(|x| s.services[i] & (1 << (x.code() - 1)) != 0).map(|x| x.text()).collect());
    Some(json!({
        "id": store_id,
        "name": strings.get(s.name[i].to_native()),
        "address": strings.opt(s.address[i].to_native()),
        "city": strings.opt(s.city[i].to_native()),
        "zip": strings.opt(s.zip[i].to_native()),
        "phone": strings.opt(s.phone[i].to_native()),
        "website": strings.opt(s.website[i].to_native()),
        "lat": s.lat[i].to_native(), "lon": s.lon[i].to_native(),
        "menuItems": s.menu_items[i].to_native(),
        "flags": flags,
        "licenseType": License::from_code(s.license[i]).map(License::text),
        "licenseNumber": strings.opt(s.license_number[i].to_native()),
        "services": services,
        "openNow": normalize::hours::is_open_at(hours.as_ref(), tz, now as f64),
        "status": normalize::hours::status_text(hours.as_ref(), tz, now as f64),
        "week": normalize::hours::week_text(hours.as_ref()),
        "sources": sources,
        "deals": deals,
        "events": events,
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_lose_their_hyphen() {
        assert_eq!(super::unhyphen_counts("10-Pack Diamond Infused Pre-roll"), "10 Pack Diamond Infused Pre-roll");
        assert_eq!(super::unhyphen_counts("Pre-roll 2-in-1"), "Pre-roll 2-in-1");
    }

    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(text_words(Some("Sugar Cones cannabis")), ["sugar", "cone"]);
        assert_eq!(text_words(Some("grass")), ["grass"]);
        assert_eq!(median(&[1.0, 2.0, 3.0, 10.0]), 2.5);
        assert_eq!(median(&[1.0, 2.0, 3.0]), 2.0);
        assert_eq!(initcap("beta-caryophyllene"), "Beta-Caryophyllene");
        assert!((metres(36.8743, -94.8775, 36.1540, -95.9928) / MILES - 79.0).abs() < 2.0);
        assert_eq!(col(Some(1.0), None, true), Ordering::Less);
        assert_eq!(col(Some(1.0), Some(2.0), true), Ordering::Greater);
    }

    /// The Store and Product sorts compare names in lower case without copying them: the same order as the copies'.
    #[test]
    fn lower_case_order_without_the_copies() {
        let texts = [
            "Blue Dream", "blue dream", "BLUE", "Zkittlez", "Gr\u{fc}n", "GR\u{dc}N Lemonade", "\u{39f}\u{394}\u{3a5}\u{3a3}\u{3a3}\u{395}\u{3a5}\u{3a3}",
            "\u{39f}\u{3b4}\u{3c5}\u{3c3}\u{3c3}\u{3b5}\u{3cd}\u{3c2}", "", "a", "\u{130}stanbul", "\u{1c5}", "\u{c9}clair", "eclair", "10mg", "10MG | 2pk",
        ];
        for a in texts {
            for b in texts {
                assert_eq!(lower_cmp(a, b), a.to_lowercase().cmp(&b.to_lowercase()), "{a:?} and {b:?}");
            }
        }
    }

    /// Picking out the first rows gives what sorting them all and cutting the list gives.
    #[test]
    fn the_first_rows_of_an_order() {
        let keys = [5, 3, 9, 1, 7, 3, 8, 0, 6, 2, 3, 9];
        let cmp = |a: usize, b: usize| keys[a].cmp(&keys[b]).then(a.cmp(&b));
        let mut all: Vec<usize> = (0..keys.len()).collect();
        all.sort_by(|a, b| cmp(*a, *b));
        for k in 0..=keys.len() + 1 {
            assert_eq!(first_k((0..keys.len()).collect(), k, &cmp), all[..k.min(all.len())], "the first {k}");
        }
    }

    /// On a real state file (`POTHOLE_TEST_PACK`, zstd or not), 40 miles around the middle of its stores: a search
    /// cut at 60 rows gives the first 60 of the same search with no limit (stopping early finds what sorting every
    /// match finds); the phone's lean search gives the full search's rows in the fields it keeps, with the same counts
    /// and facets; and `store_deals` gives each store's deals as the full list has them.
    #[test]
    fn limits_and_lean_on_a_real_file() {
        let Some(path) = std::env::var_os("POTHOLE_TEST_PACK") else { return };
        let raw = std::fs::read(&path).unwrap();
        let raw = if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) { zstd::decode_all(&raw[..]).unwrap() } else { raw };
        let bytes = pack::aligned(&raw);
        let f = pack::open(&bytes).unwrap();
        let mid = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let (lat, lon) = (
            mid(&mut f.stores.lat.iter().map(|x| x.to_native()).collect()),
            mid(&mut f.stores.lon.iter().map(|x| x.to_native()).collect()),
        );
        let now = f.built_at.to_native();
        let ask = |more: &Value, limit: Option<usize>, lean: bool| -> Value {
            let mut b = json!({ "area": { "type": "Point", "coordinates": [lon, lat] }, "travelMiles": 40.0, "limit": limit, "lean": lean, "filters": { "minPrice": 1.0 } });
            for (k, v) in more.as_object().unwrap() {
                b[k] = v.clone();
            }
            search(f, &serde_json::from_value(b).unwrap(), now).unwrap()
        };
        let mut rows = 0;
        for more in [
            json!({}),
            json!({ "group": true }),
            json!({ "sort": "price" }),
            json!({ "sort": "price", "group": true, "sortDesc": true }),
            json!({ "q": "og" }),
            json!({ "sort": "deal_score" }),
            json!({ "sort": "store", "group": true }),
            json!({ "sort": "price_per_100mg_thc", "filters": { "minPrice": 1.0, "productTypes": ["Edibles"] } }),
            json!({ "eligibility": ["veteran"], "discounts": [{ "pct": 10.0 }] }),
        ] {
            let (all, cut, lean) = (ask(&more, None, false), ask(&more, Some(60), false), ask(&more, Some(60), true));
            let (all_rows, cut_rows, lean_rows) = (all["items"].as_array().unwrap(), cut["items"].as_array().unwrap(), lean["items"].as_array().unwrap());
            assert_eq!(cut_rows[..], all_rows[..all_rows.len().min(60)], "{more}: the first 60 of them all");
            assert_eq!(lean_rows.len(), cut_rows.len(), "{more}");
            for (a, b) in cut_rows.iter().zip(lean_rows) {
                for (k, v) in b.as_object().unwrap() {
                    assert_eq!(&a[k], v, "{more}: a lean row's {k}");
                }
            }
            for part in ["total", "facets", "refreshed", "centers"] {
                assert_eq!(all[part], cut[part], "{more}: {part}");
                assert_eq!(cut[part], lean[part], "{more}: {part}, lean");
            }
            for (a, b) in cut["stores"].as_array().unwrap().iter().zip(lean["stores"].as_array().unwrap()) {
                assert_eq!(a["id"], b["id"]);
                assert_eq!((&a["matches"], &a["bestPricePerG"], &a["miles"]), (&b["matches"], &b["bestPricePerG"], &b["miles"]));
                let row = (0..f.stores.id.len()).find(|i| Some(u64::from(f.stores.id[*i].to_native())) == a["id"].as_u64()).unwrap();
                assert_eq!(a["deals"], json!(store_deals(f, row, now)), "store {}'s deals", a["id"]);
            }
            rows += all_rows.len();
        }
        assert!(rows > 0, "the file's middle has stores with prices");
        eprintln!("{rows} rows checked");
    }
}
