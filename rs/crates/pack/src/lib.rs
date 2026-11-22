//! The state file (PLAN-REWRITE.md "State file format"): one state's stores, menus, prices and reference data as
//! column arrays, archived with rkyv so the phone reads a memory-mapped file in place with no parsing step. `packd`
//! builds it on minime from the LMDB store (`store::packing`); `search` reads it.
//!
//! Every column is its own array, indexed by row: store rows, item rows, price rows. Optional numbers are NaN (f64),
//! `NONE` (u32 ids and indexes) or `NO_TIME` (times); optional codes are 0, as in `model::codes`. Lists (a store's
//! flags, a price's flags, an item's terpenes) are a start and a length into one shared array. Text is a string id
//! into the file's own string table.
//!
//! Money and weights are whole numbers at a fixed scale (format 8): a price is kept in hundredths of a cent and a
//! weight in tenths of a milligram, which give back the store's f64 exactly (every price and weight in the 40 states'
//! files on 2026-11-21 had four decimals or fewer; `pothole-cli f8-check` shows it), in half the room. Price per gram
//! and per 100 mg are rounded to cents when they're worked out, so they're kept in cents. Times are whole seconds.
//! THC and CBD stay f64: some carry five decimals and more. Read them with the columns' methods (`price(row)`).

use rkyv::{Archive, Deserialize, Serialize};

/// Bumped whenever the layout changes; a phone with an older file downloads a new full one.
pub const FORMAT_VERSION: u32 = 8;
/// No string, no row.
pub const NONE: u32 = u32::MAX;
/// No time.
pub const NO_TIME: i64 = i64::MIN;
/// No number, in a whole-number column.
pub const NO_FIXED: i32 = i32::MIN;
/// No time, in a seconds column.
pub const NO_SECS: u32 = u32::MAX;
/// Money and weights: hundredths of a cent, tenths of a milligram.
pub const FINE: f64 = 10_000.0;
/// Price per gram and per 100 mg: cents.
pub const CENTS: f64 = 100.0;

/// `x` at `scale` as a whole number; NaN is `NO_FIXED`.
pub fn fixed(x: f64, scale: f64) -> i32 {
    if x.is_nan() { NO_FIXED } else { (x * scale).round().clamp(f64::from(i32::MIN + 1), f64::from(i32::MAX)) as i32 }
}

/// The number `fixed` kept; NaN for `NO_FIXED`. A whole number over the scale is the nearest f64 to the decimal,
/// which is what reading the decimal gave in the first place.
pub fn unfixed(k: i32, scale: f64) -> f64 {
    if k == NO_FIXED { f64::NAN } else { f64::from(k) / scale }
}

/// A time in milliseconds as whole seconds; `NO_TIME` is `NO_SECS`.
pub fn secs(ms: i64) -> u32 {
    if ms == NO_TIME { NO_SECS } else { ms.div_euclid(1000).clamp(0, i64::from(u32::MAX - 1)) as u32 }
}

/// The time `secs` kept, in milliseconds.
pub fn unsecs(s: u32) -> i64 {
    if s == NO_SECS { NO_TIME } else { i64::from(s) * 1000 }
}

