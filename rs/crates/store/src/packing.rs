//! Builds a state file (`pack::StateFile`) from the store: the state's stores, their live menus and prices, deals,
//! flags, recent events, tax rates, outline and cameras, with everything the phone would otherwise work out done here
//! once (the SQL's `flower_kind_of`, `tier_of` and `deal_kind_of`, the price history badges, the cheapest-first order,
//! the word index for typed text).

use crate::{Result, View};
use model::{DealKind, ProductType, Source, State, StrId, Time};
use normalize::pg::round_f;
use pack::{tri, Run, StateFile, StringTable, NONE, NO_TIME};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// `WEIGHT_TYPES` in `src/lib/normalize.ts`: price per gram means something.
pub const WEIGHT_TYPES: [ProductType; 5] =
    [ProductType::Flower, ProductType::PreRolls, ProductType::InfusedPreRolls, ProductType::Concentrates, ProductType::VapePens];
/// `DOSE_TYPES`: price per 100 mg THC means something.
pub const DOSE_TYPES: [ProductType; 2] = [ProductType::Edibles, ProductType::Drinks];

const DAY_MS: i64 = 86_400_000;
/// Events the search lists: the newest 5 within 60 days.
const EVENT_DAYS: i64 = 60;
const EVENTS_KEPT: usize = 5;

fn re(p: &str) -> regex::Regex {
    regex::Regex::new(&format!("(?i){p}")).unwrap()
}

/// Postgres's `\m` and `\M` are `\b{start}` and `\b{end}` here.
macro_rules! pg_re {
    ($p:literal) => {{
        static R: LazyLock<regex::Regex> = LazyLock::new(|| re(&$p.replace(r"\m", r"\b{start}").replace(r"\M", r"\b{end}")));
        &*R
    }};
}

/// `deal_kind_of` in db/schema.sql: an item's own deal title as a kind.
pub fn deal_kind_of(title: Option<&str>) -> Option<DealKind> {
    let t = title?;
    if t.trim_matches(' ').is_empty() {
        return None;
    }
    let m = |r: &regex::Regex| r.is_match(t);
    Some(if m(pg_re!(r"\m(bogo|b[0-9]+g[0-9]+|2\s*for\s*1)\M")) || m(pg_re!(r"\mbuy\s+(one|[0-9]+)\s*,?\s*get\s+(one|[0-9]+)")) {
        DealKind::Bogo
    } else if m(pg_re!(r"[0-9]+(\.[0-9]+)?\s*(g|grams?|oz|ct|pk|pack)?\s*(/|for)\s*\$\s*[0-9]+"))
        || m(pg_re!(r"\m[0-9]+\s*for\s*[0-9]+"))
        || m(pg_re!(r"bundle|mix\s*(and|&|n)\s*match"))
    {
        DealKind::Bundle
    } else if m(pg_re!(r"[0-9]{1,2}(\.[0-9]+)?\s*%\s*off|percent\s*off")) {
        DealKind::PctOff
    } else if m(pg_re!(r"\$\s*[0-9]+(\.[0-9]{1,2})?\s*off")) {
        DealKind::DollarOff
    } else if m(pg_re!(r"\m(loyalty|points|rewards?|punch\s*card)\M")) {
        DealKind::Loyalty
    } else {
        DealKind::Sale
    })
}

/// `flower_kind_of`: the kind of flower by the stores' own labels; none for other types.
pub fn flower_kind_of(product_type: Option<ProductType>, subtype: Option<&str>, name: &str, infused: Option<bool>) -> Option<&'static str> {
    if product_type != Some(ProductType::Flower) {
        return None;
    }
    let sub = |r: &regex::Regex| subtype.is_some_and(|s| r.is_match(s));
    Some(if pg_re!(r"\m(shake|trim)\M").is_match(name) || sub(pg_re!("shake|trim")) {
        "Shake"
    } else if sub(pg_re!("ground")) || pg_re!(r"\mground\M").is_match(name) {
        "Ground"
    } else if sub(pg_re!("small")) || pg_re!(r"\msmalls\M").is_match(name) {
        "Smalls"
    } else if infused == Some(true) || sub(pg_re!("infused")) {
        "Infused"
    } else if sub(pg_re!("bud")) {
        "Buds"
    } else {
        "Flower"
    })
}

/// `tier_of`: the shelf a store puts in an item's name.
pub fn tier_of(name: &str) -> Option<&'static str> {
    let m = |r: &regex::Regex| r.is_match(name);
    [
        (pg_re!(r"\mtop[\s-]*shelf\M"), "Top shelf"),
        (pg_re!(r"\mmid[\s-]*shelf\M"), "Mid shelf"),
        (pg_re!(r"\mexotics?\M"), "Exotic"),
        (pg_re!(r"\mpremium\M"), "Premium"),
        (pg_re!(r"\mreserve\M"), "Reserve"),
        (pg_re!(r"\mvip\M"), "VIP"),
        (pg_re!(r"\mmids\M"), "Mids"),
        (pg_re!(r"\mcraft\M"), "Craft"),
        (pg_re!(r"\mvalue\M"), "Value"),
    ]
    .into_iter()
    .find(|(r, _)| m(r))
    .map(|(_, t)| t)
}

/// The type the search files an item under: Seeds and Clones out of Other (Dutchie, Jane, store websites) and
/// Cultivation (Weedmaps) by their subtype.
pub fn kind_of(product_type: Option<ProductType>, subtype: Option<&str>, name: &str, thc_mg: Option<f64>) -> Option<ProductType> {
    if matches!(product_type, Some(ProductType::Edibles | ProductType::Drinks)) && is_plain_snack(name, thc_mg) {
        return Some(ProductType::Other);
    }
    if matches!(product_type, Some(ProductType::Other | ProductType::Cultivation)) {
        let s = subtype.unwrap_or("").trim().to_lowercase();
        if s == "seed" || s == "seeds" {
            return Some(ProductType::Seeds);
        }
        if s == "clone" || s == "clones" {
            return Some(ProductType::Clones);
        }
    }
    product_type
}

