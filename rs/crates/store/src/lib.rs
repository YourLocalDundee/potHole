//! The LMDB master store on minime (PLAN-REWRITE.md "Master store on minime"): one named database per table, keys laid
//! out so the reads `packd` needs are range scans, values as rkyv bytes of the `model` types.
//!
//! Keys (numbers big-endian, so they sort):
//! - `stores`: store id (u32). Indexes, empty values: `stores_by_state` state code (u8) + store id; `stores_by_cell` the
//!   0.02° grid cell (lat and lon cell, i16 each, sign bit flipped) + store id; `stores_by_city` state code + the city
//!   in lower case + 0 + store id; `stores_by_phone` the phone's last ten digits + 0 + store id. Those three find the
//!   stores a new listing might be (`save::find_match`, as today's PostGIS query does).
//! - `store_sources`: source (u8) + the source's store id. `store_sources_by_store`: store id + source + that id.
//! - `items`: the item key, store id (u32) + source (u8) + the source's item id (u16 length, then the bytes).
//!   `items_by_source`: source (u8) + the source's item id, giving the item key.
//! - `prices`: item key + tier (u8). `price_history`: item key + tier + observed time (i64, sign bit flipped).
//! - `deals`: store id + source + the source's deal id.
//! - `flags`: store id + the flag's text, empty value. `events`: store id + time + a counter.
//! - `snapshots`: store id + source + day (days since 1970, i32 sign-flipped): the day's whole menu, as JSON.
//! - `outlines`: state code to the state's outline (`model::Outline`), from Postgres's `states` table.
//! - `websites`: store id to the last look at the store's website (`model::Website`).
//! - `areas`: refresh area id (u32) to `model::RefreshArea`. `runs`: run id (u32) to `model::Run`. `pauses`: source
//!   code to `model::Pause`. `state_use`: state code to when someone last searched it (i64 ms).
//! - `menu_hashes`: source code + the listing's source store id to its last menu's hash (`MenuHash`: XXH3 of the
//!   normalized items, when it last changed, how many refreshes since found it the same, and the menu's item count and
//!   when it was counted), so an unchanged menu isn't written again (HANDOFF.md, stage 4, C1), stable stores are asked
//!   less often (C2) and each store's sources are ranked by what they carry ("One source per store").
//! - `demand`: refresh by demand (HANDOFF.md, stage 4): a 0.07° cell (`demand_cell`, as `cell_key`) + kind (0 home
//!   area, 1 a searched pin) + the phone's profile id to when that phone last checked in for the cell (i64 ms).
//! - `accuracy`: check time (i64, sign flipped) + a counter to `model::AccuracyCheck`.
//! - `camera_cells`: the 0.25° square (lat and lon square, i16 each, sign bit flipped) to its OpenStreetMap cameras
//!   (`model::CameraCell`). `suspected_cameras`: the square + the network id to `model::SuspectedCamera`.
//! - `tax_rates`: state code + city + 0 + layer + 0 + applies to, to `model::TaxRate`.
//! - `trend`: day (days since 1970, i32 sign-flipped) + state code (0 for the whole US) + category (`trend::CATEGORIES`)
//!   to `model::TrendDay`. `outside_medians`: source + 0 + state code + city + 0 + size to `model::OutsideMedian`.
//! - `strings`: string id (u32) to the text; `string_ids`: the text's xxh3-128 hash to its id.
//! - `meta`: the format version and the id counters.
//! - `items_off`, `prices_off`, `price_history_off`: items off their menus for `OFF_AFTER_DAYS`, with their prices and
//!   history, keyed as the tables they came from. The tables every refresh and state file reads keep the items on
//!   menus (2026-11-20 on minime: 5.4 million of 11.1 million items were off, in the same pages as the rest, and read
//!   with them). An item that comes back moves back with its history (`Writer::put_item`); `View::item`, the daily
//!   scans (`each_history`, `each_item_with_prices`) and the counts take in both. `items_removed`: when an item went
//!   off (i64 sign flipped) + its key, empty values, for `Writer::move_off`. `strings_off`: texts only items off
//!   their menus used when the store was last rebuilt (`rebuild`); `View::text` looks there for any it doesn't find.
//!
//! One writer owns all writes (`Writer`); readers open their own read transactions. Both read through `View`.

pub mod accuracy;
pub mod cameras;
pub mod trend;
pub mod copy;
pub mod flags;
pub mod migrate;
pub mod packing;
pub mod rebuild;
pub mod run;
pub mod save;
pub mod schedule;
pub mod unpack;

use heed::types::Bytes;
use heed::{Database, Env, EnvOpenOptions, RoTxn, RwTxn, WithTls};
use model::{Deal, Event, Item, Price, PricePoint, Source, State, Store as StoreRow, StoreSource, StrId, Time};
use rkyv::rancor::Error as RkyvError;
use std::path::Path;

pub const FORMAT_VERSION: u32 = 2;