/// A tri-state flag as one byte: 0 unknown, 1 false, 2 true.
pub fn tri(v: Option<bool>) -> u8 {
    match v {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

pub fn tri_of(b: u8) -> Option<bool> {
    match b {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Every text in the file once: string `i` is `blob[ends[i - 1]..ends[i]]` (from 0 for the first).
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct Strings {
    pub blob: Vec<u8>,
    pub ends: Vec<u32>,
}

/// A start and a length into a shared list.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[rkyv(derive(Debug))]
pub struct Run {
    pub start: u32,
    pub len: u32,
}

/// One opening window in minutes after local midnight (`model::Span`), with its day (0 = Sunday).
#[derive(Archive, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[rkyv(derive(Debug))]
pub struct Span {
    pub day: u8,
    pub open: u16,
    pub close: u16,
}

/// How one source lists a store, for the store page and the search's source list.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Listing {
    pub source: u8,
    pub name: u32,
    pub menu_url: u32,
    pub taxes_included_flag: u8,
    pub says_out_the_door: u8,
    pub menu_fetched_at: i64,
    pub menu_status: u32,
    pub menu_note: u32,
    pub paid_placement: u32,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Deal {
    pub store: u32,
    pub source: u8,
    pub title: u32,
    pub kind: u8,
    pub discount_label: u32,
    pub pct: f64,
    pub amount: f64,
    /// `Eligibility` codes as bits.
    pub eligibility: u32,
    /// Sunday = bit 0; 0 is any day.
    pub weekdays: u8,
    pub ends_at: i64,
    pub detail: u32,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Event {
    pub store: u32,
    pub at: i64,
    pub kind: u32,
    pub detail: u32,
}

/// The store columns, one row per store, sorted by store id.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct Stores {
    pub id: Vec<u32>,
    pub name: Vec<u32>,
    pub address: Vec<u32>,
    pub city: Vec<u32>,
    pub zip: Vec<u32>,
    pub phone: Vec<u32>,
    pub lat_e6: Vec<i32>,
    pub lon_e6: Vec<i32>,
    /// The store's place as Postgres keeps it, for distances.
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    /// Into `spans`; a day with no span and no `closed_days` bit wasn't said.
    pub hours: Vec<Run>,
    /// Days the store's hours say it's closed (bit 0 = Sunday); 0xFF when it has no hours at all.
    pub closed_days: Vec<u8>,
    pub timezone: Vec<u32>,
    pub license: Vec<u8>,
    pub license_number: Vec<u32>,
    /// `Service` codes as bits; 0xFF when no source said.
    pub services: Vec<u8>,
    pub website: Vec<u32>,
    /// Into `flags`.
    pub flags: Vec<Run>,
    /// Into `listings`.
    pub listings: Vec<Run>,
    /// Into `events`, newest first.
    pub events: Vec<Run>,
    /// Into `deals`.
    pub deals: Vec<Run>,
    /// Live menu items.
    pub menu_items: Vec<u32>,
    /// Into the item rows: a store's items are one run.
    pub items: Vec<Run>,
}

/// The item columns, one row per live menu item, grouped by store.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct Items {
    /// `menu_items.id`.
    pub id: Vec<u64>,
    /// The store row.
    pub store: Vec<u32>,
    pub source: Vec<u8>,
    pub source_item_id: Vec<u32>,
    pub name: Vec<u32>,
    pub brand: Vec<u32>,
    /// The brand in lower case, for the brand filters and facets.
    pub brand_lower: Vec<u32>,
    /// As Postgres holds it (`ProductType` code).
    pub product_type: Vec<u8>,
    /// What the search shows and filters by: Seeds and Clones out of Other and Cultivation (PLAN-REWRITE.md "Seeds and
    /// clones").
    pub kind: Vec<u8>,
    pub subtype: Vec<u32>,
    pub strain: Vec<u8>,
    pub strain_source: Vec<u8>,
    pub form: Vec<u8>,
    pub infused: Vec<u8>,
    pub license: Vec<u8>,
    pub thc: Vec<f64>,
    pub thc_unit: Vec<u8>,
    pub thca: Vec<f64>,
    pub thc_mg: Vec<f64>,
    pub cbd: Vec<f64>,
    pub cbd_unit: Vec<u8>,
    /// The item's page and photo, each cut in two ([`split_url`]): the start most items share (the store's menu
    /// address, the photo host) and the item's own end; [`ArchivedStateFile::item_url`] joins them. A third of
    /// Oklahoma's file was whole item addresses before (format 7).
    pub item_url_head: Vec<u32>,
    pub item_url: Vec<u32>,
    pub image_url_head: Vec<u32>,
    pub image_url: Vec<u32>,
    /// Seconds (`secs`).
    pub fetched_at: Vec<u32>,
    pub deal_title: Vec<u32>,
    /// `deal_kind_of(deal_title)` (`DealKind` code).
    pub deal_kind: Vec<u8>,
    pub product_key: Vec<u32>,
    /// `flower_kind_of` as a string id (NONE when it isn't flower).
    pub flower_kind: Vec<u32>,
    /// `tier_of(name)` as a string id.
    pub shelf: Vec<u32>,
    /// Into `terpenes`: each a name's string id.
    pub terpenes: Vec<Run>,
    /// Into the price rows: an item's prices are one run.
    pub prices: Vec<Run>,
}

/// The price columns, one row per size of an item, grouped by item.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct Prices {
    pub item: Vec<u32>,
    pub tier: Vec<u8>,
    /// `FINE`, as the money and weight columns below; read with `price(row)` and the like.
    pub price: Vec<i32>,
    pub original: Vec<i32>,
    pub on_sale: Vec<u8>,
    pub label: Vec<u32>,
    pub weight_g: Vec<i32>,
    pub weight_source: Vec<u32>,
    /// `CENTS`.
    pub price_per_g: Vec<i32>,
    pub price_per_100mg: Vec<i32>,
    /// Into `flags`: the source's flags.
    pub flags: Vec<Run>,
    /// Into `flags`: potHole's checks.
    pub auto_flags: Vec<Run>,
    pub stock: Vec<i32>,
    /// From the price history, as of the file's build time: the first observation, the 30-day low and high, and when
    /// the current sale started.
    pub tracked_since: Vec<u32>,
    pub min30: Vec<i32>,
    pub max30: Vec<i32>,
    pub sale_since: Vec<u32>,
    /// Into the history columns (`StateFile::history_at` and the rest): the price's whole history, oldest first, for
    /// the product page's chart.
    pub history: Vec<Run>,
    /// The same product at the same size (product key, or the item when it has none, and weight), numbered from 0:
    /// grouped results fold by it.
    pub group: Vec<u32>,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Tax {
    pub city: u32,
    pub layer: u32,
    /// "all", "medical" or "recreational".
    pub applies_to: u32,
    pub rate: f64,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Camera {
    pub lat: f64,
    pub lon: f64,
    pub alpr: bool,
    pub manufacturer: u32,
    pub operator: u32,
    pub directions: Vec<f64>,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct SuspectedCamera {
    pub id: u32,
    pub lat: f64,
    pub lon: f64,
    pub confidence: u32,
    pub ssid: u32,
    pub last_seen: i64,
}

/// A purchase limit (`trip::limits::Limit`): numbers NaN when the limit doesn't say.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Limit {
    /// `License` code: medical or recreational.
    pub license: u8,
    pub period: u32,
    pub flower_g: f64,
    pub concentrate_g: f64,
    pub edible_net_g: f64,
    pub edible_mg: f64,
    /// Grams of flower that 1 g of concentrate and 100 mg of THC in edibles count as; NaN when the limit has none.
    pub equiv_concentrate_g: f64,
    pub equiv_edible_100mg: f64,
    pub also: u32,
    pub carry: bool,
    pub text: u32,
    pub source: u32,
}

/// The state's rules, from `trip`: its purchase limits, why a recreational buyer can't buy there (if so) and its
/// program, so a change reaches the phone with the next file.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct Rules {
    pub limits: Vec<Limit>,
    pub medical_only: u32,
    pub program: u32,
    pub program_note: u32,
    pub programs_as_of: u32,
}

/// One day of the price trend (`model::TrendDay`), for the file's state or the whole US.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct TrendRow {
    /// Days since 1970 (Central time).
    pub day: i32,
    pub us: bool,
    /// `store::trend::CATEGORIES`.
    pub category: u8,
    pub items: u32,
    pub up: u32,
    pub down: u32,
    pub log_paid: f64,
    pub log_shelf: f64,
}

/// A median price per gram at one size (the Reports screen's medians): for the state, or one of its cities.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Median {
    /// NONE for the whole state.
    pub city: u32,
    pub product_type: u8,
    pub weight_g: f64,
    pub median_ppg: f64,
    pub prices: u32,
    pub stores: u32,
}

/// potHole's median eighth against another site's (WeedBuddy's) for the state or one of its cities.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Compare {
    /// NONE for the whole state.
    pub city: u32,
    pub theirs: f64,
    /// -1 when they don't say.
    pub sample: i64,
    pub as_of: i64,
    pub ours: f64,
    pub prices: u32,
    pub stores: u32,
}