/// The type a store's own filing gets wrong in an obvious way: a tincture, capsule or lotion filed under a type sold
/// by weight ("Chronic Health - Tincture - 100mg - 1oz" as a concentrate) is Wellness, as the sources file tinctures,
/// so its fluid ounce isn't 28 g of concentrate at $0.43/g. RSO and FECO stay concentrates.
pub fn type_of(product_type: Option<ProductType>, name: &str) -> Option<ProductType> {
    static NOT_BY_WEIGHT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:tinctures?|capsules?|softgels?|topicals?|lotions?|salves?|transdermal|fl\.? ?oz)\b").expect("wellness words")
    });
    // Food filed by weight (a CBG honey stick as a concentrate, Portland) is an edible; pet treats (Baltimore's
    // "Gruffies ... Joint & Hip Treats" as pre-rolls) aren't cannabis for people at all.
    static FOOD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:gumm(?:y|ies)|honey ?sticks?|chews|lozenges?|mints)\b").expect("food words"));
    // Strains named for animals ("Cat Piss", "Dog Walker") stay: only words that mean a pet product.
    static PETS: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:for (?:dogs|cats|pets)|(?:dog|pet|cat|hip) treats?|canine|k9)\b").expect("pet words"));
    // A pre-roll filed as flower, a concentrate or a vape ("Packarillo Infused Mini Blunt" as a concentrate,
    // "Maui OG | 1g | Infused Pre-Roll" as a cartridge): about 18,000 in every state's file on 2026-11-21, compared
    // with the wrong type's prices and listed under it. Not a name that's also a pen, a cone or flower to roll.
    static PRE_ROLL: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:pre[\s-]*rolls?|prerolls?|joints?|blunts?|cannons?|dogwalkers?)\b").expect("pre-roll words"));
    static NOT_PRE_ROLL: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:carts?|cartridges?|vapes?|disposables?|pods?|aio|all[\s-]*in[\s-]*one|510|pens?|cones?|papers?|wraps?|ready[\s-]*to[\s-]*roll|shake|grind|ground|trim|e[\s-]*joints?|hemparillos?|royal\s*blunts?)\b")
            .expect("not pre-roll words")
    });
    static INFUSED: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:infused|diamonds?|kief|rosin|resin|distillate|caviar|moon\s*rocks?|twax|hash\s*holes?|bubble\s*hash)\b").expect("infused words")
    });
    match product_type {
        Some(_) if PETS.is_match(name) => Some(ProductType::Other),
        Some(t) if t.by_weight() && NOT_BY_WEIGHT.is_match(name) => Some(ProductType::Wellness),
        Some(t) if t.by_weight() && FOOD.is_match(name) => Some(ProductType::Edibles),
        Some(t @ (ProductType::Flower | ProductType::Concentrates | ProductType::VapePens))
            if PRE_ROLL.is_match(name) && !NOT_PRE_ROLL.is_match(name) =>
        {
            Some(if INFUSED.is_match(name) || t == ProductType::Concentrates { ProductType::InfusedPreRolls } else { ProductType::PreRolls })
        }
        t => t,
    }
}

/// A store's ordinary snack or soda filed under Edibles or Drinks ("Doritos Nacho Cheese 1oz", "Brisk Lemon Tea"):
/// a household brand's name with no dose in it and no THC from the source. Infused copies always state their mg.
fn is_plain_snack(name: &str, thc_mg: Option<f64>) -> bool {
    static BRANDS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)\b(?:doritos|cheetos|fritos|funyuns|lays|lay's|ruffles|pringles|takis|tostitos|sun ?chips|cheez[- ]?its?|",
            r"goldfish|oreos?|chips ahoy|pop[- ]?tarts|rice krispies|snickers|reese'?s|kit ?kat|m&m'?s|twix|hershey'?s|",
            r"brisk|coca[- ]?cola|coke|pepsi|sprite|fanta|mountain dew|mtn dew|dr\.? ?pepper|red ?bull|monster energy|",
            r"gatorade|powerade|arizona|snapple|lipton|fiji|dasani|aquafina|smartwater|vitamin ?water|celsius|",
            r"slim ?jim|jack link'?s|airheads|nerds rope|sour patch|swedish fish|haribo|jolly ranchers?|starburst|warheads)\b"
        ))
        .expect("snack brands")
    });
    thc_mg.is_none_or(|m| m == 0.0 || m.is_nan()) && normalize::dose::package_mg(name).is_none() && BRANDS.is_match(name)
}

/// The price that sorts a row with no discounts: `round(price, 2)`, and per gram `round(eff / weight, 2)` for the
/// weight types.
pub fn default_eff(product_type: Option<ProductType>, price: f64, weight_g: Option<f64>) -> (f64, Option<f64>) {
    let eff = round_f(price, 2);
    let ppg = match weight_g {
        Some(w) if w > 0.0 && product_type.is_some_and(|t| WEIGHT_TYPES.contains(&t)) => Some(round_f(eff / w, 2)),
        _ => None,
    };
    (eff, ppg)
}

/// Strings from the store, each looked up once.
struct Texts<'v, V: View> {
    v: &'v V,
    table: StringTable,
    seen: HashMap<StrId, u32>,
}

impl<V: View> Texts<'_, V> {
    fn id(&mut self, id: StrId) -> Result<u32> {
        if let Some(x) = self.seen.get(&id) {
            return Ok(*x);
        }
        let text = self.v.text(id)?.unwrap_or_default();
        let x = self.table.id(&text);
        self.seen.insert(id, x);
        Ok(x)
    }

    /// An address cut in two (`pack::split_url`): the shared start's string id and the end's; NONE and NONE for none.
    fn url(&mut self, id: Option<StrId>) -> Result<(u32, u32)> {
        let Some(id) = id else { return Ok((NONE, NONE)) };
        let Some(whole) = self.v.text(id)? else { return Ok((NONE, NONE)) };
        let (head, tail) = pack::split_url(&whole);
        Ok((if head.is_empty() { NONE } else { self.table.id(head) }, self.table.id(tail)))
    }

    fn opt(&mut self, id: Option<StrId>) -> Result<u32> {
        id.map_or(Ok(NONE), |i| self.id(i))
    }

    fn text(&mut self, text: &str) -> u32 {
        self.table.id(text)
    }

    fn of(&mut self, text: Option<&str>) -> u32 {
        self.table.opt(text)
    }
}

/// What the price history says of one price, as of `now`: the first observation, the 30-day low and high, and when
/// the current sale started (the search's history query).
fn history_badges(points: &[model::PricePoint], now: Time) -> (i64, f64, f64, i64) {
    let since = now.0 - 30 * DAY_MS;
    let tracked = points.iter().map(|p| p.observed_at.0).min().unwrap_or(NO_TIME);
    let recent = points.iter().filter(|p| p.observed_at.0 > since).map(|p| p.price);
    let min30 = recent.clone().fold(f64::NAN, f64::min);
    let max30 = recent.fold(f64::NAN, f64::max);
    let last_off = points.iter().filter(|p| p.on_sale != Some(true)).map(|p| p.observed_at.0).max().unwrap_or(i64::MIN);
    let sale_since = points.iter().filter(|p| p.on_sale == Some(true) && p.observed_at.0 > last_off).map(|p| p.observed_at.0).min().unwrap_or(NO_TIME);
    (tracked, min30, max30, sale_since)
}

/// Puts a text's words in the word index (`pack::TextIndex`), once per text.
fn index_text(index: &mut BTreeMap<u32, Vec<u32>>, words: &mut StringTable, id: u32, text: Option<&str>) {
    let Some(text) = text else { return };
    if id == NONE || index.contains_key(&id) {
        return;
    }
    let mut ws: Vec<u32> = text.to_lowercase().split(normalize::js::is_space).filter(|w| !w.is_empty()).map(|w| words.id(w)).collect();
    ws.sort_unstable();
    ws.dedup();
    index.insert(id, ws);
}