/// A step that takes a store written at the version before it to its own version, in the open's write transaction.
type Upgrade = fn(&mut RwTxn<'_>, &Dbs) -> Result<()>;

/// Each layout change since format 2, oldest first (PLAN-REWRITE.md: `fetcherd` "upgrades it on start"). A new table
/// needs none, since opening creates it; a step is for values or keys that change their layout. A store older than the
/// first step needs re-importing.
const UPGRADES: &[(u32, Upgrade)] = &[];

#[derive(Debug)]
pub enum Error {
    Lmdb(heed::Error),
    Value(String),
    /// A key part too long for LMDB's 511-byte keys.
    KeyTooLong(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Lmdb(e) => write!(f, "lmdb: {e}"),
            Error::Value(e) => write!(f, "stored value: {e}"),
            Error::KeyTooLong(k) => write!(f, "key part too long: {k:.80}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<heed::Error> for Error {
    fn from(e: heed::Error) -> Error {
        Error::Lmdb(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

type Db = Database<Bytes, Bytes>;

#[derive(Clone, Copy)]
pub struct Dbs {
    stores: Db,
    stores_by_state: Db,
    stores_by_cell: Db,
    stores_by_city: Db,
    stores_by_phone: Db,
    store_sources: Db,
    store_sources_by_store: Db,
    items: Db,
    items_by_source: Db,
    prices: Db,
    price_history: Db,
    deals: Db,
    flags: Db,
    events: Db,
    snapshots: Db,
    outlines: Db,
    websites: Db,
    areas: Db,
    runs: Db,
    pauses: Db,
    state_use: Db,
    accuracy: Db,
    camera_cells: Db,
    suspected_cameras: Db,
    tax_rates: Db,
    merges: Db,
    trend: Db,
    outside_medians: Db,
    strings: Db,
    string_ids: Db,
    meta: Db,
    menu_hashes: Db,
    /// Old per-cell rows (cell, kind, profile -> time); converted to the three below on open, then left empty.
    demand: Db,
    /// Refresh by demand: how many phone areas (homes and pins) touch each cell: cell key -> u32.
    demand_counts: Db,
    /// One record per phone: profile -> `DemandProfile`.
    demand_profiles: Db,
    /// The phones by when they last checked in: (time, profile) -> (), so expiry reads only the expired.
    demand_time: Db,
    /// Searches, for the sponsored-spot numbers: day (u32 days since 1970) + cell key + profile -> u32 count. A phone
    /// sends a searched spot at most hourly per cell, so a count is "searches", roughly.
    searches: Db,
    /** Sponsored spots: day (u32) + store id (u32) -> shown (u32) + tapped (u32), from phones' check-ins. */
    sponsor_stats: Db,
    items_off: Db,
    prices_off: Db,
    price_history_off: Db,
    strings_off: Db,
    items_removed: Db,
}

/// `meta`'s name for when every state's file was last asked to be built again (`pothole-cli repack-all`; packd).
pub const REPACK_ALL_AT: &str = "repack_all_at";

/// `meta`'s name for the earliest price history time (`View::history_since`).
pub const HISTORY_SINCE: &str = "history_since";

/// Room for a few more tables; LMDB only reserves slots for them.
const DB_COUNT: u32 = 64;

/// Items off their menus this long move out of the tables refreshes read (`Writer::move_off`): an item out of stock
/// for a day or two comes back where it was, and the day's price trend still finds yesterday's.
pub const OFF_AFTER_DAYS: i64 = 3;

/// A listing's last menu as `save::save_menu` saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuHash {
    pub hash: u64,
    /// When the menu last came back different.
    pub changed_at: Time,
    /// Refreshes since then that found it the same.
    pub unchanged: u32,
    /// How many items the source's menu had when last fetched, and when (0 and `Time(0)` before stage 4's one source
    /// per store): the store's sources are ranked by it (`save::menu_order`).
    pub items: u32,
    pub counted_at: Time,
}

fn menu_hash_key(source: Source, sid: &str) -> Vec<u8> {
    let mut k = vec![source.code()];
    k.extend_from_slice(sid.as_bytes());
    k
}

pub struct Store {
    env: Env,
    dbs: Dbs,
    /// The brands other menus list, kept between refresh runs (`run::known_brands`).
    pub(crate) brands: std::sync::Mutex<Option<(std::time::Instant, std::sync::Arc<normalize::products::BrandFinder>)>>,
}

/// Takes a store at `version` to `FORMAT_VERSION` with `steps`, or says why it can't.
fn upgrade(txn: &mut RwTxn<'_>, dbs: &Dbs, version: u32, steps: &[(u32, Upgrade)]) -> Result<()> {
    if version > FORMAT_VERSION {
        return Err(Error::Value(format!("store format {version} is newer than this build's {FORMAT_VERSION}")));
    }
    for v in version + 1..=FORMAT_VERSION {
        let Some((_, step)) = steps.iter().find(|(to, _)| *to == v) else {
            return Err(Error::Value(format!("store format {version}, this build reads {FORMAT_VERSION}; re-import it")));
        };
        step(txn, dbs)?;
    }
    dbs.meta.put(txn, b"format_version", &FORMAT_VERSION.to_be_bytes())?;
    Ok(())
}

// ---- keys ----

/// The longest source id a key takes: an item key holds a store id, a source and this, and prices add 9 bytes.
const MAX_ID: usize = 400;

fn too_long(id: &str) -> Result<()> {
    if id.len() > MAX_ID { Err(Error::KeyTooLong(id.to_owned())) } else { Ok(()) }
}

/// store id + source + the source's item id.
pub fn item_key(store_id: u32, source: Source, source_item_id: &str) -> Result<Vec<u8>> {
    too_long(source_item_id)?;
    let mut k = store_id.to_be_bytes().to_vec();
    k.push(source.code());
    k.extend_from_slice(&(source_item_id.len() as u16).to_be_bytes());
    k.extend_from_slice(source_item_id.as_bytes());
    Ok(k)
}

/// The store id and source an item key starts with, and the source's item id.
pub fn item_key_parts(k: &[u8]) -> Option<(u32, Source, String)> {
    let store = u32::from_be_bytes(k.get(0..4)?.try_into().ok()?);
    let source = Source::from_code(*k.get(4)?)?;
    let len = u16::from_be_bytes(k.get(5..7)?.try_into().ok()?) as usize;
    Some((store, source, String::from_utf8_lossy(k.get(7..7 + len)?).into_owned()))
}

fn source_key(source: Source, id: &str) -> Result<Vec<u8>> {
    too_long(id)?;
    let mut k = vec![source.code()];
    k.extend_from_slice(id.as_bytes());
    Ok(k)
}

fn time_bytes(t: Time) -> [u8; 8] {
    ((t.0 as u64) ^ (1 << 63)).to_be_bytes()
}

fn trend_key(day: i32, st: Option<State>, category: u8) -> [u8; 6] {
    let d = ((day as u32) ^ (1 << 31)).to_be_bytes();
    [d[0], d[1], d[2], d[3], st.map_or(0, State::code), category]
}

fn price_key(item: &[u8], tier: u8) -> Vec<u8> {
    let mut k = item.to_vec();
    k.push(tier);
    k
}

/// `items_removed`'s key: when the item went off its menu, then its key.
fn removed_key(at: Time, item: &[u8]) -> Vec<u8> {
    [&time_bytes(at)[..], item].concat()
}

fn history_key(item: &[u8], tier: u8, at: Time) -> Vec<u8> {
    let mut k = price_key(item, tier);
    k.extend_from_slice(&time_bytes(at));
    k
}

/// The grid is 0.02° a cell: about 1.4 miles north to south.
const CELL_E6: i32 = 20_000;

fn cell_of(lat_e6: i32, lon_e6: i32) -> (i16, i16) {
    (lat_e6.div_euclid(CELL_E6) as i16, lon_e6.div_euclid(CELL_E6) as i16)
}

fn cell_key(cell: (i16, i16)) -> [u8; 4] {
    let a = ((cell.0 as u16) ^ 0x8000).to_be_bytes();
    let b = ((cell.1 as u16) ^ 0x8000).to_be_bytes();
    [a[0], a[1], b[0], b[1]]
}

/// Refresh by demand's cells: 0.07° a side (about 5 miles north to south).
pub const DEMAND_CELL: f64 = 0.07;

/// The demand cell a point is in.
pub fn demand_cell(lat: f64, lon: f64) -> (i16, i16) {
    ((lat / DEMAND_CELL).floor() as i16, (lon / DEMAND_CELL).floor() as i16)
}

/// The demand cells a circle of `miles` around a point touches (its bounding box, which is close enough for a refresh).
pub fn demand_cells_around(lat: f64, lon: f64, miles: f64) -> Vec<(i16, i16)> {
    let dlat = miles / 69.0;
    let dlon = miles / (69.0 * lat.to_radians().cos().max(0.2));
    let (s, w) = demand_cell(lat - dlat, lon - dlon);
    let (n, e) = demand_cell(lat + dlat, lon + dlon);
    let mut out = Vec::new();
    for a in s..=n {
        for b in w..=e {
            out.push((a, b));
        }
    }
    out
}

/// A home area (0) or a searched pin (1) in the demand table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemandKind {
    Home = 0,
    Pin = 1,
}

/// The miles around a searched pin kept in demand.
pub const PIN_MILES: f64 = 25.0;

/// A phone's demand: its home area and up to a few searched pins, with when each was last checked in for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DemandProfile {
    /// (lat, lon, miles).
    pub home: Option<(f64, f64, f64)>,
    /// (lat, lon, last checked in for, ms).
    pub pins: Vec<(f64, f64, i64)>,
    /// The phone's last check-in, ms.
    pub last: i64,
}

impl DemandProfile {
    /// The cells its areas cover, each once (counts go up and down by this same list).
    pub fn cells(&self) -> Vec<(i16, i16)> {
        let mut out = Vec::new();
        if let Some((lat, lon, miles)) = self.home {
            out.extend(demand_cells_around(lat, lon, miles));
        }
        for &(lat, lon, _) in &self.pins {
            out.extend(demand_cells_around(lat, lon, PIN_MILES));
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn encode(&self) -> Vec<u8> {
        let mut v = self.last.to_be_bytes().to_vec();
        match self.home {
            Some((a, b, m)) => {
                v.push(1);
                for x in [a, b, m] {
                    v.extend_from_slice(&x.to_be_bytes());
                }
            }
            None => v.push(0),
        }
        let pins = &self.pins[..self.pins.len().min(255)];
        v.push(pins.len() as u8);
        for &(a, b, t) in pins {
            v.extend_from_slice(&a.to_be_bytes());
            v.extend_from_slice(&b.to_be_bytes());
            v.extend_from_slice(&t.to_be_bytes());
        }
        v
    }

    fn decode(v: &[u8]) -> Option<DemandProfile> {
        let f = |i: usize| -> Option<[u8; 8]> { v.get(i..i + 8)?.try_into().ok() };
        let last = i64::from_be_bytes(f(0)?);
        let mut i = 9;
        let home = match *v.get(8)? {
            1 => {
                i = 33;
                Some((f64::from_be_bytes(f(9)?), f64::from_be_bytes(f(17)?), f64::from_be_bytes(f(25)?)))
            }
            _ => None,
        };
        let n = *v.get(i)? as usize;
        i += 1;
        let mut pins = Vec::with_capacity(n);
        for _ in 0..n {
            pins.push((f64::from_be_bytes(f(i)?), f64::from_be_bytes(f(i + 8)?), i64::from_be_bytes(f(i + 16)?)));
            i += 24;
        }
        Some(DemandProfile { home, pins, last })
    }
}

fn cell_of_key(k: &[u8]) -> (i16, i16) {
    ((u16::from_be_bytes([k[0], k[1]]) ^ 0x8000) as i16, (u16::from_be_bytes([k[2], k[3]]) ^ 0x8000) as i16)
}

fn demand_time_key(at: i64, profile: &str) -> Vec<u8> {
    let mut k = at.to_be_bytes().to_vec();
    k.extend_from_slice(profile.as_bytes());
    k
}

fn add_demand_count(txn: &mut RwTxn<'_>, dbs: &Dbs, cell: (i16, i16), by: i64) -> Result<()> {
    let k = cell_key(cell);
    let n = dbs.demand_counts.get(txn, &k)?.and_then(|v| v.try_into().ok()).map_or(0, u32::from_be_bytes) as i64;
    let n = (n + by).max(0);
    if n == 0 {
        dbs.demand_counts.delete(txn, &k)?;
    } else {
        dbs.demand_counts.put(txn, &k, &(n as u32).to_be_bytes())?;
    }
    Ok(())
}

fn set_demand_profile(txn: &mut RwTxn<'_>, dbs: &Dbs, profile: &str, new: Option<&DemandProfile>) -> Result<()> {
    let old = dbs.demand_profiles.get(txn, profile.as_bytes())?.and_then(DemandProfile::decode);
    if let Some(old) = old {
        for cell in old.cells() {
            add_demand_count(txn, dbs, cell, -1)?;
        }
        dbs.demand_time.delete(txn, &demand_time_key(old.last, profile))?;
    }
    match new {
        Some(p) => {
            for cell in p.cells() {
                add_demand_count(txn, dbs, cell, 1)?;
            }
            dbs.demand_profiles.put(txn, profile.as_bytes(), &p.encode())?;
            dbs.demand_time.put(txn, &demand_time_key(p.last, profile), &[])?;
        }
        None => {
            dbs.demand_profiles.delete(txn, profile.as_bytes())?;
        }
    }
    Ok(())
}

/// The old demand table kept a row per (cell, kind, phone). Each phone becomes one record: its home is the middle of
/// its home cells with the miles they spanned, each pin its cell's middle. Runs on every open; once converted the old
/// table is empty and this reads nothing.
fn convert_old_demand(txn: &mut RwTxn<'_>, dbs: &Dbs) -> Result<()> {
    use std::collections::BTreeMap;
    let mut homes: BTreeMap<String, (Vec<(i16, i16)>, i64)> = BTreeMap::new();
    let mut pins: BTreeMap<String, Vec<((i16, i16), i64)>> = BTreeMap::new();
    for kv in dbs.demand.iter(txn)? {
        let (k, v) = kv?;
        if k.len() <= 5 {
            continue;
        }
        let cell = cell_of_key(k);
        let at = v.try_into().map(i64::from_be_bytes).unwrap_or(0);
        let profile = String::from_utf8_lossy(&k[5..]).into_owned();
        if k[4] == DemandKind::Home as u8 {
            let e = homes.entry(profile).or_default();
            e.0.push(cell);
            e.1 = e.1.max(at);
        } else {
            pins.entry(profile).or_default().push((cell, at));
        }
    }
    if homes.is_empty() && pins.is_empty() {
        return Ok(());
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let since = now - DEMAND_DAYS * 86_400_000;
    let profiles: std::collections::BTreeSet<String> = homes.keys().chain(pins.keys()).cloned().collect();
    for profile in profiles {
        let mut p = DemandProfile::default();
        if let Some((cells, at)) = homes.get(&profile).filter(|(_, at)| *at >= since) {
            let (s, n) = (cells.iter().map(|c| c.0).min().unwrap(), cells.iter().map(|c| c.0).max().unwrap());
            let (w, e) = (cells.iter().map(|c| c.1).min().unwrap(), cells.iter().map(|c| c.1).max().unwrap());
            let lat = ((s + n) as f64 / 2.0 + 0.5) * DEMAND_CELL;
            let lon = ((w + e) as f64 / 2.0 + 0.5) * DEMAND_CELL;
            let miles = ((n - s) as f64 * DEMAND_CELL * 69.0 / 2.0).max(1.0);
            p.home = Some((lat, lon, miles));
            p.last = p.last.max(*at);
        }
        for &(cell, at) in pins.get(&profile).into_iter().flatten().filter(|(_, at)| *at >= since) {
            p.pins.push(((cell.0 as f64 + 0.5) * DEMAND_CELL, (cell.1 as f64 + 0.5) * DEMAND_CELL, at));
            p.last = p.last.max(at);
        }
        if p.home.is_some() || !p.pins.is_empty() {
            set_demand_profile(txn, dbs, &profile, Some(&p))?;
        }
    }
    dbs.demand.clear(txn)?;
    Ok(())
}

/// Refresh by demand is on (fetcherd's POTHOLE_DEMAND=on). Off until phones check in, or every store outside the first
/// few home areas would go two weeks between menus.
pub fn demand_on() -> bool {
    std::env::var("POTHOLE_DEMAND").is_ok_and(|v| v == "on")
}

/// How often, in demand mode, a source reads the menus outside every home area and searched pin (hours). Two weeks
/// to begin with (the plan), when a pass of the country took a source a day or more. Dutchie since 2026-11-20: two
/// days, its pass now being about two hours (Colorado whole, 194 stores and 70,900 items, in 5 min 50 s at a third
/// of one core), so someone new, or away from home, finds prices a day old on average instead of a week. Weedmaps
/// and Leafly stay at two weeks: Weedmaps refuses minime at today's volume (406 on every menu, 2026-11-15 and
/// 11-20), and Leafly's town pages are slow by design.
/// `POTHOLE_OUTSIDE_HOURS` changes it without a build: `dutchie=24,weedmaps=168`.
pub fn outside_hours(source: model::Source) -> f64 {
    outside_hours_from(std::env::var("POTHOLE_OUTSIDE_HOURS").ok().as_deref(), source)
}

fn outside_hours_from(setting: Option<&str>, source: model::Source) -> f64 {
    let set = setting.into_iter().flat_map(|v| v.split(',')).find_map(|part| {
        let (name, hours) = part.split_once('=')?;
        (name.trim() == source.text()).then(|| hours.trim().parse::<f64>().ok()).flatten().filter(|h| *h >= 1.0)
    });
    set.unwrap_or(if source == model::Source::Dutchie { 48.0 } else { 14.0 * 24.0 })
}

/// How long a cell stays in demand after its phone last checked in (the plan's 14 days).
pub const DEMAND_DAYS: i64 = 14;

/// Camera squares are 0.25° a side (`CELL` in `src/server/cameras.ts`).
pub const CAMERA_CELL: f64 = 0.25;

/// The camera square a point is in: its south-west corner in quarter degrees.
pub fn camera_cell(lat: f64, lon: f64) -> (i16, i16) {
    ((lat / CAMERA_CELL).floor() as i16, (lon / CAMERA_CELL).floor() as i16)
}

/// The camera squares a box [west, south, east, north] touches, a row of squares at a time.
fn camera_rows(w: f64, s: f64, e: f64, n: f64) -> impl Iterator<Item = (i16, i16, i16)> {
    let (s0, w0) = camera_cell(s, w);
    let (n0, e0) = camera_cell(n, e);
    (s0..=n0).map(move |lat| (lat, w0, e0))
}

fn city_key(state: Option<State>, city: &str) -> Vec<u8> {
    let mut k = vec![state.map_or(0, State::code)];
    k.extend_from_slice(city.to_lowercase().as_bytes());
    k.push(0);
    k
}

/// `right(regexp_replace(phone, '\D', '', 'g'), 10)`: the last ten digits, or all of them when there are fewer.
pub fn phone_tail(phone: &str) -> String {
    let digits: Vec<char> = phone.chars().filter(char::is_ascii_digit).collect();
    digits[digits.len().saturating_sub(10)..].iter().collect()
}

fn phone_key(digits: &str) -> Vec<u8> {
    let mut k = digits.as_bytes().to_vec();
    k.push(0);
    k
}

/// A history table's series, one tier at a time (item key, tier, points oldest first).
fn each_series(txn: &RoTxn<'_>, db: Db, f: &mut dyn FnMut(&[u8], u8, &[PricePoint]) -> Result<()>) -> Result<()> {
    let mut key: Vec<u8> = Vec::new();
    let mut points: Vec<PricePoint> = Vec::new();
    for kv in db.iter(txn)? {
        let (k, v) = kv?;
        let series = &k[..k.len() - 8];
        if series != key.as_slice() {
            if let Some((&tier, item)) = key.split_last() {
                f(item, tier, &points)?;
            }
            key = series.to_vec();
            points.clear();
        }
        points.push(decode(v)?);
    }
    if let Some((&tier, item)) = key.split_last() {
        f(item, tier, &points)?;
    }
    Ok(())
}

/// An item table's items with their prices from the matching price table, read side by side.
fn items_with_prices(txn: &RoTxn<'_>, items: Db, prices: Db, f: &mut dyn FnMut(&[u8], Item, &[Price]) -> Result<()>) -> Result<()> {
    let mut prices = prices.iter(txn)?.peekable();
    let mut list: Vec<Price> = Vec::new();
    for kv in items.iter(txn)? {
        let (k, v) = kv?;
        list.clear();
        while let Some(Ok((pk, _))) = prices.peek() {
            if pk.len() == k.len() + 1 && pk.starts_with(k) {
                let (_, pv) = prices.next().unwrap()?;
                list.push(decode(pv)?);
            } else if *pk < k {
                prices.next();
            } else {
                break;
            }
        }
        f(k, decode(v)?, &list)?;
    }
    Ok(())
}

fn id_at_end(k: &[u8]) -> u32 {
    u32::from_be_bytes(k[k.len() - 4..].try_into().unwrap())
}

/// Miles between two points on the WGS 84 ellipsoid, as PostGIS measures geography.
pub fn miles_between(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    use geographiclib_rs::{Geodesic, InverseGeodesic};
    let m: f64 = Geodesic::wgs84().inverse(lat1, lon1, lat2, lon2);
    m / 1609.344
}

// ---- values ----

type Serializer<'a> = rkyv::api::high::HighSerializer<rkyv::util::AlignedVec, rkyv::ser::allocator::ArenaHandle<'a>, RkyvError>;

fn encode<T: for<'a> rkyv::Serialize<Serializer<'a>>>(v: &T) -> Result<rkyv::util::AlignedVec> {
    rkyv::to_bytes::<RkyvError>(v).map_err(|e| Error::Value(e.to_string()))
}

/// LMDB values aren't aligned, so they're copied into an aligned buffer before rkyv checks and reads them.
fn decode<T>(bytes: &[u8]) -> Result<T>
where
    T: rkyv::Archive,
    T::Archived: for<'a> rkyv::bytecheck::CheckBytes<rkyv::api::high::HighValidator<'a, RkyvError>>
        + rkyv::Deserialize<T, rkyv::api::high::HighDeserializer<RkyvError>>,
{
    let mut aligned = rkyv::util::AlignedVec::<16>::with_capacity(bytes.len());
    aligned.extend_from_slice(bytes);
    rkyv::from_bytes::<T, RkyvError>(&aligned).map_err(|e| Error::Value(e.to_string()))
}

/// How many rows each table holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    pub outlines: u64,
    pub stores: u64,
    pub store_sources: u64,
    pub items: u64,
    pub prices: u64,
    pub price_history: u64,
    pub deals: u64,
    pub strings: u64,
}

impl Store {
    /// Opens (or creates) the store in `dir`. `map_bytes` is LMDB's reserved size: on Linux it costs no disk until used,
    /// but on Windows the file grows to it.
    pub fn open(dir: &Path, map_bytes: usize) -> Result<Store> {
        std::fs::create_dir_all(dir).map_err(|e| Error::Value(e.to_string()))?;
        // Safety: LMDB mustn't be opened twice in one process; potHole opens each store once.
        // No read-ahead: LMDB's advice once a store may outgrow RAM. Its reads are random pages, and the default
        // read-ahead pulls in neighbours that are mostly thrown away, pushing hot pages out of the page cache.
        let env = unsafe { EnvOpenOptions::new().map_size(map_bytes).max_dbs(DB_COUNT).flags(heed::EnvFlags::NO_READ_AHEAD).open(dir)? };
        let mut wtxn = env.write_txn()?;
        let mut db = |name: &str| env.create_database::<Bytes, Bytes>(&mut wtxn, Some(name));
        let dbs = Dbs {
            stores: db("stores")?,
            stores_by_state: db("stores_by_state")?,
            stores_by_cell: db("stores_by_cell")?,
            stores_by_city: db("stores_by_city")?,
            stores_by_phone: db("stores_by_phone")?,
            store_sources: db("store_sources")?,
            store_sources_by_store: db("store_sources_by_store")?,
            items: db("items")?,
            items_by_source: db("items_by_source")?,
            prices: db("prices")?,
            price_history: db("price_history")?,
            deals: db("deals")?,
            flags: db("flags")?,
            events: db("events")?,
            snapshots: db("snapshots")?,
            outlines: db("outlines")?,
            websites: db("websites")?,
            areas: db("areas")?,
            runs: db("runs")?,
            pauses: db("pauses")?,
            state_use: db("state_use")?,
            accuracy: db("accuracy")?,
            camera_cells: db("camera_cells")?,
            suspected_cameras: db("suspected_cameras")?,
            tax_rates: db("tax_rates")?,
            merges: db("merges")?,
            trend: db("trend")?,
            outside_medians: db("outside_medians")?,
            strings: db("strings")?,
            string_ids: db("string_ids")?,
            meta: db("meta")?,
            menu_hashes: db("menu_hashes")?,
            demand: db("demand")?,
            demand_counts: db("demand_counts")?,
            demand_profiles: db("demand_profiles")?,
            demand_time: db("demand_time")?,
            searches: db("searches")?,
            sponsor_stats: db("sponsor_stats")?,
            items_off: db("items_off")?,
            prices_off: db("prices_off")?,
            price_history_off: db("price_history_off")?,
            strings_off: db("strings_off")?,
            items_removed: db("items_removed")?,
        };
        let version = match dbs.meta.get(&wtxn, b"format_version")? {
            None => FORMAT_VERSION,
            Some(v) => u32::from_be_bytes(v.try_into().map_err(|_| Error::Value("a bad store format".into()))?),
        };
        upgrade(&mut wtxn, &dbs, version, UPGRADES)?;
        convert_old_demand(&mut wtxn, &dbs)?;
        wtxn.commit()?;
        Ok(Store { env, dbs, brands: Default::default() })
    }

    /// How much of the reserved map the store's file takes, and the map's size, in bytes.
    pub fn space(&self) -> Result<(u64, u64)> {
        Ok((self.env.real_disk_size()?, self.env.info().map_size as u64))
    }

    pub fn read(&self) -> Result<Reader<'_>> {
        Ok(Reader { txn: self.env.read_txn()?, dbs: self.dbs })
    }

    /// A write transaction. Commit it to keep what was written; dropping it throws it away.
    pub fn write(&self) -> Result<Writer<'_>> {
        let txn = self.env.write_txn()?;
        let counter = |name: &[u8], first: u64| -> Result<u64> {
            Ok(match self.dbs.meta.get(&txn, name)? {
                Some(b) => u64::from_be_bytes(b.try_into().map_err(|_| Error::Value(String::from_utf8_lossy(name).into_owned()))?),
                None => first,
            })
        };
        let next = [counter(b"next_string", 1)?, counter(b"next_store", 1)?, counter(b"next_item", 1)?, counter(b"next_event", 1)?];
        Ok(Writer { txn, dbs: self.dbs, next })
    }

    /// Each table's rows and pages (4 KB each: branch, leaf, overflow), from LMDB's own counts, plus the file's last
    /// page in use and the bytes in use (the rest of the file is free pages, kept for reuse), for working out what takes
    /// the room.
    pub fn table_sizes(&self) -> Result<(Vec<(String, heed::DatabaseStat)>, usize, u64)> {
        let txn = self.env.read_txn()?;
        let main: Database<Bytes, heed::types::DecodeIgnore> = self.env.open_database(&txn, None)?.ok_or_else(|| Error::Value("no main table".into()))?;
        let mut names = Vec::new();
        for row in main.iter(&txn)? {
            let (name, ()) = row?;
            names.push(String::from_utf8_lossy(name).into_owned());
        }
        let mut out = Vec::new();
        for name in names {
            if let Some(db) = self.env.open_database::<Bytes, Bytes>(&txn, Some(&name))? {
                out.push((name, db.stat(&txn)?));
            }
        }
        drop(txn);
        let info = self.env.info();
        // Its own read transaction, so after this one's done (a thread holds one at a time).
        let in_use = self.env.non_free_pages_size()?;
        Ok((out, info.last_page_number, in_use))
    }

    /// How much of the item tables is items still on a menu and how much is items taken off (and how long ago), with
    /// their prices, history and the texts only they use; read only, for working out what the store could leave out
    /// of the tables every refresh reads.
    pub fn census(&self, now: Time) -> Result<String> {
        use std::fmt::Write as _;
        let txn = self.env.read_txn()?;
        let d = &self.dbs;
        const DAY: i64 = 86_400_000;
        // Removed: under 7 days, 7-30, 30-90, over 90.
        let bucket = |t: Time| -> usize {
            let days = (now.0 - t.0) / DAY;
            if days < 7 { 1 } else if days < 30 { 2 } else if days < 90 { 3 } else { 4 }
        };
        let names = ["live", "off <7 d", "off 7-30 d", "off 30-90 d", "off >90 d"];
        let mut items = [(0u64, 0u64); 5];
        let mut prices = [(0u64, 0u64); 5];
        let mut history = [(0u64, 0u64); 5];
        // Live items' history points by age: under 30 days, 30-90, 90-180, over 180.
        let mut live_hist_age = [0u64; 4];
        let max_str = d.meta.get(&txn, b"next_string")?.map_or(1 << 26, |b| u64::from_be_bytes(b.try_into().unwrap_or([0; 8])) as usize + 1);
        let mut used_live = vec![0u64; max_str / 64 + 1];
        let mut used_off = vec![0u64; max_str / 64 + 1];
        let mark = |set: &mut Vec<u64>, s: Option<StrId>| {
            if let Some(StrId(i)) = s {
                let i = i as usize;
                if i / 64 < set.len() {
                    set[i / 64] |= 1 << (i % 64);
                }
            }
        };
        // The item tables share their key order: an item's prices and history come right after the items before it.
        // One byte per item, in key order (its bucket); the prices and history walk the item keys again beside it.
        let mut kind: Vec<u8> = Vec::new();
        for kv in d.items.iter(&txn)? {
            let (k, v) = kv?;
            let it: Item = decode(v)?;
            let b = it.removed_at.map_or(0, bucket);
            items[b].0 += 1;
            items[b].1 += (k.len() + v.len()) as u64;
            let set = if b == 0 { &mut used_live } else { &mut used_off };
            for s in [Some(it.name), it.brand, it.subtype, it.product_key, it.catalog_id, it.item_url, it.image_url, it.deal_title] {
                mark(set, s);
            }
            if let Some(np) = &it.name_parts {
                for s in [np.brand, Some(np.product), np.category] {
                    mark(set, s);
                }
            }
            for t in it.terpenes.iter().flatten() {
                mark(set, Some(t.name));
            }
            kind.push(b as u8);
        }
        // The bucket of the item a price or history key starts with, walking the item keys forward as the keys rise.
        struct Walk<'t> {
            keys: heed::RoIter<'t, Bytes, heed::types::DecodeIgnore>,
            at: Option<&'t [u8]>,
            n: usize,
        }
        impl<'t> Walk<'t> {
            fn of(&mut self, item: &[u8], kind: &[u8]) -> Result<usize> {
                while self.at.is_some_and(|k| k < item) {
                    self.at = self.keys.next().transpose()?.map(|(k, ())| k);
                    self.n += 1;
                }
                Ok(if self.at == Some(item) { kind[self.n] as usize } else { 0 })
            }
        }
        fn walk<'t>(items: Db, txn: &'t heed::RoTxn<'_>) -> Result<Walk<'t>> {
            let mut keys = items.remap_data_type::<heed::types::DecodeIgnore>().iter(txn)?;
            let at = keys.next().transpose()?.map(|(k, ())| k);
            Ok(Walk { keys, at, n: 0 })
        }
        let mut w = walk(d.items, &txn)?;
        for kv in d.prices.iter(&txn)? {
            let (k, v) = kv?;
            let b = w.of(&k[..k.len() - 1], &kind)?;
            prices[b].0 += 1;
            prices[b].1 += (k.len() + v.len()) as u64;
            let p: Price = decode(v)?;
            let set = if b == 0 { &mut used_live } else { &mut used_off };
            for s in [p.label, p.weight_source].into_iter().chain(p.flags.iter().chain(&p.auto_flags).map(|s| Some(*s))) {
                mark(set, s);
            }
        }
        let mut w = walk(d.items, &txn)?;
        for kv in d.price_history.iter(&txn)? {
            let (k, v) = kv?;
            let b = w.of(&k[..k.len() - 9], &kind)?;
            history[b].0 += 1;
            history[b].1 += (k.len() + v.len()) as u64;
            if b == 0 {
                let p: PricePoint = decode(v)?;
                let days = (now.0 - p.observed_at.0) / DAY;
                live_hist_age[if days < 30 { 0 } else if days < 90 { 1 } else if days < 180 { 2 } else { 3 }] += 1;
            }
        }
        let (mut only_off, mut neither) = ((0u64, 0u64), (0u64, 0u64));
        let mut key_bytes = 0u64;
        for kv in d.strings.iter(&txn)? {
            let (k, v) = kv?;
            let i = u32::from_be_bytes(k.try_into().unwrap_or([0; 4])) as usize;
            key_bytes += (k.len() + v.len()) as u64;
            let (live, off) = if i / 64 < used_live.len() { (used_live[i / 64] >> (i % 64) & 1 == 1, used_off[i / 64] >> (i % 64) & 1 == 1) } else { (false, false) };
            if !live && off {
                only_off.0 += 1;
                only_off.1 += v.len() as u64;
            } else if !live {
                neither.0 += 1;
                neither.1 += v.len() as u64;
            }
        }
        let mut out = String::new();
        let gb = |b: u64| b as f64 / 1e9;
        for (t, rows) in [("items", &items), ("prices", &prices), ("price_history", &history)] {
            for (n, (count, bytes)) in rows.iter().enumerate() {
                let _ = writeln!(out, "{t:14} {:12} {count:>10} rows {:>7.2} GB of keys and values", names[n], gb(*bytes));
            }
        }
        let _ = writeln!(out, "live items' history points: <30 d {}, 30-90 d {}, 90-180 d {}, >180 d {}", live_hist_age[0], live_hist_age[1], live_hist_age[2], live_hist_age[3]);
        let _ = writeln!(out, "strings: {:.2} GB in all; used only by items off menus {} ({:.2} GB of text); used by no item or price {} ({:.2} GB)", gb(key_bytes), only_off.0, gb(only_off.1), neither.0, gb(neither.1));
        Ok(out)
    }

    /// Writes a compacted copy of the store (`mdb_copy -c`) into `out` as LMDB makes it, for backups: through a pipe,
    /// so the copy (17 GB on minime, 2026-11-20) isn't written to disk and read back to be compressed. Returns how many
    /// bytes it was.
    pub fn copy_compacted_to(&self, out: &mut (impl std::io::Write + ?Sized)) -> Result<u64> {
        let io = |e: std::io::Error| Error::Value(format!("copying the store: {e}"));
        let (mut reader, writer) = std::io::pipe().map_err(io)?;
        #[cfg(unix)]
        let mut file = std::fs::File::from(std::os::fd::OwnedFd::from(writer));
        #[cfg(windows)]
        let mut file = std::fs::File::from(std::os::windows::io::OwnedHandle::from(writer));
        std::thread::scope(|scope| {
            let copy = scope.spawn(move || {
                let done = self.env.copy_to_file(&mut file, heed::CompactionOption::Enabled);
                drop(file);
                done
            });
            let copied = std::io::copy(&mut reader, out);
            // A failed write leaves LMDB's side of the pipe with no reader, so its copy stops too.
            drop(reader);
            let made = copy.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            made?;
            copied.map_err(io)
        })
    }
}

/// The reads, for a read transaction or inside a write.
pub trait View {
    fn txn(&self) -> &RoTxn<'_>;
    fn dbs(&self) -> &Dbs;

    fn counts(&self) -> Result<Counts> {
        let (t, d) = (self.txn(), self.dbs());
        Ok(Counts {
            outlines: d.outlines.len(t)?,
            stores: d.stores.len(t)?,
            store_sources: d.store_sources.len(t)?,
            items: d.items.len(t)? + d.items_off.len(t)?,
            prices: d.prices.len(t)? + d.prices_off.len(t)?,
            price_history: d.price_history.len(t)? + d.price_history_off.len(t)?,
            deals: d.deals.len(t)?,
            strings: d.strings.len(t)? + d.strings_off.len(t)?,
        })
    }

    fn text(&self, id: StrId) -> Result<Option<String>> {
        let (t, d) = (self.txn(), self.dbs());
        let key = id.0.to_be_bytes();
        let bytes = match d.strings.get(t, &key)? {
            Some(b) => Some(b),
            None => d.strings_off.get(t, &key)?,
        };
        Ok(bytes.map(|b| String::from_utf8_lossy(b).into_owned()))
    }

    fn opt_text(&self, id: Option<StrId>) -> Result<Option<String>> {
        id.map(|i| self.text(i)).transpose().map(Option::flatten)
    }

    fn store(&self, id: u32) -> Result<Option<StoreRow>> {
        self.dbs().stores.get(self.txn(), &id.to_be_bytes())?.map(decode).transpose()
    }

    /// The store ids in a state, in order.
    fn stores_in(&self, state: State) -> Result<Vec<u32>> {
        let mut out = Vec::new();
        for kv in self.dbs().stores_by_state.prefix_iter(self.txn(), &[state.code()])? {
            out.push(id_at_end(kv?.0));
        }
        Ok(out)
    }

    /// Stores that might be the same storefront as a listing: within a mile, in the same city of the same state, or
    /// with the same phone (the TypeScript's `findMatch` query). Each with its distance in miles.
    fn candidates(&self, lat: f64, lon: f64, city: &str, state: Option<State>, phone: Option<&str>) -> Result<Vec<(u32, f64)>> {
        let (t, d) = (self.txn(), self.dbs());
        let mut ids = std::collections::BTreeSet::new();
        let (clat, clon) = cell_of(model::e6(lat), model::e6(lon));
        // A mile is under one cell north to south, and under three east to west below 64° N.
        for dlat in -1..=1i16 {
            for dlon in -3..=3i16 {
                for kv in d.stores_by_cell.prefix_iter(t, &cell_key((clat + dlat, clon + dlon)))? {
                    ids.insert(id_at_end(kv?.0));
                }
            }
        }
        if state.is_some() {
            for kv in d.stores_by_city.prefix_iter(t, &city_key(state, city))? {
                ids.insert(id_at_end(kv?.0));
            }
        }
        if let Some(p) = phone {
            for kv in d.stores_by_phone.prefix_iter(t, &phone_key(p))? {
                ids.insert(id_at_end(kv?.0));
            }
        }
        let mut out = Vec::new();
        for id in ids {
            let Some(s) = self.store(id)? else { continue };
            let miles = miles_between(lat, lon, f64::from(s.lat_e6) / 1e6, f64::from(s.lon_e6) / 1e6);
            let same_city = state.is_some() && s.state == state
                && self.opt_text(s.city)?.is_some_and(|c| c.to_lowercase() == city.to_lowercase());
            let same_phone = phone.is_some_and(|p| self.opt_text(s.phone).ok().flatten().is_some_and(|q| phone_tail(&q) == p));
            if miles <= 1.0 || same_city || same_phone {
                out.push((id, miles));
            }
        }
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        Ok(out)
    }

    fn store_source(&self, source: Source, source_store_id: &str) -> Result<Option<StoreSource>> {
        self.dbs().store_sources.get(self.txn(), &source_key(source, source_store_id)?)?.map(decode).transpose()
    }

    /// A store's listings from every source, in source code order, with each one's id at its source.
    fn sources_of(&self, store_id: u32) -> Result<Vec<(String, StoreSource)>> {
        let mut out = Vec::new();
        for kv in self.dbs().store_sources_by_store.prefix_iter(self.txn(), &store_id.to_be_bytes())? {
            let k = kv?.0;
            let Some(source) = Source::from_code(k[4]) else { continue };
            let sid = String::from_utf8_lossy(&k[5..]).into_owned();
            if let Some(s) = self.store_source(source, &sid)? {
                out.push((sid, s));
            }
        }
        Ok(out)
    }

    /// Every listing one source has, with its id there.
    fn listings_of(&self, source: Source) -> Result<Vec<(String, StoreSource)>> {
        let mut out = Vec::new();
        for kv in self.dbs().store_sources.prefix_iter(self.txn(), &[source.code()])? {
            let (k, v) = kv?;
            out.push((String::from_utf8_lossy(&k[1..]).into_owned(), decode(v)?));
        }
        Ok(out)
    }

    /// A store's items from every source, with their keys.
    fn items_of(&self, store_id: u32) -> Result<Vec<(Vec<u8>, Item)>> {
        self.items_with_prefix(&store_id.to_be_bytes())
    }

    /// A store's items from one source, with their keys.
    fn items_of_source(&self, store_id: u32, source: Source) -> Result<Vec<(Vec<u8>, Item)>> {
        let mut prefix = store_id.to_be_bytes().to_vec();
        prefix.push(source.code());
        self.items_with_prefix(&prefix)
    }

    fn items_with_prefix(&self, prefix: &[u8]) -> Result<Vec<(Vec<u8>, Item)>> {
        let mut out = Vec::new();
        for kv in self.dbs().items.prefix_iter(self.txn(), prefix)? {
            let (k, v) = kv?;
            out.push((k.to_vec(), decode(v)?));
        }
        Ok(out)
    }

    /// Every item, in key order (grouped by store), one at a time.
    fn each_item(&self, f: &mut dyn FnMut(&[u8], Item) -> Result<()>) -> Result<()> {
        for kv in self.dbs().items.iter(self.txn())? {
            let (k, v) = kv?;
            f(k, decode(v)?)?;
        }
        Ok(())
    }

    /// An item by its key, on a menu or off (`items_off`).
    fn item(&self, key: &[u8]) -> Result<Option<Item>> {
        let (t, d) = (self.txn(), self.dbs());
        match d.items.get(t, key)? {
            Some(v) => Ok(Some(decode(v)?)),
            None => d.items_off.get(t, key)?.map(decode).transpose(),
        }
    }

    /// The key of the item a source lists under this id.
    fn item_key_of(&self, source: Source, source_item_id: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.dbs().items_by_source.get(self.txn(), &source_key(source, source_item_id)?)?.map(<[u8]>::to_vec))
    }

    /// An item's prices, by tier.
    fn prices_of(&self, item: &[u8]) -> Result<Vec<Price>> {
        let mut out = Vec::new();
        for kv in self.dbs().prices.prefix_iter(self.txn(), item)? {
            let (k, v) = kv?;
            // The prefix would also match another item's longer key; a price key is exactly one byte longer.
            if k.len() == item.len() + 1 {
                out.push(decode(v)?);
            }
        }
        Ok(out)
    }

    /// One tier's price history, oldest first.
    fn history_of(&self, item: &[u8], tier: u8) -> Result<Vec<PricePoint>> {
        let prefix = price_key(item, tier);
        let mut out = Vec::new();
        for kv in self.dbs().price_history.prefix_iter(self.txn(), &prefix)? {
            let (k, v) = kv?;
            if k.len() == prefix.len() + 8 {
                out.push(decode(v)?);
            }
        }
        Ok(out)
    }

    /// Every price's history, one tier at a time (item key, tier, points oldest first): the items on menus, then those
    /// off them (`price_history_off`).
    fn each_history(&self, f: &mut dyn FnMut(&[u8], u8, &[PricePoint]) -> Result<()>) -> Result<()> {
        for db in [self.dbs().price_history, self.dbs().price_history_off] {
            each_series(self.txn(), db, f)?;
        }
        Ok(())
    }

    /// The earliest price history time: kept in `meta` once known (`trend::run_due` puts it there and `put_history`
    /// keeps it), since finding it reads every history key (17 million on minime, 2026-11-20), hourly.
    fn history_since(&self) -> Result<Option<Time>> {
        if let Some(t) = self.meta_text(HISTORY_SINCE)?.and_then(|t| t.parse::<i64>().ok()) {
            return Ok(Some(Time(t)));
        }
        let mut first: Option<i64> = None;
        for db in [self.dbs().price_history, self.dbs().price_history_off] {
            for kv in db.remap_data_type::<heed::types::DecodeIgnore>().iter(self.txn())? {
                let (k, ()) = kv?;
                let t = (u64::from_be_bytes(k[k.len() - 8..].try_into().unwrap()) ^ (1 << 63)) as i64;
                first = Some(first.map_or(t, |x| x.min(t)));
            }
        }
        Ok(first.map(Time))
    }

    /// Every item with its prices (on menus, then off them), read side by side (an item's price keys sort right after
    /// its own key).
    fn each_item_with_prices(&self, f: &mut dyn FnMut(&[u8], Item, &[Price]) -> Result<()>) -> Result<()> {
        let d = self.dbs();
        for (items, prices) in [(d.items, d.prices), (d.items_off, d.prices_off)] {
            items_with_prices(self.txn(), items, prices, f)?;
        }
        Ok(())
    }

    /// The price trend's days, oldest first: (day, state or none for the US, category, the day's moves).
    fn trend(&self) -> Result<Vec<(i32, Option<State>, u8, model::TrendDay)>> {
        let mut out = Vec::new();
        for kv in self.dbs().trend.iter(self.txn())? {
            let (k, v) = kv?;
            let day = (u32::from_be_bytes(k[..4].try_into().unwrap()) ^ (1 << 31)) as i32;
            out.push((day, State::from_code(k[4]), k[5], decode(v)?));
        }
        Ok(out)
    }

    /// Whether the trend has a day's US row.
    fn trend_has(&self, day: i32) -> Result<bool> {
        Ok(self.dbs().trend.get(self.txn(), &trend_key(day, None, 0))?.is_some())
    }

    /// Other sites' medians: (source, state, city ("" for the whole state), size, the median).
    fn outside_medians(&self) -> Result<Vec<(String, State, String, String, model::OutsideMedian)>> {
        let mut out = Vec::new();
        for kv in self.dbs().outside_medians.iter(self.txn())? {
            let (k, v) = kv?;
            let mut parts = k.splitn(2, |b| *b == 0);
            let source = String::from_utf8_lossy(parts.next().unwrap_or_default()).into_owned();
            let rest = parts.next().unwrap_or_default();
            let Some((&code, rest)) = rest.split_first() else { continue };
            let Some(st) = State::from_code(code) else { continue };
            let mut parts = rest.splitn(2, |b| *b == 0);
            let city = String::from_utf8_lossy(parts.next().unwrap_or_default()).into_owned();
            let size = String::from_utf8_lossy(parts.next().unwrap_or_default()).into_owned();
            out.push((source, st, city, size, decode(v)?));
        }
        Ok(out)
    }

    /// One tier's newest price history row.
    fn last_history(&self, item: &[u8], tier: u8) -> Result<Option<PricePoint>> {
        let prefix = price_key(item, tier);
        for kv in self.dbs().price_history.rev_prefix_iter(self.txn(), &prefix)? {
            let (k, v) = kv?;
            if k.len() == prefix.len() + 8 {
                return Ok(Some(decode(v)?));
            }
        }
        Ok(None)
    }

    /// A store's deals from one source, with each one's id there.
    fn deals_of(&self, store_id: u32, source: Source) -> Result<Vec<(String, Deal)>> {
        let mut prefix = store_id.to_be_bytes().to_vec();
        prefix.push(source.code());
        let mut out = Vec::new();
        for kv in self.dbs().deals.prefix_iter(self.txn(), &prefix)? {
            let (k, v) = kv?;
            out.push((String::from_utf8_lossy(&k[5..]).into_owned(), decode(v)?));
        }
        Ok(out)
    }

    fn flags_of(&self, store_id: u32) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for kv in self.dbs().flags.prefix_iter(self.txn(), &store_id.to_be_bytes())? {
            out.push(String::from_utf8_lossy(&kv?.0[4..]).into_owned());
        }
        Ok(out)
    }

    /// Every store's flags, as (store id, flag).
    fn all_flags(&self) -> Result<Vec<(u32, String)>> {
        let mut out = Vec::new();
        for kv in self.dbs().flags.iter(self.txn())? {
            let k = kv?.0;
            out.push((u32::from_be_bytes(k[..4].try_into().unwrap()), String::from_utf8_lossy(&k[4..]).into_owned()));
        }
        Ok(out)
    }

    /// A store's events, oldest first, with their times.
    fn events_of(&self, store_id: u32) -> Result<Vec<(Time, Event)>> {
        let mut out = Vec::new();
        for kv in self.dbs().events.prefix_iter(self.txn(), &store_id.to_be_bytes())? {
            let (k, v) = kv?;
            let t = Time((u64::from_be_bytes(k[4..12].try_into().unwrap()) ^ (1 << 63)) as i64);
            out.push((t, decode(v)?));
        }
        Ok(out)
    }

    /// The newest `n` store events anywhere, newest first: (store id, time, event).
    fn newest_events(&self, n: usize) -> Result<Vec<(u32, Time, Event)>> {
        let mut all: Vec<(u32, Time, Vec<u8>)> = Vec::new();
        for kv in self.dbs().events.iter(self.txn())? {
            let (k, v) = kv?;
            let id = u32::from_be_bytes(k[..4].try_into().unwrap());
            let t = Time((u64::from_be_bytes(k[4..12].try_into().unwrap()) ^ (1 << 63)) as i64);
            all.push((id, t, v.to_vec()));
        }
        all.sort_by_key(|(_, t, _)| std::cmp::Reverse(t.0));
        all.into_iter().take(n).map(|(id, t, v)| Ok((id, t, decode(&v)?))).collect()
    }

    /// The last look at a store's website.
    fn website(&self, store_id: u32) -> Result<Option<model::Website>> {
        self.dbs().websites.get(self.txn(), &store_id.to_be_bytes())?.map(decode).transpose()
    }

    /// The ids of the stores inside a box (through the grid, then each store's own position).
    fn stores_in_box(&self, min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64) -> Result<Vec<u32>> {
        let (lo, hi) = (cell_of(model::e6(min_lat), model::e6(min_lon)), cell_of(model::e6(max_lat), model::e6(max_lon)));
        let mut out = Vec::new();
        for clat in lo.0..=hi.0 {
            for clon in lo.1..=hi.1 {
                for kv in self.dbs().stores_by_cell.prefix_iter(self.txn(), &cell_key((clat, clon)))? {
                    let id = id_at_end(kv?.0);
                    if let Some(s) = self.store(id)? {
                        let (lat, lon) = (f64::from(s.lat_e6) / 1e6, f64::from(s.lon_e6) / 1e6);
                        if lat >= min_lat && lat <= max_lat && lon >= min_lon && lon <= max_lon {
                            out.push(id);
                        }
                    }
                }
            }
        }
        out.sort_unstable();
        Ok(out)
    }

    fn areas(&self) -> Result<Vec<model::RefreshArea>> {
        let mut out = Vec::new();
        for kv in self.dbs().areas.iter(self.txn())? {
            out.push(decode(kv?.1)?);
        }
        Ok(out)
    }

    fn area(&self, id: u32) -> Result<Option<model::RefreshArea>> {
        self.dbs().areas.get(self.txn(), &id.to_be_bytes())?.map(decode).transpose()
    }

    fn run(&self, id: u32) -> Result<Option<model::Run>> {
        self.dbs().runs.get(self.txn(), &id.to_be_bytes())?.map(decode).transpose()
    }

    /// The newest runs first, up to `n`.
    fn recent_runs(&self, n: usize) -> Result<Vec<model::Run>> {
        let mut out = Vec::new();
        for kv in self.dbs().runs.rev_iter(self.txn())? {
            out.push(decode(kv?.1)?);
            if out.len() >= n {
                break;
            }
        }
        Ok(out)
    }

    /// The newest accuracy checks first, up to `n`.
    fn accuracy_checks(&self, n: usize) -> Result<Vec<model::AccuracyCheck>> {
        let mut out = Vec::new();
        for kv in self.dbs().accuracy.rev_iter(self.txn())? {
            out.push(decode(kv?.1)?);
            if out.len() >= n {
                break;
            }
        }
        Ok(out)
    }

    fn pause(&self, source: Source) -> Result<Option<model::Pause>> {
        self.dbs().pauses.get(self.txn(), &[source.code()])?.map(decode).transpose()
    }

    /// A listing's last menu hash (`MenuHash`).
    fn menu_hash(&self, source: Source, sid: &str) -> Result<Option<MenuHash>> {
        Ok(self.dbs().menu_hashes.get(self.txn(), &menu_hash_key(source, sid))?.and_then(|b| {
            if b.len() != 20 && b.len() != 32 {
                return None;
            }
            let (items, counted_at) = if b.len() == 32 {
                (u32::from_be_bytes(b[20..24].try_into().ok()?), Time(i64::from_be_bytes(b[24..32].try_into().ok()?)))
            } else {
                (0, Time(0))
            };
            Some(MenuHash {
                hash: u64::from_be_bytes(b[..8].try_into().ok()?),
                changed_at: Time(i64::from_be_bytes(b[8..16].try_into().ok()?)),
                unchanged: u32::from_be_bytes(b[16..20].try_into().ok()?),
                items,
                counted_at,
            })
        }))
    }

    /// A sponsored store's daily numbers since `day`: (day, shown, tapped).
    fn sponsor_stats(&self, store_id: u32, day: u32) -> Result<Vec<(u32, u32, u32)>> {
        let mut out = Vec::new();
        for kv in self.dbs().sponsor_stats.iter(self.txn())? {
            let (k, v) = kv?;
            if k.len() != 8 || v.len() != 8 {
                continue;
            }
            let d = u32::from_be_bytes(k[..4].try_into().unwrap());
            if d >= day && u32::from_be_bytes(k[4..].try_into().unwrap()) == store_id {
                out.push((d, u32::from_be_bytes(v[..4].try_into().unwrap()), u32::from_be_bytes(v[4..].try_into().unwrap())));
            }
        }
        Ok(out)
    }

    /// The searches since `day` (days since 1970): (day, cell, profile, count).
    fn searches_since(&self, day: u32) -> Result<Vec<(u32, (i16, i16), String, u32)>> {
        let mut out = Vec::new();
        let from = day.to_be_bytes();
        let from: &[u8] = &from;
        for kv in self.dbs().searches.range(self.txn(), &(std::ops::Bound::Included(from), std::ops::Bound::Unbounded))? {
            let (k, v) = kv?;
            if k.len() < 8 {
                continue;
            }
            let n = v.try_into().map_or(0, u32::from_be_bytes);
            out.push((u32::from_be_bytes(k[..4].try_into().unwrap()), cell_of_key(&k[4..8]), String::from_utf8_lossy(&k[8..]).into_owned(), n));
        }
        Ok(out)
    }

    /// Every cell some phone's home or searched pin covers. Expired phones are taken out at check-in
    /// (`Writer::expire_demand`), so this reads one row per wanted cell, however many phones there are.
    fn demand_cells(&self) -> Result<std::collections::HashSet<(i16, i16)>> {
        let mut out = std::collections::HashSet::new();
        for kv in self.dbs().demand_counts.iter(self.txn())? {
            let (k, _) = kv?;
            if k.len() == 4 {
                out.insert(cell_of_key(k));
            }
        }
        Ok(out)
    }

    /// Whether any phone has an area at all. With none, refresh by demand has nothing to go on and every area
    /// refreshes as if it were off (2026-11-15: with check-ins not yet arriving, it left every Oklahoma menu waiting
    /// two weeks).
    fn demand_any(&self) -> Result<bool> {
        Ok(self.dbs().demand_counts.first(self.txn())?.is_some())
    }

    /// Whether some phone's area covers `cell`.
    fn demand_wanted(&self, cell: (i16, i16)) -> Result<bool> {
        Ok(self.dbs().demand_counts.get(self.txn(), &cell_key(cell))?.is_some())
    }

    /// A phone's home and pins, as its last check-in left them.
    fn demand_profile(&self, profile: &str) -> Result<Option<DemandProfile>> {
        Ok(self.dbs().demand_profiles.get(self.txn(), profile.as_bytes())?.and_then(DemandProfile::decode))
    }

    /// When someone last searched in a state.
    fn state_used_at(&self, st: State) -> Result<Option<Time>> {
        Ok(self.dbs().state_use.get(self.txn(), &[st.code()])?.map(|b| Time(i64::from_be_bytes(b.try_into().unwrap_or([0; 8])))))
    }

    /// A camera square's mapped cameras, with when they were fetched.
    fn camera_cell(&self, cell: (i16, i16)) -> Result<Option<model::CameraCell>> {
        self.dbs().camera_cells.get(self.txn(), &cell_key(cell))?.map(decode).transpose()
    }

    /// Mapped cameras inside a box, from squares fetched since `since`; and how many of the box's squares weren't.
    fn cameras_in(&self, w: f64, s: f64, e: f64, n: f64, since: Time) -> Result<(Vec<model::Camera>, usize)> {
        let (mut out, mut missing) = (Vec::new(), 0);
        for (lat, w0, e0) in camera_rows(w, s, e, n) {
            for lon in w0..=e0 {
                match self.camera_cell((lat, lon))? {
                    Some(c) if c.fetched_at >= since => {
                        out.extend(c.cameras.into_iter().filter(|c| c.lat >= s && c.lat <= n && c.lon >= w && c.lon <= e));
                    }
                    _ => missing += 1,
                }
            }
        }
        Ok((out, missing))
    }

    /// Suspected cameras inside a box.
    fn suspected_in(&self, w: f64, s: f64, e: f64, n: f64) -> Result<Vec<model::SuspectedCamera>> {
        let mut out = Vec::new();
        for (lat, w0, e0) in camera_rows(w, s, e, n) {
            for lon in w0..=e0 {
                for kv in self.dbs().suspected_cameras.prefix_iter(self.txn(), &cell_key((lat, lon)))? {
                    let c: model::SuspectedCamera = decode(kv?.1)?;
                    if c.lat >= s && c.lat <= n && c.lon >= w && c.lon <= e {
                        out.push(c);
                    }
                }
            }
        }
        Ok(out)
    }

    fn suspected_count(&self) -> Result<u64> {
        Ok(self.dbs().suspected_cameras.len(self.txn())?)
    }

    /// A text setting kept in `meta`.
    fn meta_text(&self, name: &str) -> Result<Option<String>> {
        Ok(self.dbs().meta.get(self.txn(), name.as_bytes())?.map(|b| String::from_utf8_lossy(b).into_owned()))
    }

    /// A state's tax rates, every city's and layer's.
    fn tax_rates(&self, st: State) -> Result<Vec<model::TaxRate>> {
        let mut out = Vec::new();
        for kv in self.dbs().tax_rates.prefix_iter(self.txn(), &[st.code()])? {
            out.push(decode(kv?.1)?);
        }
        Ok(out)
    }

    /// A state's outline.
    fn outline(&self, state: State) -> Result<Option<model::Outline>> {
        self.dbs().outlines.get(self.txn(), &[state.code()])?.map(decode).transpose()
    }

    /// Every product merge (the Products screen's `product_merges`): the merged key, the key it joined, and when.
    fn merges(&self) -> Result<Vec<(String, String, Time)>> {
        let mut out = Vec::new();
        for kv in self.dbs().merges.iter(self.txn())? {
            let (k, v) = kv?;
            let (to, at) = merge_value(v)?;
            out.push((String::from_utf8_lossy(k).into_owned(), to, at));
        }
        Ok(out)
    }

    /// When a product merge was last made or undone (state files then need building again).
    fn merges_changed_at(&self) -> Result<Option<Time>> {
        Ok(self.dbs().meta.get(self.txn(), b"merges_at")?.and_then(|b| b.try_into().ok()).map(|b| Time(i64::from_be_bytes(b))))
    }

    /// The key a product key was merged into.
    fn merged_into(&self, from: &str) -> Result<Option<String>> {
        self.dbs().merges.get(self.txn(), from.as_bytes())?.map(|v| merge_value(v).map(|m| m.0)).transpose()
    }

    /// The day's menu snapshot, as JSON.
    fn snapshot(&self, store_id: u32, source: Source, day: i32) -> Result<Option<String>> {
        Ok(self.dbs().snapshots.get(self.txn(), &snapshot_key(store_id, source, day))?.map(|b| String::from_utf8_lossy(b).into_owned()))
    }
}