/// Price changes on one local day of the week, across the US.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct Weekday {
    /// 0 is Sunday.
    pub dow: u8,
    pub drops: u32,
    pub rises: u32,
    pub sales_started: u32,
    /// NaN when no price changed.
    pub avg_change_pct: f64,
}

/// A store event anywhere in the US, for the Reports screen's newest list.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
pub struct UsEvent {
    pub kind: u32,
    pub detail: u32,
    pub at: i64,
    pub store_id: u32,
    pub store_name: u32,
    pub city: u32,
}

/// The Reports screen (`/api/stats`, `/api/price-index`): this state's numbers and the US-wide ones.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct Reports {
    pub trend: Vec<TrendRow>,
    pub medians: Vec<Median>,
    pub compare: Vec<Compare>,
    pub weekdays: Vec<Weekday>,
    /// The first price history row anywhere, and how many price changes it holds.
    pub tracked_since: i64,
    pub changes: u64,
    /// When the day-of-week numbers were worked out.
    pub weekdays_at: i64,
    /// Stores per state (state code, count).
    pub store_counts: Vec<(u8, u32)>,
    /// The newest 100 store events in the US, newest first.
    pub events: Vec<UsEvent>,
}

/// The words of item names, subtypes and brands, for typed text: each text in lower case split at JavaScript's spaces.
/// A search word (which has no spaces) is in a text exactly when it is inside one of the text's words, so this finds
/// what the SQL's `name ILIKE '%word%'` finds by looking through the words, not every item.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct TextIndex {
    /// Each word once, as its own string table.
    pub words: Strings,
    /// Which texts hold each word (format 8): word `w`'s texts (string ids, rising) are
    /// `texts[starts[w]..starts[w + 1]]`, so a typed word reads only its own words' texts, not every pair.
    pub starts: Vec<u32>,
    pub texts: Vec<u32>,
}