/// The sizes the Reports screen's medians compare (`SIZES` in `/api/stats`).
const MEDIAN_SIZES: [(ProductType, f64); 9] = [
    (ProductType::Flower, 1.0), (ProductType::Flower, 3.5), (ProductType::Flower, 7.0), (ProductType::Flower, 14.0),
    (ProductType::Flower, 28.0), (ProductType::PreRolls, 1.0), (ProductType::Concentrates, 1.0), (ProductType::VapePens, 0.5),
    (ProductType::VapePens, 1.0),
];

/// `percentile_cont(0.5)` over values sorted ascending.
fn median(sorted: &[f64]) -> f64 {
    let pos = 0.5 * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    if lo == hi { sorted[lo] } else { sorted[lo] + (pos - lo as f64) * (sorted[hi] - sorted[lo]) }
}

/// Prices gathered for a median: the values and the stores they came from.
#[derive(Default)]
struct Gathered {
    values: Vec<f64>,
    stores: std::collections::HashSet<u32>,
}

impl Gathered {
    fn add(&mut self, value: f64, store: u32) {
        self.values.push(value);
        self.stores.insert(store);
    }

    fn median(&mut self) -> f64 {
        self.values.sort_by(f64::total_cmp);
        median(&self.values)
    }
}

/// A median's place: none for the whole state, or a city (none inside for stores with no city).
type Place = Option<Option<String>>;

/// The Reports screen's numbers for a state: the price trend (with the US's), the medians by size for the state and
/// each city, potHole's median eighth against WeedBuddy's, and the US-wide day-of-week patterns, store counts and
/// newest events.
fn reports<V: View>(v: &V, st: State, t: &mut Texts<'_, V>, medians: HashMap<(Place, u8, u64), Gathered>,
    mut eighths: HashMap<Place, Gathered>) -> Result<pack::Reports> {
    let mut r = pack::Reports::default();
    for (day, s, category, d) in v.trend()? {
        if s.is_none() || s == Some(st) {
            r.trend.push(pack::TrendRow {
                day, us: s.is_none(), category, items: d.items, up: d.up, down: d.down, log_paid: d.log_paid, log_shelf: d.log_shelf,
            });
        }
    }
    // HAVING count(*) >= 3; the state's rows first, then each city's.
    let mut rows: Vec<_> = medians.into_iter().filter(|(_, g)| g.values.len() >= 3).collect();
    rows.sort_by(|a, b| (a.0.0.is_some(), &a.0.0, a.0.1, a.0.2).cmp(&(b.0.0.is_some(), &b.0.0, b.0.1, b.0.2)));
    for ((city, ty, w), mut g) in rows {
        let m = pack::Median {
            // A store with no city is shown under "" among the cities.
            city: city.map_or(NONE, |c| t.text(c.as_deref().unwrap_or(""))),
            product_type: ty, weight_g: f64::from_bits(w), median_ppg: round_f(g.median(), 2),
            prices: g.values.len() as u32, stores: g.stores.len() as u32,
        };
        r.medians.push(m);
    }
    // WeedBuddy's rules: recreational menus, an eighth between $8 and $120, at least 50 prices for a state and 15 for
    // a city.
    for (source, s, city, size, o) in v.outside_medians()? {
        if source != "weedbuddy" || s != st || size != "3.5 g" {
            continue;
        }
        let key = if city.is_empty() { None } else { Some(Some(city.to_lowercase())) };
        let least = if city.is_empty() { 50 } else { 15 };
        let Some(g) = eighths.get_mut(&key).filter(|g| g.values.len() >= least) else { continue };
        let c = pack::Compare {
            city: if city.is_empty() { NONE } else { t.text(&city) },
            theirs: o.median, sample: o.sample.map_or(-1, i64::from), as_of: o.as_of.0,
            ours: g.median(), prices: g.values.len() as u32, stores: g.stores.len() as u32,
        };
        r.compare.push(c);
    }
    (r.tracked_since, r.weekdays_at) = (NO_TIME, NO_TIME);
    if let Some(w) = v.meta_text("weekdays")?.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        for d in w["days"].as_array().into_iter().flatten() {
            let n = |k: &str| d[k].as_u64().unwrap_or(0) as u32;
            r.weekdays.push(pack::Weekday {
                dow: n("dow") as u8, drops: n("drops"), rises: n("rises"), sales_started: n("sales_started"),
                avg_change_pct: d["avg_change_pct"].as_f64().unwrap_or(f64::NAN),
            });
        }
        r.tracked_since = w["since"].as_i64().unwrap_or(NO_TIME);
        r.changes = w["changes"].as_u64().unwrap_or(0);
        r.weekdays_at = w["at"].as_i64().unwrap_or(NO_TIME);
    }
    for s in State::all() {
        let n = v.stores_in(s)?.len() as u32;
        if n > 0 {
            r.store_counts.push((s.code(), n));
        }
    }
    for (id, at, e) in v.newest_events(100)? {
        let store = v.store(id)?;
        let ev = pack::UsEvent {
            kind: t.id(e.kind)?, detail: t.id(e.detail)?, at: at.0, store_id: id,
            store_name: match &store {
                Some(s) => t.id(s.name)?,
                None => NONE,
            },
            city: t.opt(store.as_ref().and_then(|s| s.city))?,
        };
        r.events.push(ev);
    }
    Ok(r)
}

/// A file built on the previous one is rebuilt from scratch once this share of its string table is text nothing uses.
pub const REBUILD_UNUSED: f64 = 0.25;

/// One state's file as of `now`, at refresh sequence `seq`. With `base` (the state's previous file), texts keep their
/// string ids and products their group numbers, so a delta between the two files is only what changed.
/// Hours a menu can go unread, while its source goes on reading others, before its items are left out of the state
/// files: 24, or `POTHOLE_MENU_MAX_HOURS`. A menu is read every 12-hour refresh, so one missed refresh still shows it.
pub fn max_menu_hours() -> f64 {
    std::env::var("POTHOLE_MENU_MAX_HOURS").ok().and_then(|v| v.parse().ok()).filter(|h: &f64| *h > 0.0).unwrap_or(24.0)
}

/// Hours a menu stays whatever its source is doing: 48, or `POTHOLE_MENU_DOWN_HOURS`. A source that stops answering
/// (Dutchie, 2026-11-23, for 90 minutes) keeps the menus it last read this long, time to put it right, instead of
/// every one of them going at 24 hours.
pub fn down_menu_hours() -> f64 {
    std::env::var("POTHOLE_MENU_DOWN_HOURS").ok().and_then(|v| v.parse().ok()).filter(|h: &f64| *h > 0.0).unwrap_or(48.0).max(max_menu_hours())
}

/// The oldest menu time shown for a source that last read a menu (any store's) at `newest`: `max_hours` before that,
/// so a store the source stopped reading goes a day after the source went on without it, and never more than
/// `down_hours` before `now`.
fn oldest_shown(newest: Option<i64>, now: i64, max_hours: f64, down_hours: f64) -> i64 {
    let h = |hours: f64| (hours * 3_600_000.0) as i64;
    (newest.unwrap_or(now).min(now) - h(max_hours)).max(now - h(down_hours))
}