/// A merge's value: when (8 bytes) and the key it joined.
fn merge_value(v: &[u8]) -> Result<(String, Time)> {
    let at = v.get(..8).and_then(|b| b.try_into().ok()).ok_or_else(|| Error::Value("merge".into()))?;
    Ok((String::from_utf8_lossy(&v[8..]).into_owned(), Time(i64::from_be_bytes(at))))
}

fn snapshot_key(store_id: u32, source: Source, day: i32) -> Vec<u8> {
    let mut k = store_id.to_be_bytes().to_vec();
    k.push(source.code());
    k.extend_from_slice(&((day as u32) ^ (1 << 31)).to_be_bytes());
    k
}

pub struct Writer<'e> {
    txn: RwTxn<'e>,
    dbs: Dbs,
    /// The next string, store, item and event ids.
    next: [u64; 4],
}

impl View for Writer<'_> {
    fn txn(&self) -> &RoTxn<'_> {
        &self.txn
    }

    fn dbs(&self) -> &Dbs {
        &self.dbs
    }
}

impl Writer<'_> {
    pub fn commit(mut self) -> Result<()> {
        for (name, v) in [&b"next_string"[..], b"next_store", b"next_item", b"next_event"].into_iter().zip(self.next) {
            self.dbs.meta.put(&mut self.txn, name, &v.to_be_bytes())?;
        }
        self.txn.commit()?;
        Ok(())
    }

    /// A new store id, above any written so far.
    pub fn new_store_id(&mut self) -> u32 {
        let id = self.next[1];
        self.next[1] += 1;
        id as u32
    }

    /// New store and item ids start at least here (`unpack`: a phone's own finds stay clear of minime's ids).
    pub fn reserve_ids(&mut self, store: u32, item: u64) {
        self.next[1] = self.next[1].max(u64::from(store));
        self.next[2] = self.next[2].max(item);
    }

    /// Removes a listing (`unpack::drop_restored`).
    pub fn delete_store_source(&mut self, source: Source, source_store_id: &str) -> Result<()> {
        let key = source_key(source, source_store_id)?;
        if let Some(old) = self.store_source(source, source_store_id)? {
            self.dbs.store_sources_by_store.delete(&mut self.txn, &[&old.store_id.to_be_bytes()[..], &key].concat())?;
        }
        self.dbs.store_sources.delete(&mut self.txn, &key)?;
        Ok(())
    }

    /// A new item id (`menu_items.id`), above any written so far.
    pub fn new_item_id(&mut self) -> u64 {
        let id = self.next[2];
        self.next[2] += 1;
        id
    }

    /// The id of a piece of text, adding it the first time it's seen.
    pub fn string(&mut self, text: &str) -> Result<StrId> {
        let hash = xxhash_rust::xxh3::xxh3_128(text.as_bytes()).to_be_bytes();
        if let Some(id) = self.dbs.string_ids.get(&self.txn, &hash)? {
            return Ok(StrId(u32::from_be_bytes(id.try_into().map_err(|_| Error::Value("string id".into()))?)));
        }
        let id = self.next[0] as u32;
        self.next[0] += 1;
        self.dbs.string_ids.put(&mut self.txn, &hash, &id.to_be_bytes())?;
        self.dbs.strings.put(&mut self.txn, &id.to_be_bytes(), text.as_bytes())?;
        Ok(StrId(id))
    }

    pub fn opt_string(&mut self, text: Option<&str>) -> Result<Option<StrId>> {
        text.map(|t| self.string(t)).transpose()
    }

    /// Writes a store and keeps its indexes (state, grid cell, city, phone) in step.
    pub fn put_store(&mut self, s: &StoreRow) -> Result<()> {
        let id = s.id.to_be_bytes();
        if let Some(old) = self.store(s.id)? {
            for k in self.index_keys(&old)? {
                k.0.delete(&mut self.txn, &k.1)?;
            }
        }
        self.dbs.stores.put(&mut self.txn, &id, &encode(s)?)?;
        for k in self.index_keys(s)? {
            k.0.put(&mut self.txn, &k.1, &[])?;
        }
        // Store ids from the import come from Postgres; new ones continue above them.
        if u64::from(s.id) >= self.next[1] {
            self.next[1] = u64::from(s.id) + 1;
        }
        Ok(())
    }

    fn index_keys(&self, s: &StoreRow) -> Result<Vec<(Db, Vec<u8>)>> {
        let id = s.id.to_be_bytes();
        let mut keys = vec![(self.dbs.stores_by_cell, [&cell_key(cell_of(s.lat_e6, s.lon_e6))[..], &id].concat())];
        if let Some(st) = s.state {
            keys.push((self.dbs.stores_by_state, [&[st.code()][..], &id].concat()));
        }
        if let Some(city) = self.opt_text(s.city)? {
            keys.push((self.dbs.stores_by_city, [city_key(s.state, &city), id.to_vec()].concat()));
        }
        if let Some(phone) = self.opt_text(s.phone)? {
            keys.push((self.dbs.stores_by_phone, [phone_key(&phone_tail(&phone)), id.to_vec()].concat()));
        }
        Ok(keys)
    }

    /// Writes a listing and keeps the store's list of listings in step.
    pub fn put_store_source(&mut self, source_store_id: &str, s: &StoreSource) -> Result<()> {
        let key = source_key(s.source, source_store_id)?;
        if let Some(old) = self.store_source(s.source, source_store_id)?
            && old.store_id != s.store_id
        {
            self.dbs.store_sources_by_store.delete(&mut self.txn, &[&old.store_id.to_be_bytes()[..], &key].concat())?;
        }
        self.dbs.store_sources.put(&mut self.txn, &key, &encode(s)?)?;
        self.dbs.store_sources_by_store.put(&mut self.txn, &[&s.store_id.to_be_bytes()[..], &key].concat(), &[])?;
        Ok(())
    }

    /// Writes an item and returns its key, for its prices and history. An item that moved to another store (a source
    /// relisted it) leaves its old key, taking its prices and history along.
    pub fn put_item(&mut self, source_item_id: &str, it: &Item) -> Result<Vec<u8>> {
        let key = item_key(it.store_id, it.source, source_item_id)?;
        if let Some(old) = self.item_key_of(it.source, source_item_id)?
            && old != key
        {
            self.bring_back(&old)?;
            self.move_item(&old, &key)?;
        }
        // An item off its menu long enough to have moved out (`move_off`) comes back with its prices and history.
        self.bring_back(&key)?;
        if let Some(t) = it.removed_at {
            self.dbs.items_removed.put(&mut self.txn, &removed_key(t, &key), &[])?;
        }
        self.dbs.items.put(&mut self.txn, &key, &encode(it)?)?;
        self.dbs.items_by_source.put(&mut self.txn, &source_key(it.source, source_item_id)?, &key)?;
        if it.id >= self.next[2] {
            self.next[2] = it.id + 1;
        }
        Ok(key)
    }

    /// Moves an item, its prices and its history from one set of tables to the other: off its menu (`items_off`, ...)
    /// or back. Returns whether there was an item to move.
    fn shift_item(&mut self, key: &[u8], off: bool) -> Result<bool> {
        let d = self.dbs;
        let (from, to) = if off {
            ([d.items, d.prices, d.price_history], [d.items_off, d.prices_off, d.price_history_off])
        } else {
            ([d.items_off, d.prices_off, d.price_history_off], [d.items, d.prices, d.price_history])
        };
        let Some(item) = from[0].get(&self.txn, key)?.map(<[u8]>::to_vec) else { return Ok(false) };
        from[0].delete(&mut self.txn, key)?;
        to[0].put(&mut self.txn, key, &item)?;
        for (n, extra) in [(1, 1), (2, 9)] {
            let rows: Vec<(Vec<u8>, Vec<u8>)> = from[n]
                .prefix_iter(&self.txn, key)?
                .filter_map(|kv| kv.ok())
                .filter(|(k, _)| k.len() == key.len() + extra)
                .map(|(k, v)| (k.to_vec(), v.to_vec()))
                .collect();
            for (k, v) in rows {
                from[n].delete(&mut self.txn, &k)?;
                to[n].put(&mut self.txn, &k, &v)?;
            }
        }
        Ok(true)
    }

    /// An item that moved off (`move_off`) back into the tables refreshes read, if it's there.
    fn bring_back(&mut self, key: &[u8]) -> Result<()> {
        if self.dbs.items.get(&self.txn, key)?.is_none() {
            self.shift_item(key, false)?;
        }
        Ok(())
    }

    /// Moves up to `limit` items that went off their menus before `before` out of the tables refreshes and state
    /// files read, with their prices and history (nothing is deleted: `View::item`, `each_history` and the counts
    /// still find them, and one that comes back moves back). Returns how many it moved and how many it looked at;
    /// an item listed again since it went off is only taken off the list.
    pub fn move_off(&mut self, before: Time, limit: usize) -> Result<(usize, usize)> {
        let due: Vec<Vec<u8>> = self
            .dbs
            .items_removed
            .remap_data_type::<heed::types::DecodeIgnore>()
            .iter(&self.txn)?
            .map_while(|kv| kv.ok().map(|(k, ())| k.to_vec()))
            .take_while(|k| k.len() > 8 && k[..8] < time_bytes(before)[..])
            .take(limit)
            .collect();
        let mut moved = 0;
        for k in &due {
            self.dbs.items_removed.delete(&mut self.txn, k)?;
            let (at, key) = (&k[..8], &k[8..]);
            let Some(v) = self.dbs.items.get(&self.txn, key)? else { continue };
            let it: Item = decode(v)?;
            if it.removed_at.is_some_and(|t| time_bytes(t)[..] == at[..]) && self.shift_item(key, true)? {
                moved += 1;
            }
        }
        Ok((moved, due.len()))
    }

    fn move_item(&mut self, old: &[u8], new: &[u8]) -> Result<()> {
        self.dbs.items.delete(&mut self.txn, old)?;
        for db in [self.dbs.prices, self.dbs.price_history] {
            let rows: Vec<(Vec<u8>, Vec<u8>)> = db
                .prefix_iter(&self.txn, old)?
                .filter_map(|kv| kv.ok())
                .filter(|(k, _)| k.len() == old.len() + 1 || k.len() == old.len() + 9)
                .map(|(k, v)| (k.to_vec(), v.to_vec()))
                .collect();
            for (k, v) in rows {
                db.delete(&mut self.txn, &k)?;
                db.put(&mut self.txn, &[new, &k[old.len()..]].concat(), &v)?;
            }
        }
        Ok(())
    }

    pub fn put_price(&mut self, item: &[u8], p: &Price) -> Result<()> {
        self.dbs.prices.put(&mut self.txn, &price_key(item, p.tier), &encode(p)?)?;
        Ok(())
    }

    /// Puts an item's prices as given, by tier (a later price of a tier wins, as separate puts had it), writing only
    /// those that differ from what's stored and removing the tiers it no longer has. A refresh used to delete and
    /// write back every price of every item it saw, the same or not (6.6 million on minime, 2026-11-20): each one a
    /// page copied and written, and pages left half full.
    pub fn set_prices(&mut self, item: &[u8], prices: &[Price]) -> Result<()> {
        let mut new: Vec<(u8, rkyv::util::AlignedVec)> = Vec::with_capacity(prices.len());
        for p in prices {
            let bytes = encode(p)?;
            match new.iter_mut().find(|(t, _)| *t == p.tier) {
                Some(same_tier) => same_tier.1 = bytes,
                None => new.push((p.tier, bytes)),
            }
        }
        let old: Vec<(Vec<u8>, Vec<u8>)> = self
            .dbs
            .prices
            .prefix_iter(&self.txn, item)?
            .filter_map(|kv| kv.ok())
            .filter(|(k, _)| k.len() == item.len() + 1)
            .map(|(k, v)| (k.to_vec(), v.to_vec()))
            .collect();
        for (k, _) in &old {
            if !new.iter().any(|(t, _)| *t == k[k.len() - 1]) {
                self.dbs.prices.delete(&mut self.txn, k)?;
            }
        }
        for (tier, bytes) in &new {
            if !old.iter().any(|(k, v)| k[k.len() - 1] == *tier && v.as_slice() == bytes.as_slice()) {
                self.dbs.prices.put(&mut self.txn, &price_key(item, *tier), bytes)?;
            }
        }
        Ok(())
    }

    /// Removes an item's prices (before writing the fresh ones).
    pub fn delete_prices(&mut self, item: &[u8]) -> Result<()> {
        let keys: Vec<Vec<u8>> = self
            .dbs
            .prices
            .prefix_iter(&self.txn, item)?
            .filter_map(|kv| kv.ok())
            .filter(|(k, _)| k.len() == item.len() + 1)
            .map(|(k, _)| k.to_vec())
            .collect();
        for k in keys {
            self.dbs.prices.delete(&mut self.txn, &k)?;
        }
        Ok(())
    }

    pub fn put_history(&mut self, item: &[u8], tier: u8, p: &PricePoint) -> Result<()> {
        self.dbs.price_history.put(&mut self.txn, &history_key(item, tier, p.observed_at), &encode(p)?)?;
        // An imported point older than the kept earliest time moves it back.
        if let Some(since) = self.meta_text(HISTORY_SINCE)?.and_then(|t| t.parse::<i64>().ok())
            && p.observed_at.0 < since
        {
            self.put_meta_text(HISTORY_SINCE, &p.observed_at.0.to_string())?;
        }
        Ok(())
    }

    pub fn put_deal(&mut self, source: Source, source_deal_id: &str, d: &Deal) -> Result<()> {
        let mut k = d.store_id.to_be_bytes().to_vec();
        k.extend(source_key(source, source_deal_id)?);
        self.dbs.deals.put(&mut self.txn, &k, &encode(d)?)?;
        Ok(())
    }

    pub fn delete_deal(&mut self, store_id: u32, source: Source, source_deal_id: &str) -> Result<()> {
        let mut k = store_id.to_be_bytes().to_vec();
        k.extend(source_key(source, source_deal_id)?);
        self.dbs.deals.delete(&mut self.txn, &k)?;
        Ok(())
    }

    /// Adds a data-problem flag to a store; a flag already there stays once.
    pub fn add_flag(&mut self, store_id: u32, flag: &str) -> Result<()> {
        self.dbs.flags.put(&mut self.txn, &[&store_id.to_be_bytes()[..], flag.as_bytes()].concat(), &[])?;
        Ok(())
    }

    /// Takes a flag off a store; nothing happens when it isn't there.
    pub fn remove_flag(&mut self, store_id: u32, flag: &str) -> Result<()> {
        self.dbs.flags.delete(&mut self.txn, &[&store_id.to_be_bytes()[..], flag.as_bytes()].concat())?;
        Ok(())
    }

    pub fn add_event(&mut self, store_id: u32, at: Time, source: Option<Source>, kind: &str, detail: &str) -> Result<()> {
        let seq = self.next[3];
        self.next[3] += 1;
        let e = Event { source, kind: self.string(kind)?, detail: self.string(detail)? };
        let k = [&store_id.to_be_bytes()[..], &time_bytes(at), &seq.to_be_bytes()].concat();
        self.dbs.events.put(&mut self.txn, &k, &encode(&e)?)?;
        Ok(())
    }

    pub fn put_website(&mut self, store_id: u32, site: &model::Website) -> Result<()> {
        self.dbs.websites.put(&mut self.txn, &store_id.to_be_bytes(), &encode(site)?)?;
        Ok(())
    }

    pub fn put_area(&mut self, a: &model::RefreshArea) -> Result<()> {
        self.dbs.areas.put(&mut self.txn, &a.id.to_be_bytes(), &encode(a)?)?;
        Ok(())
    }

    pub fn put_run(&mut self, r: &model::Run) -> Result<()> {
        self.dbs.runs.put(&mut self.txn, &r.id.to_be_bytes(), &encode(r)?)?;
        Ok(())
    }

    /// The next run id, above any written so far.
    pub fn new_run_id(&self) -> Result<u32> {
        Ok(match self.dbs.runs.last(&self.txn)? {
            Some((k, _)) => u32::from_be_bytes(k.try_into().unwrap_or([0; 4])) + 1,
            None => 1,
        })
    }

    pub fn add_accuracy_check(&mut self, c: &model::AccuracyCheck) -> Result<()> {
        let seq = self.next[3];
        self.next[3] += 1;
        let k = [&time_bytes(c.checked_at)[..], &seq.to_be_bytes()].concat();
        self.dbs.accuracy.put(&mut self.txn, &k, &encode(c)?)?;
        Ok(())
    }

    pub fn put_pause(&mut self, source: Source, p: Option<&model::Pause>) -> Result<()> {
        match p {
            Some(p) => self.dbs.pauses.put(&mut self.txn, &[source.code()], &encode(p)?)?,
            None => {
                self.dbs.pauses.delete(&mut self.txn, &[source.code()])?;
            }
        }
        Ok(())
    }

    pub fn put_menu_hash(&mut self, source: Source, sid: &str, m: &MenuHash) -> Result<()> {
        let mut v = Vec::with_capacity(32);
        v.extend_from_slice(&m.hash.to_be_bytes());
        v.extend_from_slice(&m.changed_at.0.to_be_bytes());
        v.extend_from_slice(&m.unchanged.to_be_bytes());
        v.extend_from_slice(&m.items.to_be_bytes());
        v.extend_from_slice(&m.counted_at.0.to_be_bytes());
        self.dbs.menu_hashes.put(&mut self.txn, &menu_hash_key(source, sid), &v)?;
        Ok(())
    }

    /// Replaces a phone's demand record (`None` removes it), moving the cell counts from its old areas to its new
    /// ones. The work is this one phone's areas, never the table's.
    pub fn set_demand_profile(&mut self, profile: &str, new: Option<&DemandProfile>) -> Result<()> {
        set_demand_profile(&mut self.txn, &self.dbs, profile, new)
    }

    /// Drops the phones that haven't checked in since `before`, at most `limit` of them, oldest first (it reads only
    /// those). Returns how many went.
    pub fn expire_demand(&mut self, before: Time, limit: usize) -> Result<usize> {
        let mut gone = Vec::new();
        for kv in self.dbs.demand_time.iter(&self.txn)? {
            let (k, _) = kv?;
            if gone.len() >= limit || k.len() < 8 || i64::from_be_bytes(k[..8].try_into().unwrap()) >= before.0 {
                break;
            }
            gone.push(String::from_utf8_lossy(&k[8..]).into_owned());
        }
        for p in &gone {
            self.set_demand_profile(p, None)?;
        }
        Ok(gone.len())
    }

    /// Adds a phone's sponsored-spot counts for a store today.
    pub fn add_sponsor_stat(&mut self, at: Time, store_id: u32, shown: u32, tapped: u32) -> Result<()> {
        let day = (at.0.max(0) / 86_400_000) as u32;
        let mut k = day.to_be_bytes().to_vec();
        k.extend_from_slice(&store_id.to_be_bytes());
        let (s0, t0) = self.dbs.sponsor_stats.get(&self.txn, &k)?.filter(|v| v.len() == 8)
            .map_or((0, 0), |v| (u32::from_be_bytes(v[..4].try_into().unwrap()), u32::from_be_bytes(v[4..].try_into().unwrap())));
        let mut v = (s0.saturating_add(shown)).to_be_bytes().to_vec();
        v.extend_from_slice(&t0.saturating_add(tapped).to_be_bytes());
        self.dbs.sponsor_stats.put(&mut self.txn, &k, &v)?;
        Ok(())
    }

    /// Counts a searched spot for the sponsored-spot numbers, and drops days older than 180 (a few at a time).
    pub fn add_search(&mut self, at: Time, cell: (i16, i16), profile: &str) -> Result<()> {
        let day = (at.0.max(0) / 86_400_000) as u32;
        let mut k = day.to_be_bytes().to_vec();
        k.extend_from_slice(&cell_key(cell));
        k.extend_from_slice(profile.as_bytes());
        let n = self.dbs.searches.get(&self.txn, &k)?.and_then(|v| v.try_into().ok()).map_or(0, u32::from_be_bytes);
        self.dbs.searches.put(&mut self.txn, &k, &(n + 1).to_be_bytes())?;
        let cutoff = day.saturating_sub(180).to_be_bytes();
        let old: Vec<Vec<u8>> = self
            .dbs
            .searches
            .iter(&self.txn)?
            .take(20)
            .filter_map(|kv| kv.ok())
            .take_while(|(k, _)| k.len() >= 4 && k[..4] < cutoff[..])
            .map(|(k, _)| k.to_vec())
            .collect();
        for k in old {
            self.dbs.searches.delete(&mut self.txn, &k)?;
        }
        Ok(())
    }

    pub fn put_state_use(&mut self, st: State, at: Time) -> Result<()> {
        self.dbs.state_use.put(&mut self.txn, &[st.code()], &at.0.to_be_bytes())?;
        Ok(())
    }

    /// Removes menu snapshots older than `day` (days since 1970). Returns how many.
    pub fn prune_snapshots(&mut self, day: i32) -> Result<usize> {
        let old: Vec<Vec<u8>> = self
            .dbs
            .snapshots
            .iter(&self.txn)?
            .filter_map(|kv| kv.ok())
            .filter(|(k, _)| k.len() == 9 && ((u32::from_be_bytes(k[5..9].try_into().unwrap()) ^ (1 << 31)) as i32) < day)
            .map(|(k, _)| k.to_vec())
            .collect();
        for k in &old {
            self.dbs.snapshots.delete(&mut self.txn, k)?;
        }
        Ok(old.len())
    }

    pub fn put_camera_cell(&mut self, cell: (i16, i16), c: &model::CameraCell) -> Result<()> {
        self.dbs.camera_cells.put(&mut self.txn, &cell_key(cell), &encode(c)?)?;
        Ok(())
    }

    /// Replaces every suspected camera with these, each with its network id's text.
    pub fn replace_suspected(&mut self, cams: &[(String, model::SuspectedCamera)]) -> Result<()> {
        self.dbs.suspected_cameras.clear(&mut self.txn)?;
        for (id, c) in cams {
            let k = [&cell_key(camera_cell(c.lat, c.lon))[..], id.as_bytes()].concat();
            self.dbs.suspected_cameras.put(&mut self.txn, &k, &encode(c)?)?;
        }
        Ok(())
    }

    pub fn put_trend(&mut self, day: i32, st: Option<State>, category: u8, d: &model::TrendDay) -> Result<()> {
        self.dbs.trend.put(&mut self.txn, &trend_key(day, st, category), &encode(d)?)?;
        Ok(())
    }

    /// Replaces one source's medians with these: (state, city, size, the median).
    pub fn replace_outside_medians(&mut self, source: &str, rows: &[(State, String, String, model::OutsideMedian)]) -> Result<()> {
        let old: Vec<Vec<u8>> =
            self.dbs.outside_medians.prefix_iter(&self.txn, &[source.as_bytes(), &[0]].concat())?.filter_map(|kv| kv.ok()).map(|(k, _)| k.to_vec()).collect();
        for k in old {
            self.dbs.outside_medians.delete(&mut self.txn, &k)?;
        }
        for (st, city, size, m) in rows {
            self.put_outside_median(source, *st, city, size, m)?;
        }
        Ok(())
    }

    pub fn put_outside_median(&mut self, source: &str, st: State, city: &str, size: &str, m: &model::OutsideMedian) -> Result<()> {
        let k = [source.as_bytes(), &[0, st.code()], city.as_bytes(), &[0], size.as_bytes()].concat();
        self.dbs.outside_medians.put(&mut self.txn, &k, &encode(m)?)?;
        Ok(())
    }

    /// Keeps a text setting in `meta` (not the format version or the counters).
    pub fn put_meta_text(&mut self, name: &str, value: &str) -> Result<()> {
        self.dbs.meta.put(&mut self.txn, name.as_bytes(), value.as_bytes())?;
        Ok(())
    }

    pub fn put_tax_rate(&mut self, st: State, city: &str, layer: &str, applies_to: &str, t: &model::TaxRate) -> Result<()> {
        let k = [&[st.code()][..], city.as_bytes(), &[0], layer.as_bytes(), &[0], applies_to.as_bytes()].concat();
        self.dbs.tax_rates.put(&mut self.txn, &k, &encode(t)?)?;
        Ok(())
    }

    pub fn put_outline(&mut self, state: State, o: &model::Outline) -> Result<()> {
        self.dbs.outlines.put(&mut self.txn, &[state.code()], &encode(o)?)?;
        Ok(())
    }

    /// Writes one merge row as it is (the import); `merge_products` is the Products screen's merge.
    pub fn put_merge(&mut self, from: &str, to: &str, at: Time) -> Result<()> {
        too_long(from)?;
        self.dbs.merges.put(&mut self.txn, from.as_bytes(), &[&at.0.to_be_bytes()[..], to.as_bytes()].concat())?;
        Ok(())
    }

    /// Merges product key `from` into `to`, as the Products screen does: into `to`'s own target, so no chains form, and
    /// the keys merged into `from` before follow it. Returns the key `from` now belongs to.
    pub fn merge_products(&mut self, from: &str, to: &str, now: Time) -> Result<String> {
        if from == to {
            return Err(Error::Value("pick two different products".into()));
        }
        let target = self.merged_into(to)?.unwrap_or_else(|| to.to_owned());
        // `to` was already merged into `from`: the two are one product already.
        if target == from {
            return Ok(target);
        }
        self.put_merge(from, &target, now)?;
        for (k, into, at) in self.merges()? {
            if into == from {
                self.put_merge(&k, &target, at)?;
            }
        }
        self.dbs.meta.put(&mut self.txn, b"merges_at", &now.0.to_be_bytes())?;
        Ok(target)
    }

    /// Asks packd to build every state's file again (as a merge does): after menus are changed outside a refresh.
    pub fn rebuild_all(&mut self, now: Time) -> Result<()> {
        self.dbs.meta.put(&mut self.txn, b"merges_at", &now.0.to_be_bytes())?;
        Ok(())
    }

    /// Undoes a merge. Whether there was one.
    pub fn unmerge_product(&mut self, from: &str, now: Time) -> Result<bool> {
        let had = self.dbs.merges.delete(&mut self.txn, from.as_bytes())?;
        if had {
            self.dbs.meta.put(&mut self.txn, b"merges_at", &now.0.to_be_bytes())?;
        }
        Ok(had)
    }

    /// The day's menu snapshot, as JSON (the last refresh of the day wins).
    pub fn put_snapshot(&mut self, store_id: u32, source: Source, day: i32, json: &str) -> Result<()> {
        self.dbs.snapshots.put(&mut self.txn, &snapshot_key(store_id, source, day), json.as_bytes())?;
        Ok(())
    }
}