impl ArchivedTextIndex {
    /// The texts holding word `w`.
    pub fn texts_of(&self, w: usize) -> &[rkyv::rend::u32_le] {
        match (self.starts.get(w), self.starts.get(w + 1)) {
            (Some(a), Some(b)) => self.texts.get(a.to_native() as usize..b.to_native() as usize).unwrap_or(&[]),
            _ => &[],
        }
    }
}

/// One state, as the phone keeps it.
#[derive(Archive, Serialize, Deserialize, Debug, Default, Clone)]
pub struct StateFile {
    pub version: u32,
    pub state: u8,
    pub seq: u64,
    pub built_at: i64,
    pub strings: Strings,
    pub stores: Stores,
    pub items: Items,
    pub prices: Prices,
    pub spans: Vec<Span>,
    pub listings: Vec<Listing>,
    pub deals: Vec<Deal>,
    pub events: Vec<Event>,
    /// Flag texts' string ids, for `Stores::flags` and `Prices::flags`.
    pub flags: Vec<u32>,
    pub terpenes: Vec<u32>,
    /// Price rows cheapest first: by price per gram (none last), then price, item id and tier, as the search sorts
    /// with no discounts.
    pub order: Vec<u32>,
    /// How many groups `Prices::group` numbers.
    pub groups: u32,
    /// The store grid: (0.02° cell as lat << 16 | lon, sign bits flipped, store row), sorted.
    pub grid: Vec<(u32, u32)>,
    pub text: TextIndex,
    /// Every price's history (a row only when it changed): when, the price, and 0, 1 or 2 for on sale unknown, no, yes.
    pub history_at: Vec<u32>,
    pub history_price: Vec<i32>,
    pub history_sale: Vec<u8>,
    pub tax: Vec<Tax>,
    pub rules: Rules,
    pub reports: Reports,
    /// The state's outline: polygons, rings, (lon, lat) points.
    pub outline: Vec<Vec<Vec<[f64; 2]>>>,
    pub cameras: Vec<Camera>,
    pub suspected: Vec<SuspectedCamera>,
}