pub fn build(v: &impl View, st: State, seq: u64, now: Time, base: Option<&pack::ArchivedStateFile>) -> Result<StateFile> {
    let base = base.filter(|b| b.state == st.code() && b.version.to_native() == pack::FORMAT_VERSION);
    let (f, unused) = build_on(v, st, seq, now, base)?;
    if base.is_some() && unused > REBUILD_UNUSED {
        return Ok(build_on(v, st, seq, now, None)?.0);
    }
    Ok(f)
}

/// A product group's key: the product (its product key's text, or the item when it has none) and the weight.
type GroupKey = ((u8, u64), u64);

fn group_key(product_key: u32, item: u64, weight_g: f64) -> GroupKey {
    let product = if product_key == NONE { (1u8, item) } else { (0u8, u64::from(product_key)) };
    (product, if weight_g.is_nan() { -1.0f64 } else { weight_g }.to_bits())
}

fn build_on(v: &impl View, st: State, seq: u64, now: Time, base: Option<&pack::ArchivedStateFile>) -> Result<(StateFile, f64)> {
    // POTHOLE_PACK_TIMES=1 prints where the build's time went (seconds): the last file's tables, reading each store's
    // items, their texts, sorting them by type and kind (the regexes), the word index, their prices, the prices'
    // history, and the rest.
    let started = std::time::Instant::now();
    let mut spent = [0.0f64; 7];
    let since = |t: std::time::Instant| t.elapsed().as_secs_f64();
    let table = base.map_or_else(StringTable::default, |b| StringTable::from_previous(&b.strings));
    let mut t = Texts { v, table, seen: HashMap::new() };
    // Each source's oldest menu time shown (`oldest_shown`), from when it last read any menu anywhere.
    let mut oldest_by_source: Vec<(Source, i64)> = Vec::new();
    for source in Source::ALL {
        let newest = v.listings_of(*source)?.iter().filter_map(|(_, l)| l.menu_fetched_at).map(|x| x.0).max();
        oldest_by_source.push((*source, oldest_shown(newest, now.0, max_menu_hours(), down_menu_hours())));
    }
    let mut words = base.map_or_else(StringTable::default, |b| StringTable::from_previous(&b.text.words));
    let mut index: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    // For the Reports screen: prices per gram at the median sizes by place, type and weight; and recreational eighths
    // by place (cities in lower case).
    let mut medians: HashMap<(Place, u8, u64), Gathered> = HashMap::new();
    let mut eighths: HashMap<Place, Gathered> = HashMap::new();
    let mut f = StateFile { version: pack::FORMAT_VERSION, state: st.code(), seq, built_at: now.0, ..Default::default() };
    let nan = |x: Option<f64>| x.unwrap_or(f64::NAN);
    let mut ids = v.stores_in(st)?;
    ids.sort_unstable();
    // Default order keys, by price row.
    let mut keys: Vec<(bool, f64, f64, u64, u8)> = Vec::new();
    let mut group_ids: HashMap<GroupKey, u32> = HashMap::new();
    let mut groups = 0u32;
    // Products merged by hand: an item's key is the one it was merged into (the SQL's COALESCE(pm.to_key, product_key)).
    let merges: HashMap<String, String> = v.merges()?.into_iter().map(|(from, to, _)| (from, to)).collect();
    if let Some(b) = base {
        for r in 0..b.prices.item.len() {
            let i = b.prices.item[r].to_native() as usize;
            let g = b.prices.group[r].to_native();
            group_ids.insert(group_key(b.items.product_key[i].to_native(), b.items.id[i].to_native(), b.prices.weight_g(r)), g);
            groups = groups.max(g + 1);
        }
    }
    spent[0] = since(started);
    // The few size-source texts, read once.
    let mut source_texts: HashMap<StrId, String> = HashMap::new();
    // Each type's price per gram in this state by size, as the last flags run found them (`flags::SizeMedians`).
    let size_medians = crate::flags::SizeMedians::load(v, st)?;
    // Whether a flag's text is a source's "name says ... but price is for ..." (`save::is_name_note`).
    let mut name_notes: HashMap<StrId, bool> = HashMap::new();
    for id in ids {
        let Some(s) = v.store(id)? else { continue };
        let row = f.stores.id.len() as u32;
        let ss = &mut f.stores;
        ss.id.push(id);
        ss.name.push(t.id(s.name)?);
        ss.address.push(t.opt(s.address)?);
        ss.city.push(t.opt(s.city)?);
        ss.zip.push(t.opt(s.zip)?);
        ss.phone.push(t.opt(s.phone)?);
        ss.lat_e6.push(s.lat_e6);
        ss.lon_e6.push(s.lon_e6);
        ss.lat.push(f64::from(s.lat_e6) / 1e6);
        ss.lon.push(f64::from(s.lon_e6) / 1e6);
        let start = f.spans.len() as u32;
        let mut closed = 0u8;
        match &s.hours {
            Some(h) => {
                for (day, spans) in h.days.iter().enumerate() {
                    match spans {
                        Some(list) if list.is_empty() => closed |= 1 << day,
                        Some(list) => f.spans.extend(list.iter().map(|x| pack::Span { day: day as u8, open: x.open, close: x.close })),
                        None => {}
                    }
                }
            }
            None => closed = 0xFF,
        }
        let ss = &mut f.stores;
        ss.hours.push(Run { start, len: f.spans.len() as u32 - start });
        ss.closed_days.push(closed);
        ss.timezone.push(t.opt(s.timezone)?);
        ss.license.push(model::code_of(s.license));
        ss.license_number.push(t.opt(s.license_number)?);
        ss.services.push(s.services.map_or(0xFF, |b| b.0 as u8));
        ss.website.push(match v.website(id)? {
            Some(w) => t.id(w.url)?,
            None => NONE,
        });
        // Flags.
        let start = f.flags.len() as u32;
        for flag in v.flags_of(id)? {
            let x = t.text(&flag);
            f.flags.push(x);
        }
        f.stores.flags.push(Run { start, len: f.flags.len() as u32 - start });
        // Listings.
        let start = f.listings.len() as u32;
        for (_, l) in v.sources_of(id)? {
            let listing = pack::Listing {
                source: l.source.code(),
                name: t.opt(l.name)?,
                menu_url: t.opt(l.menu_url)?,
                taxes_included_flag: tri(l.taxes_included_flag),
                says_out_the_door: tri(l.says_out_the_door),
                menu_fetched_at: l.menu_fetched_at.map_or(NO_TIME, |x| x.0),
                menu_status: t.opt(l.menu_status)?,
                menu_note: t.opt(l.menu_note)?,
                paid_placement: t.opt(l.paid_placement)?,
            };
            f.listings.push(listing);
        }
        f.stores.listings.push(Run { start, len: f.listings.len() as u32 - start });
        // The newest events within 60 days.
        let start = f.events.len() as u32;
        let mut events = v.events_of(id)?;
        events.sort_by_key(|(at, _)| std::cmp::Reverse(at.0));
        for (at, e) in events.into_iter().filter(|(at, _)| at.0 > now.0 - EVENT_DAYS * DAY_MS).take(EVENTS_KEPT) {
            let ev = pack::Event { store: row, at: at.0, kind: t.id(e.kind)?, detail: t.id(e.detail)? };
            f.events.push(ev);
        }
        f.stores.events.push(Run { start, len: f.events.len() as u32 - start });
        // Deals still running.
        let start = f.deals.len() as u32;
        for source in Source::ALL {
            for (_, d) in v.deals_of(id, *source)? {
                if d.ends_at.is_some_and(|e| e.0 <= now.0) {
                    continue;
                }
                let deal = pack::Deal {
                    store: row,
                    source: source.code(),
                    title: t.id(d.title)?,
                    kind: model::code_of(d.kind),
                    discount_label: t.opt(d.discount_label)?,
                    pct: nan(d.pct),
                    amount: nan(d.amount),
                    eligibility: u32::from(d.eligibility.0),
                    weekdays: d.weekdays.0,
                    ends_at: d.ends_at.map_or(NO_TIME, |x| x.0),
                    detail: t.opt(d.detail)?,
                };
                f.deals.push(deal);
            }
        }
        f.stores.deals.push(Run { start, len: f.deals.len() as u32 - start });
        // The live menu. An item's time is when its menu was last fetched: a refresh that found the menu the same
        // (`save::Saved::Same`) moves only its listing's time, so that counts too, when the store has one listing from
        // the item's source (with two, the item's own listing isn't known).
        let mut menu_at: Vec<(Source, i64, u32)> = Vec::new();
        for (_, l) in v.sources_of(id)? {
            let at = l.menu_fetched_at.map_or(i64::MIN, |x| x.0);
            match menu_at.iter_mut().find(|(src, ..)| *src == l.source) {
                Some(e) => e.2 += 1,
                None => menu_at.push((l.source, at, 1)),
            }
        }
        let item_time = |it: &model::Item| {
            let listing = menu_at.iter().find(|(src, _, n)| *src == it.source && *n == 1).map_or(i64::MIN, |e| e.1);
            it.fetched_at.0.max(listing)
        };
        let store_city = v.opt_text(s.city)?;
        let item_start = f.items.id.len() as u32;
        let at = std::time::Instant::now();
        // Not shown when its source has gone on reading menus for `max_menu_hours` without this one (a store gone from
        // its source): a price from yesterday that may be gone today does no one any good (Joseph, 2026-11-22).
        let oldest = |src: Source| oldest_by_source.iter().find(|(x, _)| *x == src).map_or(i64::MIN, |e| e.1);
        let mut items: Vec<(Vec<u8>, model::Item)> =
            v.items_of(id)?.into_iter().filter(|(_, i)| i.removed_at.is_none() && item_time(i) >= oldest(i.source)).collect();
        items.sort_by_key(|(_, i)| i.id);
        spent[1] += since(at);
        for (key, mut it) in items {
            let irow = f.items.id.len() as u32;
            let at = std::time::Instant::now();
            let name = v.text(it.name)?.unwrap_or_default();
            let brand = v.opt_text(it.brand)?;
            let subtype = v.opt_text(it.subtype)?;
            let deal_title = v.opt_text(it.deal_title)?;
            spent[2] += since(at);
            let at = std::time::Instant::now();
            it.product_type = type_of(it.product_type, &name);
            let (flower_kind, shelf) = (flower_kind_of(it.product_type, subtype.as_deref(), &name, it.infused), tier_of(&name));
            let (kind, deal_kind) = (kind_of(it.product_type, subtype.as_deref(), &name, it.thc_mg), deal_kind_of(deal_title.as_deref()));
            spent[3] += since(at);
            let sid = crate::item_key_parts(&key).map(|p| p.2).unwrap_or_default();
            let it_ = &it;
            let brand_lower = brand.as_ref().map(|b| b.to_lowercase());
            let product_key = if merges.is_empty() {
                t.opt(it_.product_key)?
            } else {
                let own = v.opt_text(it_.product_key)?;
                t.of(own.as_deref().map(|k| merges.get(k).map_or(k, String::as_str)))
            };
            let x = (
                t.text(&sid), t.text(&name), t.of(brand.as_deref()), t.of(brand_lower.as_deref()), t.of(subtype.as_deref()),
                t.url(it_.item_url)?, t.url(it_.image_url)?, t.of(deal_title.as_deref()), product_key,
                t.of(flower_kind), t.of(shelf),
            );
            let at = std::time::Instant::now();
            index_text(&mut index, &mut words, x.1, Some(&name));
            index_text(&mut index, &mut words, x.2, brand.as_deref());
            index_text(&mut index, &mut words, x.4, subtype.as_deref());
            spent[4] += since(at);
            let its = &mut f.items;
            its.id.push(it.id);
            its.store.push(row);
            its.source.push(it.source.code());
            its.source_item_id.push(x.0);
            its.name.push(x.1);
            its.brand.push(x.2);
            its.brand_lower.push(x.3);
            its.product_type.push(model::code_of(it.product_type));
            its.kind.push(model::code_of(kind));
            its.subtype.push(x.4);
            its.strain.push(model::code_of(it.strain));
            its.strain_source.push(model::code_of(it.strain_source));
            its.form.push(model::code_of(it.form));
            its.infused.push(tri(it.infused));
            its.license.push(model::code_of(it.license));
            its.thc.push(nan(it.thc.map(|p| p.value)));
            its.thc_unit.push(model::code_of(it.thc.and_then(|p| p.unit)));
            its.thca.push(nan(it.thca));
            // An edible's or drink's THC as its whole package, from its name when it gives it ("100mg | 10ct"), as
            // searches count it: worked out once here instead of in every search (`search::dose_mg`), which read every
            // edible's name in the area to do it.
            let thc_mg = match it.product_type {
                Some(ProductType::Edibles | ProductType::Drinks) => normalize::dose::package_mg(&name).or(it.thc_mg),
                _ => it.thc_mg,
            };
            its.thc_mg.push(nan(thc_mg));
            its.cbd.push(nan(it.cbd.map(|p| p.value)));
            its.cbd_unit.push(model::code_of(it.cbd.and_then(|p| p.unit)));
            its.item_url_head.push(x.5.0);
            its.item_url.push(x.5.1);
            its.image_url_head.push(x.6.0);
            its.image_url.push(x.6.1);
            its.fetched_at.push(pack::secs(item_time(&it)));
            its.deal_title.push(x.7);
            its.deal_kind.push(model::code_of(deal_kind));
            its.product_key.push(x.8);
            its.flower_kind.push(x.9);
            its.shelf.push(x.10);
            let start = f.terpenes.len() as u32;
            for tp in it.terpenes.iter().flatten() {
                let n = t.id(tp.name)?;
                f.terpenes.push(n);
            }
            f.items.terpenes.push(Run { start, len: f.terpenes.len() as u32 - start });
            // Its prices.
            let price_start = f.prices.item.len() as u32;
            let at = std::time::Instant::now();
            let mut prices = v.prices_of(&key)?;
            prices.sort_by_key(|p| p.tier);
            crate::save::drop_repeated_sizes(&mut prices);
            // Sizes from the name, read as today (`save::name_size_now`): each tier changed, with its source now.
            let mut sources_now: Vec<(u8, String)> = Vec::new();
            for p in prices.iter_mut() {
                let Some(ws) = p.weight_source else { continue };
                let ws = match source_texts.get(&ws) {
                    Some(t) => t.clone(),
                    None => {
                        let t = v.text(ws)?.unwrap_or_default();
                        source_texts.insert(ws, t.clone());
                        t
                    }
                };
                if let Some((w, now)) = crate::save::name_size_now(&ws, &name, p.price, p.weight_g) {
                    p.weight_g = w;
                    p.price_per_g = normalize::weights::price_per_gram(Some(p.price), w, it.product_type.map_or("", |t| t.text()));
                    sources_now.push((p.tier, now));
                }
            }
            for p in &prices {
                if let Some(id) = p.label
                    && !source_texts.contains_key(&id)
                {
                    let t = v.text(id)?.unwrap_or_default();
                    source_texts.insert(id, t);
                }
            }
            let fixed = crate::save::fix_sizes_with(it.product_type, &name, &mut prices, Some(&size_medians), |p| {
                // After `name_size_now`: a size it changed has its source in `sources_now`.
                let source = match sources_now.iter().find(|(tier, _)| *tier == p.tier) {
                    Some((_, now)) => Some(now.clone()),
                    None => p.weight_source.and_then(|id| source_texts.get(&id).cloned()),
                };
                (source, p.label.and_then(|id| source_texts.get(&id).cloned()))
            });
            let (pack_fixes, listed_fits) = (fixed.changed, fixed.listed_fits);
            spent[5] += since(at);
            for p in prices {
                let at = std::time::Instant::now();
                let points = v.history_of(&key, p.tier)?;
                spent[6] += since(at);
                let (tracked, min30, max30, sale_since) = history_badges(&points, now);
                let history = Run { start: f.history_at.len() as u32, len: points.len() as u32 };
                for h in &points {
                    f.history_at.push(pack::secs(h.observed_at.0));
                    f.history_price.push(pack::fixed(h.price, pack::FINE));
                    f.history_sale.push(tri(h.on_sale));
                }
                let fl = f.flags.len() as u32;
                // A source's "name says ... but price is for ..." that no longer holds is left out.
                let disagrees = crate::save::name_still_disagrees(&name, p.weight_g) && !listed_fits.contains(&p.tier);
                for x in &p.flags {
                    if !disagrees {
                        let is_note = match name_notes.get(x) {
                            Some(b) => *b,
                            None => {
                                let b = v.text(*x)?.is_some_and(|t| crate::save::is_name_note(&t));
                                name_notes.insert(*x, b);
                                b
                            }
                        };
                        if is_note {
                            continue;
                        }
                    }
                    let n = t.id(*x)?;
                    f.flags.push(n);
                }
                let fix = pack_fixes.iter().find(|(tier, ..)| *tier == p.tier);
                if let Some((_, note, _)) = fix {
                    f.flags.push(t.text(note));
                }
                let al = f.flags.len() as u32;
                for x in &p.auto_flags {
                    let n = t.id(*x)?;
                    f.flags.push(n);
                }
                let end = f.flags.len() as u32;
                let (label, mut ws) = (t.opt(p.label)?, t.opt(p.weight_source)?);
                if let Some((_, now)) = sources_now.iter().find(|(tier, _)| *tier == p.tier) {
                    ws = if now.is_empty() { NONE } else { t.text(now) };
                }
                match fix {
                    Some((_, _, Some(source))) => ws = t.text(source),
                    Some((_, _, None)) => ws = NONE,
                    None => {}
                }
                if p.auto_flags.is_empty()
                    && let (Some(ty), Some(w)) = (it.product_type, p.weight_g)
                {
                    if let Some(ppg) = p.price_per_g
                        && MEDIAN_SIZES.iter().any(|(t, size)| *t == ty && (w - size).abs() < 0.01)
                    {
                        medians.entry((None, ty.code(), w.to_bits())).or_default().add(ppg, id);
                        medians.entry((Some(store_city.clone()), ty.code(), w.to_bits())).or_default().add(ppg, id);
                    }
                    if ty == ProductType::Flower
                        && (w - 3.5).abs() < 0.01
                        && (8.0..=120.0).contains(&p.price)
                        && it.license != Some(model::License::Medical)
                    {
                        eighths.entry(None).or_default().add(p.price, id);
                        eighths.entry(Some(store_city.as_ref().map(|c| c.to_lowercase()))).or_default().add(p.price, id);
                    }
                }
                let (eff, ppg) = default_eff(it.product_type, p.price, p.weight_g);
                let ps = &mut f.prices;
                ps.item.push(irow);
                ps.tier.push(p.tier);
                ps.price.push(pack::fixed(p.price, pack::FINE));
                ps.original.push(pack::fixed(nan(p.original_price), pack::FINE));
                ps.on_sale.push(tri(p.on_sale));
                ps.label.push(label);
                ps.weight_g.push(pack::fixed(nan(p.weight_g), pack::FINE));
                ps.weight_source.push(ws);
                ps.price_per_g.push(pack::fixed(nan(p.price_per_g), pack::CENTS));
                ps.price_per_100mg.push(pack::fixed(nan(p.price_per_100mg_thc), pack::CENTS));
                ps.flags.push(Run { start: fl, len: al - fl });
                ps.auto_flags.push(Run { start: al, len: end - al });
                // Flagged prices after the clean ones, as the search's own price-per-gram sort has them.
                keys.push((end != al, ppg.unwrap_or(f64::INFINITY), eff, it.id, p.tier));
                ps.stock.push(p.stock.map_or(-1, |s| s.min(i32::MAX as u32) as i32));
                ps.tracked_since.push(pack::secs(tracked));
                ps.min30.push(pack::fixed(min30, pack::FINE));
                ps.max30.push(pack::fixed(max30, pack::FINE));
                ps.sale_since.push(pack::secs(sale_since));
                ps.history.push(history);
                let g = *group_ids.entry(group_key(x.8, it.id, nan(p.weight_g))).or_insert_with(|| {
                    groups += 1;
                    groups - 1
                });
                ps.group.push(g);
            }
            f.items.prices.push(Run { start: price_start, len: f.prices.item.len() as u32 - price_start });
        }
        let n_items = f.items.id.len() as u32 - item_start;
        f.stores.menu_items.push(n_items);
        f.stores.items.push(Run { start: item_start, len: n_items });
        f.grid.push((pack::grid_cell(s.lat_e6, s.lon_e6), row));
    }
    f.grid.sort_unstable();
    let mut order: Vec<u32> = (0..keys.len() as u32).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&keys[a as usize], &keys[b as usize]);
        x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(x.2.total_cmp(&y.2)).then(x.3.cmp(&y.3)).then(x.4.cmp(&y.4))
    });
    f.order = order;
    f.groups = groups;
    for r in v.tax_rates(st)? {
        let tax = pack::Tax { city: t.id(r.city)?, layer: t.id(r.layer)?, applies_to: t.id(r.applies_to)?, rate: r.rate };
        f.tax.push(tax);
    }
    // The state's rules: purchase limits, the medical-only note and its program.
    for l in trip::limits::LIMITS.iter().filter(|l| l.state == st.usps()) {
        let nan = |x: Option<f64>| x.unwrap_or(f64::NAN);
        let row = pack::Limit {
            license: l.license.code(),
            period: t.text(&l.period),
            flower_g: nan(l.flower_g),
            concentrate_g: nan(l.concentrate_g),
            edible_net_g: nan(l.edible_net_g),
            edible_mg: nan(l.edible_mg),
            equiv_concentrate_g: nan(l.equiv.map(|e| e.0)),
            equiv_edible_100mg: nan(l.equiv.map(|e| e.1)),
            also: t.of(l.also.as_deref()),
            carry: l.carry,
            text: t.text(&l.text),
            source: t.text(&l.source),
        };
        f.rules.limits.push(row);
    }
    let (program, note) = trip::programs::program_of(st.usps());
    f.rules.medical_only = t.of(trip::limits::medical_only_note(Some(st.usps())));
    f.rules.program = t.text(program);
    f.rules.program_note = t.of(note);
    f.rules.programs_as_of = t.text(trip::programs::PROGRAMS_AS_OF);
    if let Some(o) = v.outline(st)? {
        f.outline = o.polygons.clone();
        if let Some((s, w, n, e)) = o.bounds() {
            let since = Time(now.0 - crate::cameras::KEEP_MS * 4);
            let (cams, _) = v.cameras_in(w, s, e, n, since)?;
            for c in cams.into_iter().filter(|c| o.contains(c.lon, c.lat)) {
                let cam = pack::Camera {
                    lat: c.lat, lon: c.lon, alpr: c.alpr, manufacturer: t.opt(c.manufacturer)?, operator: t.opt(c.operator)?,
                    directions: c.directions.clone(),
                };
                f.cameras.push(cam);
            }
            for c in v.suspected_in(w, s, e, n)?.into_iter().filter(|c| o.contains(c.lon, c.lat)) {
                let sc = pack::SuspectedCamera {
                    id: t.id(c.id)?, lat: c.lat, lon: c.lon, confidence: t.id(c.confidence)?, ssid: t.opt(c.ssid)?,
                    last_seen: c.last_seen.map_or(NO_TIME, |x| x.0),
                };
                f.suspected.push(sc);
            }
        }
    }
    f.reports = reports(v, st, &mut t, medians, eighths)?;
    // Word by word (format 8): each word's texts, rising.
    let mut by_word: Vec<Vec<u32>> = vec![Vec::new(); words.len()];
    for (id, ws) in index {
        for w in ws {
            by_word[w as usize].push(id);
        }
    }
    f.text.starts.reserve(by_word.len() + 1);
    f.text.starts.push(0);
    for texts in by_word {
        f.text.texts.extend(texts);
        f.text.starts.push(f.text.texts.len() as u32);
    }
    f.text.words = words.finish();
    let unused = t.table.unused_share();
    f.strings = t.table.finish();
    if std::env::var_os("POTHOLE_PACK_TIMES").is_some() {
        let all = since(started);
        eprintln!(
            "pack {st}: {all:.1} s: the last file's tables {:.1}, items {:.1}, texts {:.1}, types and kinds {:.1}, words {:.1}, prices {:.1}, history {:.1}, the rest {:.1}",
            spent[0], spent[1], spent[2], spent[3], spent[4], spent[5], spent[6], all - spent.iter().sum::<f64>()
        );
    }
    Ok((f, unused))
}