pub struct Reader<'e> {
    txn: RoTxn<'e, WithTls>,
    dbs: Dbs,
}

impl View for Reader<'_> {
    fn txn(&self) -> &RoTxn<'_> {
        &self.txn
    }

    fn dbs(&self) -> &Dbs {
        &self.dbs
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn outside_hours_by_source() {
        use model::Source::{Dutchie, Leafly, Weedmaps};
        assert_eq!(outside_hours_from(None, Dutchie), 48.0);
        assert_eq!(outside_hours_from(None, Weedmaps), 336.0);
        assert_eq!(outside_hours_from(Some("dutchie=24, weedmaps=168"), Dutchie), 24.0);
        assert_eq!(outside_hours_from(Some("dutchie=24, weedmaps=168"), Weedmaps), 168.0);
        assert_eq!(outside_hours_from(Some("dutchie=24, weedmaps=168"), Leafly), 336.0);
        // Nonsense leaves the usual.
        assert_eq!(outside_hours_from(Some("dutchie=soon,weedmaps=0"), Dutchie), 48.0);
        assert_eq!(outside_hours_from(Some("dutchie=soon,weedmaps=0"), Weedmaps), 336.0);
    }

    #[test]
    fn demand_any_only_with_a_phone() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        assert!(!store.read().unwrap().demand_any().unwrap());
        let mut w = store.write().unwrap();
        let p = DemandProfile { home: Some((36.15, -95.99, 10.0)), pins: vec![], last: 1 };
        w.set_demand_profile("phone-one", Some(&p)).unwrap();
        w.commit().unwrap();
        assert!(store.read().unwrap().demand_any().unwrap());
        let mut w = store.write().unwrap();
        w.set_demand_profile("phone-one", None).unwrap();
        w.commit().unwrap();
        assert!(!store.read().unwrap().demand_any().unwrap());
    }

    #[test]
    fn old_demand_rows_convert_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        {
            let store = Store::open(dir.path(), 16 << 20).unwrap();
            let mut w = store.write().unwrap();
            let old = |cell: (i16, i16), kind: DemandKind, at: i64| {
                let mut k = cell_key(cell).to_vec();
                k.push(kind as u8);
                k.extend_from_slice(b"old-phone-1");
                (k, at.to_be_bytes())
            };
            for cell in demand_cells_around(36.15, -95.99, 10.0) {
                let (k, v) = old(cell, DemandKind::Home, now);
                w.dbs.demand.put(&mut w.txn, &k, &v).unwrap();
            }
            let (k, v) = old(demand_cell(35.0, -97.0), DemandKind::Pin, now);
            w.dbs.demand.put(&mut w.txn, &k, &v).unwrap();
            w.commit().unwrap();
        }
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let r = store.read().unwrap();
        let p = r.demand_profile("old-phone-1").unwrap().unwrap();
        assert!(p.home.is_some());
        assert_eq!(p.pins.len(), 1);
        let cells = r.demand_cells().unwrap();
        assert!(cells.contains(&demand_cell(36.15, -95.99)));
        assert!(cells.contains(&demand_cell(35.0, -97.0)));
        assert_eq!(r.dbs.demand.len(&r.txn).unwrap(), 0);
    }

    use super::*;
    use model::{ProductType, Time};

    fn item(store_id: u32, id: u64) -> Item {
        Item {
            id, store_id, source: Source::Dutchie, name: StrId(1), brand: None, product_type: Some(ProductType::Flower),
            subtype: None, strain: None, strain_source: None, form: None, infused: None, thc: None, thc_mg: None,
            thca: None, cbd: None, license: None, product_key: None, catalog_id: None, item_url: None, image_url: None,
            name_parts: None, terpenes: None, deal_title: None, pack_count: None, source_updated_at: None,
            first_seen_at: None, fetched_at: Time(0), removed_at: None,
        }
    }

    fn price(tier: u8, p: f64) -> Price {
        Price {
            tier, price: p, original_price: None, on_sale: None, label: None, weight_g: Some(3.5), weight_source: None,
            price_per_g: None, price_per_100mg_thc: None, flags: vec![], auto_flags: vec![], stock: None,
        }
    }

    fn store_row(w: &mut Writer, id: u32, lat: f64, lon: f64, city: &str, phone: &str) -> StoreRow {
        StoreRow {
            id, name: w.string("A store").unwrap(), address: None, city: w.opt_string(Some(city)).unwrap(),
            state: State::parse("OK"), zip: None, phone: w.opt_string(Some(phone)).unwrap(), lat_e6: model::e6(lat),
            lon_e6: model::e6(lon), hours: None, timezone: None, license: None, license_number: None, services: None,
            created_at: Time(0), updated_at: Time(0),
        }
    }

    #[test]
    fn write_read_and_keys_dont_bleed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        let a = w.string("Blue Dream").unwrap();
        assert_eq!(w.string("Blue Dream").unwrap(), a);
        // Item ids "1" and "12": their prices mustn't mix.
        let k1 = w.put_item("1", &item(7, 1)).unwrap();
        let k12 = w.put_item("12", &item(7, 2)).unwrap();
        w.put_price(&k1, &price(1, 20.00005)).unwrap();
        w.put_price(&k12, &price(1, 30.0)).unwrap();
        w.put_price(&k12, &price(2, 55.0)).unwrap();
        for (t, p) in [(Time(-5), 1.0), (Time(1_761_000_000_000), 2.0), (Time(3), 3.0)] {
            let point = PricePoint { observed_at: t, price: p, original_price: None, on_sale: None, weight_g: None };
            w.put_history(&k1, 1, &point).unwrap();
        }
        assert_eq!(w.item_key_of(Source::Dutchie, "12").unwrap(), Some(k12.clone()));
        assert_eq!(w.last_history(&k1, 1).unwrap().map(|p| p.price), Some(2.0));
        assert_eq!(w.new_item_id(), 3);
        w.commit().unwrap();

        let r = store.read().unwrap();
        assert_eq!(r.text(a).unwrap().as_deref(), Some("Blue Dream"));
        assert_eq!(r.items_of(7).unwrap().len(), 2);
        assert_eq!(r.prices_of(&k1).unwrap().iter().map(|p| p.price).collect::<Vec<_>>(), [20.00005]);
        assert_eq!(r.prices_of(&k12).unwrap().len(), 2);
        let times: Vec<i64> = r.history_of(&k1, 1).unwrap().iter().map(|p| p.observed_at.0).collect();
        assert_eq!(times, [-5, 3, 1_761_000_000_000]);
        let c = r.counts().unwrap();
        assert_eq!((c.items, c.prices, c.price_history, c.strings), (2, 3, 3, 1));
        assert_eq!(item_key_parts(&k12), Some((7, Source::Dutchie, "12".into())));
    }

    #[test]
    fn a_size_repeated_but_for_its_tier_is_left_out() {
        let mut each = price(2, 20.0);
        each.label = Some(StrId(4));
        let mut list = vec![price(1, 20.0), each.clone(), price(3, 20.0), price(4, 35.0), Price { tier: 5, ..each }];
        save::drop_repeated_sizes(&mut list);
        assert_eq!(list.iter().map(|p| p.tier).collect::<Vec<_>>(), [1, 2, 4]);
    }

    #[test]
    fn prices_written_only_when_they_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        let k = w.put_item("1", &item(7, 1)).unwrap();
        w.set_prices(&k, &[price(1, 20.0), price(2, 35.0), price(3, 60.0)]).unwrap();
        w.commit().unwrap();
        // The same prices again: nothing changes, so the price stays where it was in the file (LMDB hands out values
        // in place). A delete and put copies its page to a new one.
        let at = |store: &Store| {
            let r = store.read().unwrap();
            r.dbs.prices.get(&r.txn, &price_key(&k, 2)).unwrap().unwrap().as_ptr() as usize
        };
        let before = at(&store);
        let mut w = store.write().unwrap();
        w.set_prices(&k, &[price(1, 20.0), price(2, 35.0), price(3, 60.0)]).unwrap();
        w.commit().unwrap();
        assert_eq!(at(&store), before);
        // One changed, one gone, a tier given twice (the later wins, as puts had it).
        let mut w = store.write().unwrap();
        w.set_prices(&k, &[price(1, 20.0), price(2, 30.0), price(2, 32.0)]).unwrap();
        w.commit().unwrap();
        let got: Vec<(u8, f64)> = store.read().unwrap().prices_of(&k).unwrap().iter().map(|p| (p.tier, p.price)).collect();
        assert_eq!(got, [(1, 20.0), (2, 32.0)]);
        let mut w = store.write().unwrap();
        w.set_prices(&k, &[]).unwrap();
        w.commit().unwrap();
        assert!(store.read().unwrap().prices_of(&k).unwrap().is_empty());
    }

    #[test]
    fn the_earliest_history_time_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let point = |t: i64| PricePoint { observed_at: Time(t), price: 1.0, original_price: None, on_sale: None, weight_g: None };
        let mut w = store.write().unwrap();
        let k = w.put_item("1", &item(7, 1)).unwrap();
        w.put_history(&k, 1, &point(500)).unwrap();
        w.commit().unwrap();
        assert_eq!(store.read().unwrap().history_since().unwrap(), Some(Time(500)));
        let mut w = store.write().unwrap();
        w.put_meta_text(HISTORY_SINCE, "500").unwrap();
        // Later points leave it; an older one (an import) moves it back.
        w.put_history(&k, 1, &point(900)).unwrap();
        w.commit().unwrap();
        assert_eq!(store.read().unwrap().history_since().unwrap(), Some(Time(500)));
        let mut w = store.write().unwrap();
        w.put_history(&k, 2, &point(100)).unwrap();
        w.commit().unwrap();
        assert_eq!(store.read().unwrap().history_since().unwrap(), Some(Time(100)));
    }

    #[test]
    fn a_backup_copy_through_the_pipe_opens_as_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 64 << 20).unwrap();
        let mut w = store.write().unwrap();
        for n in 0..3000u32 {
            let k = w.put_item(&n.to_string(), &item(7, n as u64 + 1)).unwrap();
            w.set_prices(&k, &[price(1, n as f64)]).unwrap();
        }
        w.commit().unwrap();
        let mut copy = Vec::new();
        let n = store.copy_compacted_to(&mut copy).unwrap();
        assert_eq!(n as usize, copy.len());
        let restored = tempfile::tempdir().unwrap();
        std::fs::write(restored.path().join("data.mdb"), &copy).unwrap();
        let again = Store::open(restored.path(), 64 << 20).unwrap();
        let r = again.read().unwrap();
        assert_eq!(r.counts().unwrap().items, 3000);
        let k = item_key(7, Source::Dutchie, "2999").unwrap();
        assert_eq!(r.prices_of(&k).unwrap()[0].price, 2999.0);
    }

    /// An item, a price and a history point each for "on" (on its menu), "late" (off a day), "gone" (off ten days).
    fn three_items(store: &Store, day: i64) -> [Vec<u8>; 3] {
        let mut w = store.write().unwrap();
        // The shared one first: `item` names every item StrId(1).
        let shared = w.string("everyone uses this").unwrap();
        let name = w.string("only gone uses this").unwrap();
        let mut keys = Vec::new();
        for (n, (sid, off_days)) in [("on", None), ("late", Some(1)), ("gone", Some(10))].into_iter().enumerate() {
            let mut it = item(7, n as u64 + 1);
            it.removed_at = off_days.map(|d: i64| Time(100 * day - d * day));
            it.name = if sid == "gone" { name } else { shared };
            it.brand = Some(shared);
            let k = w.put_item(sid, &it).unwrap();
            w.set_prices(&k, &[price(1, 10.0 + n as f64)]).unwrap();
            w.put_history(&k, 1, &PricePoint { observed_at: Time(5), price: 10.0, original_price: None, on_sale: None, weight_g: None }).unwrap();
            keys.push(k);
        }
        w.commit().unwrap();
        keys.try_into().unwrap()
    }

    #[test]
    fn items_long_off_their_menus_move_out_and_back() {
        let day = 86_400_000;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let [on, late, gone] = three_items(&store, day);
        let before = store.read().unwrap().counts().unwrap();
        let mut w = store.write().unwrap();
        // Off before day 97: "gone" only; "late" stays listed for later.
        assert_eq!(w.move_off(Time(97 * day), 100).unwrap(), (1, 1));
        w.commit().unwrap();
        let r = store.read().unwrap();
        assert_eq!(r.items_of(7).unwrap().iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(), [on.clone(), late.clone()]);
        assert!(r.prices_of(&gone).unwrap().is_empty());
        assert!(r.history_of(&gone, 1).unwrap().is_empty());
        assert_eq!(r.counts().unwrap(), before);
        assert!(r.item(&gone).unwrap().is_some());
        let mut series = 0;
        r.each_history(&mut |_, _, _| { series += 1; Ok(()) }).unwrap();
        let mut with_prices = 0;
        r.each_item_with_prices(&mut |_, _, p| { with_prices += p.len(); Ok(()) }).unwrap();
        assert_eq!((series, with_prices), (3, 3));
        drop(r);
        // "late" comes back on its menu before it's due: taken off the list, left where it is.
        let mut w = store.write().unwrap();
        let mut back = w.item(&late).unwrap().unwrap();
        back.removed_at = None;
        w.put_item("late", &back).unwrap();
        assert_eq!(w.move_off(Time(1000 * day), 100).unwrap(), (0, 1));
        assert_eq!(w.items_of(7).unwrap().len(), 2);
        // "gone" comes back: with its price and history.
        let mut again = w.item(&gone).unwrap().unwrap();
        again.removed_at = None;
        w.put_item("gone", &again).unwrap();
        assert_eq!(w.prices_of(&gone).unwrap().len(), 1);
        assert_eq!(w.history_of(&gone, 1).unwrap().len(), 1);
        assert_eq!(w.counts().unwrap(), before);
        assert_eq!(w.dbs.items_off.len(&w.txn).unwrap(), 0);
        w.commit().unwrap();
    }

    #[test]
    fn a_rebuild_keeps_every_row_and_sorts_out_items_off_their_menus() {
        let day = 86_400_000;
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let from = Store::open(a.path(), 16 << 20).unwrap();
        let [on, late, gone] = three_items(&from, day);
        let mut w = from.write().unwrap();
        for n in 0..5000u32 {
            let k = w.put_item(&format!("more {n}"), &item(8, 10 + n as u64)).unwrap();
            w.set_prices(&k, &[price(1, n as f64), price(2, 2.0 * n as f64)]).unwrap();
        }
        w.add_flag(7, "a flag").unwrap();
        w.commit().unwrap();
        let to = Store::open(b.path(), 64 << 20).unwrap();
        rebuild::rebuild(&from, &to, Time(100 * day), &|_| {}).unwrap();
        assert_eq!(rebuild::compare(&from, &to).unwrap(), Vec::<String>::new());
        let r = to.read().unwrap();
        assert_eq!(r.counts().unwrap(), from.read().unwrap().counts().unwrap());
        assert_eq!(r.items_of(7).unwrap().len(), 2);
        assert!(r.item(&gone).unwrap().is_some() && r.item(&late).unwrap().is_some());
        assert_eq!(r.prices_of(&on).unwrap()[0].price, 10.0);
        // The texts: the one only "gone" used is off, and both still read.
        assert_eq!((r.dbs.strings.len(&r.txn).unwrap(), r.dbs.strings_off.len(&r.txn).unwrap()), (1, 1));
        assert_eq!(r.text(r.item(&gone).unwrap().unwrap().name).unwrap().as_deref(), Some("only gone uses this"));
        assert_eq!(r.flags_of(7).unwrap(), ["a flag"]);
        drop(r);
        // "late" is still listed, so it moves off when it's due; and writing goes on from the counters.
        let mut w = to.write().unwrap();
        assert_eq!(w.move_off(Time(1000 * day), 100).unwrap(), (1, 1));
        assert_eq!(w.string("everyone uses this").unwrap(), from.read().unwrap().items_of(7).unwrap()[0].1.brand.unwrap());
        assert_eq!(w.new_item_id(), from.write().unwrap().new_item_id());
        w.commit().unwrap();
    }

    #[test]
    fn a_moved_item_takes_its_prices_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        let old = w.put_item("x", &item(7, 1)).unwrap();
        w.put_price(&old, &price(1, 10.0)).unwrap();
        w.put_history(&old, 1, &PricePoint { observed_at: Time(5), price: 10.0, original_price: None, on_sale: None, weight_g: None }).unwrap();
        let new = w.put_item("x", &item(9, 1)).unwrap();
        assert_ne!(old, new);
        assert!(w.item(&old).unwrap().is_none());
        assert_eq!(w.prices_of(&new).unwrap().len(), 1);
        assert_eq!(w.history_of(&new, 1).unwrap().len(), 1);
        assert_eq!(w.counts().unwrap().prices, 1);
    }

    #[test]
    fn merges_point_at_the_final_product() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        assert!(w.merge_products("a", "a", Time(1)).is_err());
        assert_eq!(w.merge_products("a", "b", Time(1)).unwrap(), "b");
        // Into a key that's merged already: its target, so no chain forms.
        assert_eq!(w.merge_products("c", "a", Time(2)).unwrap(), "b");
        // b merged on: the keys merged into it follow.
        assert_eq!(w.merge_products("b", "d", Time(3)).unwrap(), "d");
        let all: Vec<(String, String)> = w.merges().unwrap().into_iter().map(|(f, t, _)| (f, t)).collect();
        assert_eq!(all, [("a".into(), "d".into()), ("b".into(), "d".into()), ("c".into(), "d".into())]);
        // d into a key already merged into d: one product already, and no key merges into itself.
        assert_eq!(w.merge_products("d", "a", Time(4)).unwrap(), "d");
        assert_eq!(w.merged_into("d").unwrap(), None);
        assert_eq!(w.merges_changed_at().unwrap(), Some(Time(3)));
        assert!(w.unmerge_product("c", Time(5)).unwrap());
        assert!(!w.unmerge_product("c", Time(6)).unwrap());
        assert_eq!(w.merged_into("c").unwrap(), None);
        assert_eq!(w.merges_changed_at().unwrap(), Some(Time(5)));
    }

    #[test]
    fn candidates_by_distance_city_and_phone() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        // Miami, OK; a store 0.5 mi off; one 30 mi off in Miami too; one far off with the same phone; one far and unrelated.
        for (id, lat, lon, city, phone) in [
            (1, 36.8743, -94.8775, "Miami", "(918) 555-0101"), (2, 36.8815, -94.8775, "Commerce", "918-555-0102"),
            (3, 36.4300, -94.8775, "miami", "918-555-0103"), (4, 35.4676, -97.5164, "Oklahoma City", "+1 918 555 0199"),
            (5, 35.4676, -97.5164, "Oklahoma City", "405-555-0000"),
        ] {
            let s = store_row(&mut w, id, lat, lon, city, phone);
            w.put_store(&s).unwrap();
        }
        let got = w.candidates(36.8743, -94.8775, "MIAMI", State::parse("OK"), Some("9185550199")).unwrap();
        let ids: Vec<u32> = got.iter().map(|c| c.0).collect();
        assert_eq!(ids, [1, 2, 3, 4]);
        assert!((got[1].1 - 0.497).abs() < 0.01, "{}", got[1].1);
        assert_eq!(w.new_store_id(), 6);
    }

    #[test]
    fn older_formats_upgrade_or_refuse() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let old = (FORMAT_VERSION - 1).to_be_bytes();
        // With no step from the older format, it says to re-import; a newer one is refused.
        let mut txn = store.env.write_txn().unwrap();
        assert!(upgrade(&mut txn, &store.dbs, FORMAT_VERSION - 1, &[]).is_err());
        assert!(upgrade(&mut txn, &store.dbs, FORMAT_VERSION + 1, &[]).is_err());
        // A step runs and the version moves on.
        store.dbs.meta.put(&mut txn, b"format_version", &old).unwrap();
        let step: Upgrade = |t, d| Ok(d.meta.put(t, b"upgraded", b"yes")?);
        upgrade(&mut txn, &store.dbs, FORMAT_VERSION - 1, &[(FORMAT_VERSION, step)]).unwrap();
        assert_eq!(store.dbs.meta.get(&txn, b"upgraded").unwrap(), Some(&b"yes"[..]));
        assert_eq!(store.dbs.meta.get(&txn, b"format_version").unwrap(), Some(&FORMAT_VERSION.to_be_bytes()[..]));
        txn.commit().unwrap();
        drop(store);
        assert!(Store::open(dir.path(), 16 << 20).is_ok());
    }

    #[test]
    fn reopening_keeps_string_ids() {
        let dir = tempfile::tempdir().unwrap();
        let first = {
            let store = Store::open(dir.path(), 16 << 20).unwrap();
            let mut w = store.write().unwrap();
            let id = w.string("a").unwrap();
            w.commit().unwrap();
            id
        };
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        assert_eq!(w.string("a").unwrap(), first);
        assert_ne!(w.string("b").unwrap(), first);
    }
}