/// Cuts an address where the item's own part starts: after "/product/" (Dutchie), "/menu/" (Weedmaps) or "/p/"
/// (Leafly), else after the last "/" (photo hosts, store websites). The start is "" when there's nowhere to cut.
pub fn split_url(url: &str) -> (&str, &str) {
    let at = ["/product/", "/menu/", "/p/"].iter().find_map(|m| url.find(m).map(|i| i + m.len()))
        .or_else(|| url.rfind('/').map(|i| i + 1).filter(|&i| i > "https://".len()))
        .unwrap_or(0);
    url.split_at(at)
}

impl ArchivedPrices {
    pub fn price(&self, row: usize) -> f64 {
        unfixed(self.price[row].to_native(), FINE)
    }

    pub fn original(&self, row: usize) -> f64 {
        unfixed(self.original[row].to_native(), FINE)
    }

    pub fn weight_g(&self, row: usize) -> f64 {
        unfixed(self.weight_g[row].to_native(), FINE)
    }

    pub fn price_per_g(&self, row: usize) -> f64 {
        unfixed(self.price_per_g[row].to_native(), CENTS)
    }

    pub fn price_per_100mg(&self, row: usize) -> f64 {
        unfixed(self.price_per_100mg[row].to_native(), CENTS)
    }

    pub fn min30(&self, row: usize) -> f64 {
        unfixed(self.min30[row].to_native(), FINE)
    }

    pub fn max30(&self, row: usize) -> f64 {
        unfixed(self.max30[row].to_native(), FINE)
    }

    /// Milliseconds, or `NO_TIME`.
    pub fn tracked_since(&self, row: usize) -> i64 {
        unsecs(self.tracked_since[row].to_native())
    }

    /// Milliseconds, or `NO_TIME`.
    pub fn sale_since(&self, row: usize) -> i64 {
        unsecs(self.sale_since[row].to_native())
    }
}

impl ArchivedItems {
    /// Milliseconds.
    pub fn fetched_at(&self, row: usize) -> i64 {
        unsecs(self.fetched_at[row].to_native())
    }
}

impl ArchivedStateFile {
    /// History row `row`'s time, in milliseconds.
    pub fn history_at(&self, row: usize) -> i64 {
        unsecs(self.history_at[row].to_native())
    }

    pub fn history_price(&self, row: usize) -> f64 {
        unfixed(self.history_price[row].to_native(), FINE)
    }

    fn joined(&self, head: u32, tail: u32) -> Option<String> {
        (tail != NONE).then(|| format!("{}{}", self.strings.get(head), self.strings.get(tail)))
    }

    /// Item row `row`'s page address, whole.
    pub fn item_url(&self, row: usize) -> Option<String> {
        self.joined(self.items.item_url_head[row].to_native(), self.items.item_url[row].to_native())
    }

    /// Item row `row`'s photo address, whole.
    pub fn image_url(&self, row: usize) -> Option<String> {
        self.joined(self.items.image_url_head[row].to_native(), self.items.image_url[row].to_native())
    }
}

impl ArchivedStrings {
    /// String `id`'s text; "" for `NONE`.
    pub fn get(&self, id: u32) -> &str {
        if id == NONE {
            return "";
        }
        let i = id as usize;
        let end = self.ends[i].to_native() as usize;
        let start = if i == 0 { 0 } else { self.ends[i - 1].to_native() as usize };
        std::str::from_utf8(&self.blob[start..end]).unwrap_or("")
    }

    pub fn opt(&self, id: u32) -> Option<&str> {
        (id != NONE).then(|| self.get(id))
    }
}

/// Builds the string table, each text once.
#[derive(Default)]
pub struct StringTable {
    ids: std::collections::HashMap<String, u32>,
    strings: Strings,
    /// Which strings this build used; the rest are carried over from the previous file.
    used: Vec<bool>,
}