#[cfg(test)]
mod tests {

    #[test]
    fn wellness_filed_by_weight() {
        let c = Some(ProductType::Concentrates);
        assert_eq!(type_of(c, "Chronic Health - Tincture - THC Glycerin (I) (100mg) (1oz)"), Some(ProductType::Wellness));
        assert_eq!(type_of(Some(ProductType::VapePens), "CBD Softgels 30ct"), Some(ProductType::Wellness));
        assert_eq!(type_of(c, "Full Spectrum RSO 1g"), c);
        assert_eq!(type_of(Some(ProductType::Flower), "Blue Dream 3.5g"), Some(ProductType::Flower));
        assert_eq!(type_of(Some(ProductType::Edibles), "Tincture 1000mg"), Some(ProductType::Edibles));
        assert_eq!(type_of(Some(ProductType::PreRolls), "Gruffies 1oz Peanut Butter Joint & Hip Treats"), Some(ProductType::Other));
        assert_eq!(type_of(c, "CBG Honey Stick - Dr. Funny's Medicated Honey"), Some(ProductType::Edibles));
        // Pre-rolls filed under other types.
        assert_eq!(type_of(c, "Packwoods | Packarillo Infused Mini Blunt (I) Pop Rocks 1g"), Some(ProductType::InfusedPreRolls));
        assert_eq!(type_of(Some(ProductType::VapePens), "Maui OG | Sativa | 1g | Infused Pre-Roll"), Some(ProductType::InfusedPreRolls));
        assert_eq!(type_of(Some(ProductType::Flower), "Gummibears - 0.5g Pre Roll"), Some(ProductType::PreRolls));
        assert_eq!(type_of(Some(ProductType::VapePens), "Live Resin 2G Diamond Pen with a Infused Preroll"), Some(ProductType::VapePens));
        assert_eq!(type_of(Some(ProductType::Flower), "Preroll Shake 14g"), Some(ProductType::Flower));
        assert_eq!(type_of(Some(ProductType::Flower), "Blue Dream | Smalls | 7g"), Some(ProductType::Flower));
        assert_eq!(type_of(Some(ProductType::VapePens), "Anchored | Pina | E-Joint"), Some(ProductType::VapePens));
        assert_eq!(type_of(Some(ProductType::VapePens), "Hemparillo Royal Blunts OGK 4pk"), Some(ProductType::VapePens));
        assert_eq!(type_of(Some(ProductType::PreRolls), "Dog Walker OG 1g"), Some(ProductType::PreRolls));
        assert_eq!(type_of(Some(ProductType::Flower), "Cat Piss 3.5g"), Some(ProductType::Flower));
    }
    use super::*;