impl StringTable {
    /// Starts from the previous file's table, so every text keeps its id and new texts go on the end: a delta between
    /// the two files then carries only what changed, not every id shifted by one new string.
    pub fn from_previous(s: &ArchivedStrings) -> Self {
        let mut t = StringTable::default();
        t.strings.blob = s.blob.to_vec();
        t.strings.ends = s.ends.iter().map(|e| e.to_native()).collect();
        t.used = vec![false; t.strings.ends.len()];
        for i in 0..t.strings.ends.len() as u32 {
            t.ids.entry(s.get(i).to_owned()).or_insert(i);
        }
        t
    }

    pub fn id(&mut self, text: &str) -> u32 {
        if let Some(&id) = self.ids.get(text) {
            self.used[id as usize] = true;
            return id;
        }
        let id = self.strings.ends.len() as u32;
        self.strings.blob.extend_from_slice(text.as_bytes());
        self.strings.ends.push(self.strings.blob.len() as u32);
        self.used.push(true);
        self.ids.insert(text.to_owned(), id);
        id
    }

    /// The share of the table's bytes no row uses any more, carried over from earlier files.
    pub fn unused_share(&self) -> f64 {
        let mut unused = 0usize;
        let mut start = 0usize;
        for (i, &end) in self.strings.ends.iter().enumerate() {
            if !self.used[i] {
                unused += end as usize - start + 4;
            }
            start = end as usize;
        }
        unused as f64 / (self.strings.blob.len() + 4 * self.strings.ends.len()).max(1) as f64
    }

    /// How many texts the table holds.
    pub fn len(&self) -> usize {
        self.strings.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strings.ends.is_empty()
    }

    pub fn opt(&mut self, text: Option<&str>) -> u32 {
        text.map_or(NONE, |t| self.id(t))
    }

    pub fn finish(self) -> Strings {
        self.strings
    }
}

/// The 0.02° grid cell of a point, as the grid keys it.
pub fn grid_cell(lat_e6: i32, lon_e6: i32) -> u32 {
    let lat = (lat_e6.div_euclid(20_000) as i16 as u16) ^ 0x8000;
    let lon = (lon_e6.div_euclid(20_000) as i16 as u16) ^ 0x8000;
    (u32::from(lat) << 16) | u32::from(lon)
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The file's bytes.
pub fn write(file: &StateFile) -> Result<Vec<u8>, Error> {
    rkyv::to_bytes::<rkyv::rancor::Error>(file).map(|b| b.into_vec()).map_err(|e| Error(e.to_string()))
}

/// Reads a file in place, checking it first (once, after a download, is enough; `open_unchecked` after that).
pub fn open(bytes: &[u8]) -> Result<&ArchivedStateFile, Error> {
    let file = rkyv::access::<ArchivedStateFile, rkyv::rancor::Error>(bytes).map_err(|e| Error(e.to_string()))?;
    if file.version.to_native() != FORMAT_VERSION {
        return Err(Error(format!("state file format {}, this build reads {FORMAT_VERSION}", file.version)));
    }
    Ok(file)
}

/// Reads a file already checked with `open`.
///
/// # Safety
/// The bytes must be a whole file `open` accepted, unchanged since.
pub unsafe fn open_unchecked(bytes: &[u8]) -> &ArchivedStateFile {
    // Safety: the caller checked these bytes with `open`.
    unsafe { rkyv::access_unchecked::<ArchivedStateFile>(bytes) }
}

/// Bytes aligned for reading a file in place (a memory map is already page-aligned).
pub fn aligned(bytes: &[u8]) -> rkyv::util::AlignedVec<16> {
    let mut v = rkyv::util::AlignedVec::<16>::with_capacity(bytes.len());
    v.extend_from_slice(bytes);
    v
}

/// The window a delta needs: back across the whole older file and the new one (`zstd --patch-from`).
fn delta_window_log(reference: usize, data: usize) -> u32 {
    (usize::BITS - (reference + data).max(1024).leading_zeros()).clamp(10, 31)
}

/// A delta from the `reference` file to `data`: zstd with the older file as its reference prefix, so the phone
/// rebuilds the new file byte for byte from the one it has (`apply_delta`). `workers` compress in parallel (0: none).
pub fn delta(reference: &[u8], data: &[u8], level: i32, workers: u32) -> Result<Vec<u8>, Error> {
    let e = |e: std::io::Error| Error(e.to_string());
    let mut enc = zstd::stream::Encoder::with_ref_prefix(Vec::new(), level, reference).map_err(e)?;
    enc.long_distance_matching(true).map_err(e)?;
    enc.window_log(delta_window_log(reference.len(), data.len())).map_err(e)?;
    enc.include_contentsize(true).map_err(e)?;
    enc.set_pledged_src_size(Some(data.len() as u64)).map_err(e)?;
    if workers > 0 {
        enc.multithread(workers).map_err(e)?;
    }
    std::io::Write::write_all(&mut enc, data).map_err(e)?;
    enc.finish().map_err(e)
}

/// The new file from the one the phone has and a delta `delta` made from it.
pub fn apply_delta(reference: &[u8], delta: &[u8]) -> Result<Vec<u8>, Error> {
    let e = |e: std::io::Error| Error(e.to_string());
    let mut dec = zstd::stream::Decoder::with_ref_prefix(delta, reference).map_err(e)?;
    dec.window_log_max(31).map_err(e)?;
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut dec, &mut out).map_err(e)?;
    Ok(out)
}