    /// Two stores carrying the same 3.5 g flower under keys "a" and "b": their own groups, then one group once a is
    /// merged into b, then their own again once the merge is undone.
    #[test]
    fn oldest_menu_shown() {
        const H: i64 = 3_600_000;
        let now = 1000 * H;
        // A source reading now: a day.
        assert_eq!(oldest_shown(Some(now - H), now, 24.0, 48.0), now - 25 * H);
        // A source that stopped 10 hours ago keeps what it read in the day before that.
        assert_eq!(oldest_shown(Some(now - 10 * H), now, 24.0, 48.0), now - 34 * H);
        // Never more than two days, however long it's been down, or with no menu read at all.
        assert_eq!(oldest_shown(Some(now - 100 * H), now, 24.0, 48.0), now - 48 * H);
        assert_eq!(oldest_shown(None, now, 24.0, 48.0), now - 24 * H);
    }

    #[test]
    fn merged_products_share_a_group() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        for (id, key) in [(1u32, "a"), (2, "b")] {
            let row = model::Store {
                id, name: w.string("A store").unwrap(), address: None, city: None, state: State::parse("OK"), zip: None,
                phone: None, lat_e6: 36_870_000, lon_e6: -94_870_000, hours: None, timezone: None, license: None,
                license_number: None, services: None, created_at: Time(0), updated_at: Time(0),
            };
            w.put_store(&row).unwrap();
            let item = model::Item {
                id: u64::from(id), store_id: id, source: Source::Dutchie, name: w.string("Blue Dream").unwrap(), brand: None,
                product_type: Some(ProductType::Flower), subtype: None, strain: None, strain_source: None, form: None,
                infused: None, thc: None, thc_mg: None, thca: None, cbd: None, license: None,
                product_key: Some(w.string(key).unwrap()), catalog_id: None, item_url: None, image_url: None, name_parts: None,
                terpenes: None, deal_title: None, pack_count: None, source_updated_at: None, first_seen_at: None,
                fetched_at: Time(1_792_600_000_000), removed_at: None,
            };
            let k = w.put_item(&format!("item-{id}"), &item).unwrap();
            let price = model::Price {
                tier: 0, price: 30.0, original_price: None, on_sale: None, label: None, weight_g: Some(3.5), weight_source: None,
                price_per_g: None, price_per_100mg_thc: None, flags: vec![], auto_flags: vec![], stock: None,
            };
            w.put_price(&k, &price).unwrap();
        }
        w.commit().unwrap();
        let now = Time(1_792_600_000_000);
        let st = State::parse("OK").unwrap();
        let groups = |f: &StateFile| {
            let text = |k: u32| {
                let (i, ends) = (k as usize, &f.strings.ends);
                let start = if i == 0 { 0 } else { ends[i - 1] as usize };
                String::from_utf8(f.strings.blob[start..ends[i] as usize].to_vec()).unwrap()
            };
            (f.prices.group.clone(), f.items.product_key.iter().map(|&k| text(k)).collect::<Vec<_>>())
        };
        let build_now = |seq| build(&store.read().unwrap(), st, seq, now, None).unwrap();