/// How many bytes a full download or a delta unpacks to, as its zstd frame says (packd writes the size into both).
pub fn unpacked_size(zst: &[u8]) -> Option<u64> {
    zstd::zstd_safe::get_frame_content_size(zst).ok().flatten()
}

/// Unpacks a full download (`reference` empty) or a delta made from `reference` straight into `out`, which is
/// `unpacked_size` long. The phone gives a memory-mapped new file as `out`, so a state's update takes no memory of
/// its own: `apply_delta` builds the whole file in a `Vec` first (387 MB for Michigan).
pub fn unpack_into(reference: &[u8], zst: &[u8], out: &mut [u8]) -> Result<(), Error> {
    use zstd::zstd_safe::{DCtx, DParameter, get_error_name};
    let e = |code: usize| Error(get_error_name(code).to_owned());
    let mut d = DCtx::create();
    d.set_parameter(DParameter::WindowLogMax(31)).map_err(e)?;
    if !reference.is_empty() {
        d.ref_prefix(reference).map_err(e)?;
    }
    let n = d.decompress(out, zst).map_err(e)?;
    if n != out.len() {
        return Err(Error(format!("{n} bytes came out, not the {} the file says", out.len())));
    }
    Ok(())
}

/// Whether two state files differ only in their sequence number and build time: a refresh that changed nothing.
/// Both are whole files as `write` gives them (the root, with those two fields, is at the end).
pub fn same_but_header(a: &[u8], b: &[u8]) -> bool {
    let root = std::mem::size_of::<ArchivedStateFile>();
    if a.len() != b.len() || a.len() < root {
        return false;
    }
    let at = a.len() - root;
    let seq = at + std::mem::offset_of!(ArchivedStateFile, seq);
    let built = at + std::mem::offset_of!(ArchivedStateFile, built_at);
    let (first, second) = (seq.min(built), seq.max(built));
    a[..first] == b[..first] && a[first + 8..second] == b[first + 8..second] && a[second + 8..] == b[second + 8..]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file built again with only a new number and time is the same but for its header; any other change isn't.
    #[test]
    fn same_but_for_the_header() {
        let mut s = StringTable::default();
        let mut f = StateFile { version: FORMAT_VERSION, state: 37, seq: 4, built_at: 1_000, ..Default::default() };
        f.stores.id.push(7);
        f.stores.name.push(s.id("Green Door"));
        f.items.thc.push(23.5);
        f.strings = s.finish();
        let a = write(&f).unwrap();
        let mut again = f.clone();
        again.seq = 5;
        again.built_at = 9_999_999_999;
        let b = write(&again).unwrap();
        assert_ne!(a, b);
        assert!(same_but_header(&a, &b));
        let mut changed = again.clone();
        changed.items.thc[0] = 24.0;
        assert!(!same_but_header(&a, &write(&changed).unwrap()));
        let mut longer = again.clone();
        longer.stores.id.push(8);
        assert!(!same_but_header(&a, &write(&longer).unwrap()));
        assert!(!same_but_header(&a, &[]));
    }

    #[test]
    fn round_trip() {
        let mut s = StringTable::default();
        let mut f = StateFile { version: FORMAT_VERSION, state: 37, ..Default::default() };
        f.stores.id.push(7);
        f.stores.name.push(s.id("Green Door"));
        f.stores.city.push(s.id("Miami"));
        f.items.thc.push(23.5);
        f.items.thca.push(f64::NAN);
        f.order = vec![0];
        assert_eq!(s.id("Miami"), 1);
        f.strings = s.finish();
        let bytes = aligned(&write(&f).unwrap());
        let a = open(&bytes).unwrap();
        assert_eq!(a.stores.id[0].to_native(), 7);
        assert_eq!(a.strings.get(a.stores.name[0].to_native()), "Green Door");
        assert_eq!(a.strings.get(a.stores.city[0].to_native()), "Miami");
        assert_eq!(a.strings.opt(NONE), None);
        assert_eq!(a.items.thc[0].to_native(), 23.5);
        assert!(a.items.thca[0].to_native().is_nan());
        assert_eq!(grid_cell(36_874_300, -94_877_500) >> 16, u32::from(1843u16 ^ 0x8000));
    }

    #[test]
    fn deltas() {
        // A new file is the old one with a row changed in the middle and one added: the delta is a sliver of it.
        let old: Vec<u8> = (0..400_000u32).flat_map(|i| (i.wrapping_mul(2_654_435_761)).to_le_bytes()).collect();
        let mut new = old.clone();
        new[800_000..800_004].copy_from_slice(&7u32.to_le_bytes());
        new.extend_from_slice(&9u32.to_le_bytes());
        let d = delta(&old, &new, 19, 0).unwrap();
        assert!(d.len() < 200, "{} bytes", d.len());
        assert_eq!(apply_delta(&old, &d).unwrap(), new);
        // Straight into a buffer of the size the delta says, as the phone does; a lighter level gives the same file.
        assert_eq!(unpacked_size(&d), Some(new.len() as u64));
        let mut out = vec![0u8; new.len()];
        unpack_into(&old, &d, &mut out).unwrap();
        assert_eq!(out, new);
        let light = delta(&old, &new, 9, 2).unwrap();
        out.fill(0);
        unpack_into(&old, &light, &mut out).unwrap();
        assert_eq!(out, new);
        // A full file (no reference) the same way, and the wrong size is an error, not a short file.
        let full = zstd::encode_all(&new[..], 3).unwrap();
        out.fill(0);
        unpack_into(&[], &full, &mut out).unwrap();
        assert_eq!(out, new);
        assert!(unpack_into(&old, &d, &mut vec![0u8; new.len() - 1]).is_err());
    }

    /// Each source's item page cut after its marker, photos after the host's last "/", and the two parts whole again.
    #[test]
    fn urls_split_where_the_item_starts() {
        for (url, head) in [
            ("https://dutchie.com/dispensary/medusa/product/drip-tool-25", "https://dutchie.com/dispensary/medusa/product/"),
            ("https://weedmaps.com/dispensaries/okie-og-cannabis-1/menu/3-5g-blue", "https://weedmaps.com/dispensaries/okie-og-cannabis-1/menu/"),
            ("https://www.leafly.com/dispensary-info/cannatopia/p/654133110/16-beaker", "https://www.leafly.com/dispensary-info/cannatopia/p/"),
            ("https://images.dutchie.com/abc.jpg?w=1200", "https://images.dutchie.com/"),
            ("https://example.com", ""),
            ("", ""),
        ] {
            let (h, t) = split_url(url);
            assert_eq!(h, head, "{url}");
            assert_eq!(format!("{h}{t}"), url);
        }
    }
}