        let before = build_now(1);
        assert_eq!(groups(&before), (vec![0, 1], vec!["a".to_owned(), "b".to_owned()]));
        let mut w = store.write().unwrap();
        w.merge_products("a", "b", now).unwrap();
        w.commit().unwrap();
        assert_eq!(groups(&build_now(2)), (vec![0, 0], vec!["b".to_owned(), "b".to_owned()]));
        let mut w = store.write().unwrap();
        w.unmerge_product("a", now).unwrap();
        w.commit().unwrap();
        assert_eq!(groups(&build_now(3)), groups(&before));

        // Oklahoma's rules come back from the file as trip's own.
        let bytes = pack::aligned(&pack::write(&before).unwrap());
        let file = pack::open(&bytes).unwrap();
        let ok: Vec<trip::limits::Limit> = trip::limits::LIMITS.iter().filter(|l| l.state == "OK").cloned().collect();
        assert_eq!(trip::limits::limits_in(file), ok);
        assert_eq!(file.strings.get(file.rules.program.to_native()), "medical");
        assert!(file.strings.get(file.rules.medical_only.to_native()).starts_with("Oklahoma has no recreational sales"));
    }

    #[test]
    fn sql_functions() {
        assert_eq!(deal_kind_of(Some("BOGO pre-rolls")), Some(DealKind::Bogo));
        assert_eq!(deal_kind_of(Some("Buy 2, get 1")), Some(DealKind::Bogo));
        assert_eq!(deal_kind_of(Some("2 for $30")), Some(DealKind::Bundle));
        assert_eq!(deal_kind_of(Some("20% off")), Some(DealKind::PctOff));
        assert_eq!(deal_kind_of(Some("$5 off")), Some(DealKind::DollarOff));
        assert_eq!(deal_kind_of(Some("Rewards members")), Some(DealKind::Loyalty));
        assert_eq!(deal_kind_of(Some("Happy hour")), Some(DealKind::Sale));
        assert_eq!(deal_kind_of(Some("  ")), None);
        let flower = Some(ProductType::Flower);
        assert_eq!(flower_kind_of(flower, None, "Shake Mix", None), Some("Shake"));
        assert_eq!(flower_kind_of(flower, Some("Smalls"), "Gelato", None), Some("Smalls"));
        assert_eq!(flower_kind_of(flower, Some("Buds"), "Gelato", Some(true)), Some("Infused"));
        assert_eq!(flower_kind_of(flower, Some("Buds"), "Gelato", None), Some("Buds"));
        assert_eq!(flower_kind_of(flower, None, "Trimmed", None), Some("Flower"));
        assert_eq!(flower_kind_of(Some(ProductType::Edibles), None, "Shake", None), None);
        assert_eq!(tier_of("Top-Shelf OG"), Some("Top shelf"));
        assert_eq!(tier_of("Exotics 3.5g"), Some("Exotic"));
        assert_eq!(tier_of("Midsummer"), None);
        assert_eq!(kind_of(Some(ProductType::Other), Some("Seeds"), "", None), Some(ProductType::Seeds));
        assert_eq!(kind_of(Some(ProductType::Cultivation), Some("Clone"), "", None), Some(ProductType::Clones));
        assert_eq!(kind_of(Some(ProductType::Flower), Some("Seeds"), "", None), Some(ProductType::Flower));
        let e = Some(ProductType::Edibles);
        assert_eq!(kind_of(e, None, "Doritos Nacho Cheese 1oz", None), Some(ProductType::Other));
        assert_eq!(kind_of(Some(ProductType::Drinks), None, "Brisk Lemon Iced Tea 20oz", None), Some(ProductType::Other));
        assert_eq!(kind_of(e, None, "Takis Fuego 100mg", None), e);
        assert_eq!(kind_of(e, None, "Snickers Bar", Some(100.0)), e);
        assert_eq!(kind_of(e, None, "Wana Sour Gummies", None), e);
        assert_eq!(kind_of(Some(ProductType::Flower), None, "Doritos OG", None), Some(ProductType::Flower));
    }

    #[test]
    fn badges() {
        let p = |at: i64, price: f64, sale: Option<bool>| model::PricePoint { observed_at: Time(at * DAY_MS), price, original_price: None, on_sale: sale, weight_g: None };
        let (tracked, min30, max30, since) = history_badges(&[p(1, 30.0, None), p(40, 25.0, Some(false)), p(45, 20.0, Some(true)), p(50, 20.0, Some(true))], Time(60 * DAY_MS));
        assert_eq!((tracked, min30, max30, since), (DAY_MS, 20.0, 25.0, 45 * DAY_MS));
    }
}
