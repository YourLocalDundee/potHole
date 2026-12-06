//! What the phone keeps: its state files, in `states/` under the app's private files folder, each memory-mapped and
//! read in place. A file is checked once, when it's imported; after that it's opened without the check, so the app
//! starts in milliseconds whatever the file's size.

use crate::profile::{Profile, Trackers};
use crate::screens::now_ms;
use crate::wire::{In, Out};
use model::State;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// A state file this build reads: `<ST>-v<format>.pack`.
pub(crate) fn file_name(st: State) -> String {
    format!("{}-v{}.pack", st.usps(), pack::FORMAT_VERSION)
}

/// The state's files in older formats, which an earlier build of the app downloaded (format 7 until 0.6.17).
fn older_files(dir: &Path, st: State) -> Vec<PathBuf> {
    (1..pack::FORMAT_VERSION).map(|v| dir.join(format!("{}-v{v}.pack", st.usps()))).filter(|p| p.exists()).collect()
}

pub(crate) struct Kept {
    pub(crate) state: State,
    pub(crate) map: memmap2::Mmap,
    /// Its pages are read in already, or a thread is doing it (`warm`).
    warmed: std::sync::atomic::AtomicBool,
    /// The "What?" box's suggestions are looked up in this, made once (`suggest_index`).
    suggest: std::sync::OnceLock<search::SuggestIndex>,
}

impl Kept {
    pub(crate) fn file(&self) -> &pack::ArchivedStateFile {
        // Safety: only files `import` checked with `pack::open` are kept under this build's name, and nothing else
        // writes them.
        unsafe { pack::open_unchecked(&self.map) }
    }

    pub(crate) fn suggest_index(&self) -> &search::SuggestIndex {
        self.suggest.get_or_init(|| search::SuggestIndex::new(self.file()))
    }
}

/// The last search: its state, the middle of its area and its whole result, for the product page's miles, the deals
/// list and adding to the cart.
pub(crate) struct Last {
    pub(crate) state: State,
    pub(crate) result: search::Lean,
}

pub struct Phone {
    /// The state files' folder.
    pub(crate) dir: PathBuf,
    files_dir: PathBuf,
    /// Shared, so a search keeps reading its file while the lock is let go for the routing server, and an update
    /// can swap the file in under it.
    states: Vec<Arc<Kept>>,
    pub(crate) profile: Profile,
    pub(crate) trackers: Trackers,
    pub(crate) last: Option<Last>,
    /// States the phone kept in an older format and not yet in this one: the next update downloads them whole
    /// (`update_ask`), and the old file goes once the new one is in (`swap_in`), so an app update keeps the person's
    /// states.
    pub(crate) carried: Vec<State>,
}

fn map(path: &Path) -> Result<memmap2::Mmap, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // Safety: the file is the app's own and is replaced by renaming a new one over it, never written in place.
    unsafe { memmap2::Mmap::map(&f) }.map_err(|e| format!("{}: {e}", path.display()))
}

fn kept(state: State, path: &Path) -> Result<Arc<Kept>, String> {
    Ok(Arc::new(Kept { state, map: map(path)?, warmed: std::sync::atomic::AtomicBool::new(false), suggest: std::sync::OnceLock::new() }))
}

/// The state searched last, kept in `last_state` in the app's files folder: the one read in when the app opens.
fn last_state(files_dir: &Path) -> Option<State> {
    State::parse(std::fs::read_to_string(files_dir.join("last_state")).ok()?.trim())
}

/// A kept state's outline from its file.
fn outline_of(k: &Kept) -> model::Outline {
    let polygons = k
        .file()
        .outline
        .iter()
        .map(|p| p.iter().map(|r| r.iter().map(|x| [x[0].to_native(), x[1].to_native()]).collect()).collect())
        .collect();
    model::Outline { polygons }
}

/// The parts of a state file a search doesn't read, only a product's page for its own item: the price history, the
/// item URLs and the sources' item ids (14 MB of Oklahoma's 159). Left out of `warm`, they load when a page reads them.
/// (The image URLs stay warm: a product page looks through every item's for the same photo.) The
/// strings stay warm: a search reads the names of the rows it shows, one page of the string blob each, and with them
/// cold Tulsa's first search took 1.3 s on the emulator instead of 0.1 (2026-11-20). Sorted byte ranges within the map.
fn cold_ranges(k: &Kept) -> Vec<(usize, usize)> {
    let base = k.map.as_ptr() as usize;
    fn range<T>(v: &[T], base: usize) -> (usize, usize) {
        let start = v.as_ptr() as usize - base;
        (start, start + std::mem::size_of_val(v))
    }
    let (f, it) = (k.file(), &k.file().items);
    let mut cold = vec![
        range(f.history_at.as_slice(), base),
        range(f.history_price.as_slice(), base),
        range(f.history_sale.as_slice(), base),
        range(f.prices.history.as_slice(), base),
        range(it.item_url.as_slice(), base),
        range(it.item_url_head.as_slice(), base),
        range(it.source_item_id.as_slice(), base),
    ];
    cold.sort_unstable();
    cold
}

/// Reads the parts of a state file a search uses in, and touches their pages, on a background thread, so the first
/// search finds them mapped instead of waiting on storage and faulting them in one by one (Tulsa's first search was
/// 944 to 1,225 ms on the emulator, the next ones 130 to 190 ms). Once per file. Only the state searched last is warmed
/// when the app opens (until 0.6.9 every state was: 1.6 GB read at each start with 15 states), and another state when
/// a search first goes to it. Until 0.6.12 the whole file was (`cold_ranges`).
fn warm(k: Arc<Kept>) -> Arc<Kept> {
    if k.warmed.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return k;
    }
    let held = Arc::clone(&k);
    let _ = std::thread::Builder::new().name("warm".into()).spawn(move || {
        const PAGE: usize = 4096;
        let len = held.map.len();
        // The warm stretches: what lies between the cold ranges, in whole pages.
        let mut warm: Vec<(usize, usize)> = Vec::new();
        let mut at = 0;
        for (start, end) in cold_ranges(&held) {
            let (start, end) = (start.min(len), end.min(len));
            if start > at {
                warm.push((at, start));
            }
            at = at.max(end);
        }
        warm.push((at, len));
        #[cfg(unix)]
        for &(start, end) in &warm {
            let from = start / PAGE * PAGE;
            if end > from {
                let _ = held.map.advise_range(memmap2::Advice::WillNeed, from, end - from);
            }
        }
        let mut sum = 0u8;
        let mut touched = 0usize;
        for (start, end) in warm {
            let mut page = start / PAGE * PAGE;
            while page < end {
                // The app left the screen meanwhile (`Phone::rest`): stop reading in.
                touched += 1;
                if touched % 256 == 0 && !held.warmed.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                // Safety: reading a byte of a live map.
                sum = sum.wrapping_add(unsafe { std::ptr::read_volatile(held.map.as_ptr().add(page)) });
                page += PAGE;
            }
        }
        std::hint::black_box(sum);
        // Then the suggestions' lists, so the first letters typed don't wait for them.
        held.suggest_index();
    });
    k
}

impl Phone {
    /// The state files in `files_dir`'s `states/` folder, the state searched last read in for the first search.
    pub fn open(files_dir: &Path) -> Result<Phone, String> {
        Phone::open_for(files_dir, true)
    }

    /// `open` for a screen (`shown`), or for a background job, which reads nothing in: a job that finds no update
    /// touches no state file at all (until 0.6.13 each 15-minute check that started the app read the last state's
    /// whole file in, 140 to 350 MB).
    pub fn open_for(files_dir: &Path, shown: bool) -> Result<Phone, String> {
        let dir = files_dir.join("states");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        crate::remembered::set_dir(files_dir);
        let mut states = Vec::new();
        let mut carried = Vec::new();
        for st in State::all() {
            let path = dir.join(file_name(st));
            if path.exists() {
                states.push(kept(st, &path)?);
                for old in older_files(&dir, st) {
                    let _ = std::fs::remove_file(old);
                }
            } else if !older_files(&dir, st).is_empty() {
                carried.push(st);
            }
        }
        // The state searched last is the one the next search most likely wants; a phone with no search yet has its
        // first state (the home state it was offered).
        let last = last_state(files_dir);
        if let Some(k) = states.iter().find(|k| Some(k.state) == last).or(states.first()).filter(|_| shown) {
            warm(Arc::clone(k));
        }
        Ok(Phone {
            dir,
            files_dir: files_dir.to_owned(),
            states,
            profile: Profile::load(files_dir),
            trackers: Trackers::load(files_dir),
            last: None,
            carried,
        })
    }

    /// The app left the screen (`rest`): every state file's pages are let go, so a phone short of memory has less
    /// reason to close the app (two states touched held 354 MB on the emulator; Android closes the largest apps in
    /// the background first, and a closed app starts cold). The files stay mapped: a page is read from its file
    /// again when next touched, a background job's search included. Back on the screen (`!rest`): the last search's
    /// state is read in again, as when the app opens.
    pub(crate) fn rest(&mut self, rest: bool) {
        if rest {
            for k in &self.states {
                k.warmed.store(false, std::sync::atomic::Ordering::Relaxed);
                // Safety: a read-only map of a file nothing writes through: a page let go comes back from the file.
                #[cfg(unix)]
                let _ = unsafe { k.map.unchecked_advise(memmap2::UncheckedAdvice::DontNeed) };
            }
        } else if let Some(k) = self.kept_now() {
            warm(Arc::clone(k));
        }
    }

    pub(crate) fn save_profile(&self) -> Result<(), String> {
        self.profile.save(&self.files_dir)
    }

    /// The app's private files folder.
    pub(crate) fn files_dir(&self) -> &Path {
        &self.files_dir
    }

    pub(crate) fn save_trackers(&self) -> Result<(), String> {
        self.trackers.save(&self.files_dir)
    }

    /// The state files on the phone, shared (an update reads the one it starts from without the lock).
    pub(crate) fn kept(&self) -> &[Arc<Kept>] {
        &self.states
    }

    /// Puts a checked file in place of its state's (`updates`): `path` is renamed over the state's file and mapped.
    /// A search still reading the old file keeps it until it's done.
    pub(crate) fn swap_in(&mut self, st: State, path: &Path) -> Result<(), String> {
        let to = self.dir.join(file_name(st));
        // Let go of this map first: Windows won't rename over a mapped file (Android doesn't mind).
        let was_warm = self.states.iter().any(|k| k.state == st && k.warmed.load(std::sync::atomic::Ordering::Relaxed));
        self.states.retain(|k| k.state != st);
        let renamed = std::fs::rename(path, &to).map_err(|e| format!("{}: {e}", to.display()));
        if to.exists() {
            for old in older_files(&self.dir, st) {
                let _ = std::fs::remove_file(old);
            }
            self.carried.retain(|c| *c != st);
            let k = kept(st, &to)?;
            // A state in use stays read in; one that isn't waits for a search to go to it.
            self.states.push(if was_warm { warm(k) } else { k });
        }
        renamed
    }

    /// The state files on the phone.
    pub(crate) fn files(&self) -> impl Iterator<Item = &pack::ArchivedStateFile> {
        self.states.iter().map(|k| k.file())
    }

    pub(crate) fn first_state(&self) -> Option<State> {
        self.states.first().map(|k| k.state)
    }

    /// The last search's state file, else the first on the phone.
    pub(crate) fn file(&self) -> Option<&pack::ArchivedStateFile> {
        self.kept_now().map(|k| k.file())
    }

    /// The last search's state, else the first on the phone.
    pub(crate) fn kept_now(&self) -> Option<&Arc<Kept>> {
        let st = self.last.as_ref().map(|l| l.state);
        self.states.iter().find(|k| Some(k.state) == st).or(self.states.first())
    }

    /// The middle of the last search's area (its first centre).
    pub(crate) fn centre(&self) -> Option<(f64, f64)> {
        let (lon, lat) = *self.last.as_ref()?.result.centers.first()?;
        (lat.is_finite() && lon.is_finite()).then_some((lat, lon))
    }

    /// Takes in a downloaded state file (zstd-compressed or not): checks it, then keeps it under its state's name,
    /// replacing an older one. Gives its state.
    pub fn import(&mut self, path: &Path) -> Result<State, String> {
        let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let raw = if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) { zstd::decode_all(&raw[..]).map_err(|e| e.to_string())? } else { raw };
        let bytes = pack::aligned(&raw);
        let st = {
            let f = pack::open(&bytes).map_err(|e| e.to_string())?;
            State::from_code(f.state).ok_or("the file has no state")?
        };
        let path = self.dir.join(file_name(st));
        let tmp = path.with_extension("pack.tmp");
        std::fs::write(&tmp, &raw).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.states.retain(|k| k.state != st);
        self.states.push(kept(st, &path)?);
        Ok(st)
    }

    /// Takes a state off the phone: its file (and any older-format copy) is deleted, and updates stop bringing it.
    /// Refused while an update or the phone's own refresh runs, since either would put the file back. A search still
    /// reading the file keeps its map until it's done.
    pub(crate) fn remove(&mut self, st: State) -> Result<(), String> {
        if crate::updates::running() || crate::backup::running() {
            return Err("An update is running: remove the state when it's done".into());
        }
        if !self.states.iter().any(|k| k.state == st) && !self.carried.contains(&st) {
            return Err(format!("{} isn't on the phone", st.usps()));
        }
        self.states.retain(|k| k.state != st);
        self.carried.retain(|c| *c != st);
        if self.last.as_ref().map(|l| l.state) == Some(st) {
            self.last = None;
        }
        if last_state(&self.files_dir) == Some(st) {
            let _ = std::fs::remove_file(self.files_dir.join("last_state"));
        }
        let path = self.dir.join(file_name(st));
        let mut gone = Vec::new();
        if path.exists() {
            gone.push(path);
        }
        gone.extend(older_files(&self.dir, st));
        for p in gone {
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        Ok(())
    }

    /// The states on the phone: count, then each one's code, refresh sequence, build time and size in bytes.
    pub fn states(&self) -> Vec<u8> {
        let mut o = Out::ok();
        o.u32(self.states.len() as u32);
        for k in &self.states {
            let f = k.file();
            o.text(k.state.usps()).i64(f.seq.to_native() as i64).i64(f.built_at.to_native()).i64(k.map.len() as i64);
        }
        o.finish()
    }

    /// A search (`Core.search`). The request:
    /// - the state (empty for the first on the phone);
    /// - the area: 0 then a pin's latitude and longitude, or 1 then shapes (count, then each one's points as count
    ///   and longitude, latitude pairs: the whole shapes `shape` gave), or 2 for the whole state;
    /// - the miles around it, the nearest stores to take instead (0 for none), 1 to show each product once, the most rows
    ///   to give, typed text;
    /// - the sort ("" for cheapest per gram);
    /// - the filters, any of the search's by name (`search::Filters`): a count, then each one's name and kind with its
    ///   value: 0 texts (count, then each), 1 a number, 2 yes, 3 numbers (count, then each), 4 whole numbers (count,
    ///   then each as a u32), 5 a text;
    /// - then, when the request goes on (older saved searches end before them): the drive minutes the area reaches
    ///   from it (0 for none) and 1 to get each store's drive minutes.
    ///
    /// The answer: offers, stores, the search's milliseconds and the area's square miles; the rows (count, then each
    /// one's name, brand, store, city, weight in grams, the size's label, price, the price that counts, its price per
    /// gram, miles, source, the product's offers and stores, then its item id, tier, store id, price before a sale, price
    /// after tax, typical price per gram nearby, trust (0 to 100), who can buy it, THC and its unit, stock (-1 when not
    /// said), the deal's reasons and the trust notes, each joined with "; ", and its store's drive minutes); the store
    /// pins (count, then each one's id, latitude, longitude, name, matches, colour as ARGB and label); the filter choices
    /// with their counts (count, then each list's name and its choices: value, count and label); then the search's
    /// warnings (count, then each).
    pub fn search(&mut self, request: &[u8]) -> Result<Vec<u8>, String> {
        let found = self.prepare(request, None)?.run()?;
        Ok(self.searched(found))
    }

    /// Keeps a search's result as the last one and gives its answer (`search`'s last step, under the lock).
    pub fn searched(&mut self, found: Found) -> Vec<u8> {
        let answer = answer(&found.result, found.ms, found.square_miles);
        // Kept for the next start (`open` reads this state in), written only when the state changes.
        if self.last.as_ref().map(|l| l.state) != Some(found.state) && last_state(&self.files_dir) != Some(found.state) {
            let _ = std::fs::write(self.files_dir.join("last_state"), found.state.usps());
        }
        self.last = Some(Last { state: found.state, result: found.result });
        answer
    }

    /// The state on the phone whose outline holds a spot (latitude, longitude), when one does: `Core.stateAt` asks
    /// this before it asks the network, since every search with a pin or a shape asks it first. Its file starts
    /// being read in (`Core.warm`, as soon as the map's area is set in it): a search is about to go there.
    pub(crate) fn state_holding(&self, request: &[u8]) -> Result<Option<State>, String> {
        let mut r = In::new(request);
        let (lat, lon) = (r.f64()?, r.f64()?);
        Ok(self.states.iter().find(|k| search::state_holds(k.file(), lon, lat)).map(|k| warm(Arc::clone(k)).state))
    }

    /// Reads a search request and gets it ready to run: its state's file, the query with the phone's settings (which
    /// price counts, deals you qualify for, your discounts) and the area's square miles. [`Prepared::run`] needs no
    /// [`Phone`], so the lock is let go while it asks the routing server.
    pub fn prepare(&self, request: &[u8], over: Option<(&str, usize, bool)>) -> Result<Prepared, String> {
        let mut r = In::new(request);
        let state = r.text()?;
        let mode = r.u8()?;
        let (area, shapes, at) = match mode {
            2 => (Value::Null, None, None),
            0 => {
                let (lat, lon) = (r.f64()?, r.f64()?);
                (serde_json::json!({ "type": "Point", "coordinates": [lon, lat] }), None, Some([lon, lat]))
            }
            _ => {
                let mut polys: Vec<Vec<[f64; 2]>> = Vec::new();
                for _ in 0..r.u32()? {
                    let n = r.u32()?;
                    polys.push((0..n).map(|_| Ok([r.f64()?, r.f64()?])).collect::<Result<_, String>>()?);
                }
                let pts: Vec<[f64; 2]> = polys.iter().flatten().copied().collect();
                let mid = (!pts.is_empty()).then(|| {
                    let n = pts.len() as f64;
                    [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n]
                });
                let coords: Vec<Vec<Vec<[f64; 2]>>> = polys.iter().map(|p| vec![p.clone()]).collect();
                (serde_json::json!({ "type": "MultiPolygon", "coordinates": coords }), Some(polys), mid)
            }
        };
        let kept = if !state.is_empty() {
            self.states.iter().find(|k| k.state.usps().eq_ignore_ascii_case(state)).ok_or_else(|| format!("{state} isn't downloaded"))?
        } else {
            // No state named: the one the spot is in (a search in Phoenix searches Arizona, not the first state kept).
            let inside = at.and_then(|[lon, lat]| self.states.iter().find(|k| search::state_holds(k.file(), lon, lat)));
            // The whole state with none named (a brand page): the last search's state.
            let last = self.last.as_ref().and_then(|l| self.states.iter().find(|k| k.state == l.state));
            inside.or(if mode == 2 { last } else { None }).or_else(|| self.states.first()).ok_or("No state is downloaded yet")?
        };
        let area = if mode == 2 {
            // The whole state (a price tracker of stores, a product or a brand): its outline.
            serde_json::json!({ "type": "MultiPolygon", "coordinates": outline_of(kept).polygons })
        } else {
            area
        };
        let whole = area["type"] == "MultiPolygon" && shapes.is_none();
        let (miles, nearest, group, limit, q) = (r.f64()?, r.u32()?, r.u8()?, r.u32()?, r.text()?);
        let sort = r.text()?;
        let mut filters = serde_json::Map::new();
        for _ in 0..r.u32()? {
            let name = r.text()?.to_owned();
            let value = match r.u8()? {
                0 => serde_json::json!((0..r.u32()?).map(|_| r.text().map(str::to_owned)).collect::<Result<Vec<_>, _>>()?),
                1 => serde_json::json!(r.f64()?),
                2 => serde_json::json!(true),
                3 => serde_json::json!((0..r.u32()?).map(|_| r.f64()).collect::<Result<Vec<_>, _>>()?),
                4 => serde_json::json!((0..r.u32()?).map(|_| r.u32()).collect::<Result<Vec<_>, _>>()?),
                _ => serde_json::json!(r.text()?),
            };
            filters.insert(name, value);
        }
        // Placeholder prices ($0.01 and the like) aren't offers: they'd top every "cheapest" list.
        filters.entry("minPrice").or_insert(serde_json::json!(1.0));
        let (minutes, drive) = if r.at_end() { (0.0, false) } else { (r.f64()?, r.u8()? == 1) };
        // Settings' "Show search step times" (a saved search from before it has none).
        let times = !r.at_end() && r.u8()? == 1;
        let settings = &self.profile.settings;
        let discounts: Vec<Value> = settings
            .discounts
            .iter()
            .map(|d| serde_json::json!({ "storeId": d.store_id, "brand": d.brand, "pct": d.pct }))
            .collect();
        // "size:desc": the column and its direction, as the Search screen's sort buttons send them.
        let (sort, sort_desc) = match sort.split_once(':') {
            Some((col, dir)) => (col, dir == "desc"),
            None => (sort, false),
        };
        let mut body = serde_json::json!({
            "sortDesc": sort_desc,
            "area": area,
            "travelMiles": if nearest > 0 { 0.0 } else { miles },
            "travelMinutes": (nearest == 0 && minutes > 0.0).then_some(minutes),
            "driveTimes": drive,
            "nearest": (nearest > 0).then_some(nearest),
            "group": group == 1,
            "limit": limit,
            "q": (!q.is_empty()).then_some(q),
            "sort": if sort.is_empty() { "price_per_g" } else { sort },
            "filters": filters,
            "priceBasis": settings.price_basis,
            "eligibility": settings.eligibility,
            "discounts": discounts,
            "lean": true,
            "times": times,
        });
        if let Some((sort, limit, group)) = over {
            body["sort"] = sort.into();
            body["limit"] = limit.into();
            body["group"] = group.into();
        }
        let query: search::Query = serde_json::from_value(body).map_err(|e| e.to_string())?;
        let square_miles = match &shapes {
            // A drive-time area's size isn't worked out.
            _ if minutes > 0.0 && nearest == 0 => f64::NAN,
            Some(polys) => polys.iter().map(|p| search::shape::square_miles(std::slice::from_ref(p))).sum(),
            None if whole => f64::NAN,
            None if miles > 0.0 && nearest == 0 => std::f64::consts::PI * miles * miles,
            None => f64::NAN,
        };
        // A state not read in yet (not the one searched last): start now, for this search's later pages and the next.
        Ok(Prepared { kept: warm(Arc::clone(kept)), query, square_miles })
    }
}

/// A search ready to run (`Phone::prepare`).
pub struct Prepared {
    kept: Arc<Kept>,
    query: search::Query,
    square_miles: f64,
}

/// A search's result (`Prepared::run`).
pub struct Found {
    pub(crate) state: State,
    pub(crate) result: search::Lean,
    ms: f64,
    square_miles: f64,
}

impl Prepared {
    /// Runs the search, asking the routing server for drive-time areas and drive minutes when it wants them.
    pub fn run(&self) -> Result<Found, String> {
        let started = Instant::now();
        let mut result = search::search_lean(self.kept.file(), &self.query, now_ms(), Some(&crate::roads::PhoneRoads)).map_err(|e| e.0)?;
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        mark_limits(&mut result.facets, self.kept.file(), self.query.filters.product_types.as_deref().unwrap_or(&[]));
        Ok(Found { state: self.kept.state, result, ms, square_miles: self.square_miles })
    }

    /// Every offer it matches (`search::matches`), with the file they're in.
    pub(crate) fn matches(&self) -> Result<(Arc<Kept>, Vec<search::Hit>), String> {
        let hits = search::matches(self.kept.file(), &self.query, now_ms(), Some(&crate::roads::PhoneRoads)).map_err(|e| e.0)?;
        Ok((Arc::clone(&self.kept), hits))
    }
}

/// The size choices over the state's purchase limit for the chosen type, labeled ("over the limit", or "over the
/// recreational limit" when medical buyers may buy more). Joseph: "the limits for concentrate to show up under my
/// sizes. Per state". Nothing is hidden: the sizes are shown and marked, as he chose for limits on 2026-10-17.
fn mark_limits(facets: &mut Value, f: &pack::ArchivedStateFile, types: &[String]) {
    let [ty] = types else { return };
    let Some(ty) = model::ProductType::from_text(ty) else { return };
    let st = model::State::from_code(f.state).map_or("", model::State::usps);
    let mut limits = trip::limits::limits_in(f);
    if limits.is_empty() {
        limits = trip::limits::LIMITS.iter().filter(|l| l.state == st).cloned().collect();
    }
    let cap = |l: &trip::limits::Limit| -> Option<f64> {
        use model::ProductType::*;
        match ty {
            Flower | PreRolls => l.flower_g,
            Concentrates | VapePens | Solventless | InfusedPreRolls => l.concentrate_g.or(l.flower_g),
            Edibles | Drinks => l.edible_net_g,
            _ => None,
        }
    };
    let caps: Vec<(model::License, f64)> = limits.iter().filter_map(|l| cap(l).map(|c| (l.license, c))).collect();
    if caps.is_empty() {
        return;
    }
    let Some(list) = facets["sizesG"].as_array_mut() else { return };
    for x in list {
        let Some(g) = x["value"].as_str().and_then(|v| v.parse::<f64>().ok()) else { continue };
        let over: Vec<model::License> = caps.iter().filter(|(_, c)| g > *c + 1e-9).map(|(l, _)| *l).collect();
        if over.is_empty() {
            continue;
        }
        x["label"] = if over.len() == caps.len() {
            serde_json::json!("over the limit")
        } else {
            serde_json::json!(format!("over the {} limit", over.iter().map(|l| l.text().to_lowercase()).collect::<Vec<_>>().join(" and ")))
        };
    }
}

/// A search's answer for the screen (see `Phone::search`).
fn answer(result: &search::Lean, took: f64, square_miles: f64) -> Vec<u8> {
    // A number that isn't one goes as NaN, the screen's "none" (the search's JSON has null for those).
    let num = |v: Option<f64>| v.filter(|x| x.is_finite()).unwrap_or(f64::NAN);
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_owned();
    let mut o = Out::ok();
    o.u32(result.offers as u32).u32(result.stores_matched as u32).f64(took).f64(square_miles).u32(result.rows.len() as u32);
    for it in &result.rows {
        o.text(&it.name).text(it.brand.as_deref().unwrap_or("")).text(&it.store_name).text(it.city.as_deref().unwrap_or(""));
        o.f64(num(it.weight_g)).text(it.label.as_deref().unwrap_or("")).f64(num(Some(it.price))).f64(num(Some(it.eff)));
        o.f64(num(it.eff_ppg)).f64(num(Some(it.miles))).text(it.source);
        o.u32(it.group_offers as u32).u32(it.group_stores as u32);
        o.i64(i64::try_from(it.id).unwrap_or(0)).u32(u32::from(it.tier)).u32(it.store_id);
        o.f64(num(it.original)).f64(num(Some(it.after_tax))).f64(num(it.typical_ppg)).f64(num(Some(it.confidence)));
        o.text(it.license.unwrap_or("")).f64(num(it.thc)).text(it.thc_unit.unwrap_or("")).i64(it.stock.map_or(-1, i64::from));
        // Notes about which sources list the store ("listed as ... (leafly)") stay off the phone (Joseph, 2026-11-07).
        let notes: Vec<&str> = it.notes.iter().map(String::as_str).filter(|n| !n.starts_with("listed as")).collect();
        o.text(&it.reasons.join("; ")).text(&notes.join("; ")).f64(num(it.drive_min));
        // Edibles, drinks and the like: the type, the package's THC in mg, and price per 100 mg (also typical nearby).
        o.text(it.product_type.unwrap_or("")).f64(num(it.thc_mg)).f64(num(it.eff_per100)).f64(num(it.typical_per100));
    }
    // Pins coloured by each store's cheapest matching price per gram, green to red (`priceColor`).
    let best_of = |x: &search::LeanStore| x.best_ppg.filter(|v| v.is_finite());
    let best: Vec<f64> = result.stores.iter().filter_map(best_of).collect();
    let (lo, hi) = (best.iter().copied().fold(f64::INFINITY, f64::min), best.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    let now = crate::screens::now_ms();
    o.u32(result.stores.len() as u32);
    for x in &result.stores {
        let matches = x.matches as u32;
        let ppg = best_of(x);
        let colour = if matches > 0 { price_colour(ppg, lo, hi) } else { GREY };
        let mut label = ppg.map_or(String::new(), |v| format!("${v:.2}/g"));
        // A store whose newest menu is over a week old fades on the map and says how old (its prices may be gone).
        let days = x.menu_fetched_ms.map(|t| (now - t) as f64 / 86_400_000.0);
        let colour = match days {
            Some(d) if d > 7.0 => {
                label = format!("{label}{}menu {d:.0} d old", if label.is_empty() { "" } else { " \u{b7} " });
                (colour & 0x00FF_FFFF) | 0x5500_0000
            }
            _ => colour,
        };
        o.u32(x.id);
        o.f64(num(Some(x.lat))).f64(num(Some(x.lon))).text(&x.name).u32(matches).u32(colour).text(&label);
    }
    let none = serde_json::Map::new();
    let facets = result.facets.as_object().unwrap_or(&none);
    o.u32(facets.len() as u32);
    for (name, list) in facets {
        let list = list.as_array().map_or(&[][..], Vec::as_slice);
        o.text(name).u32(list.len() as u32);
        for f in list {
            o.text(&text(&f["value"])).u32(f["count"].as_u64().unwrap_or(0) as u32).text(&text(&f["label"]));
        }
    }
    o.u32(result.warnings.len() as u32);
    for w in &result.warnings {
        o.text(w);
    }
    o.finish()
}

/// A pin with no price per gram.
const GREY: u32 = 0xFF9C_A3AF;

/// `priceColor`: green at the cheapest, amber in the middle, red at the dearest, as opaque ARGB.
pub fn price_colour(v: Option<f64>, min: f64, max: f64) -> u32 {
    let Some(v) = v.filter(|v| v.is_finite()) else { return GREY };
    let t = if max > min { ((v - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
    const STOPS: [[f64; 3]; 3] = [[21.0, 128.0, 61.0], [202.0, 138.0, 4.0], [185.0, 28.0, 28.0]];
    let (a, b, u) = if t < 0.5 { (STOPS[0], STOPS[1], t * 2.0) } else { (STOPS[1], STOPS[2], (t - 0.5) * 2.0) };
    let c = |i: usize| (a[i] + (b[i] - a[i]) * u).round() as u32;
    0xFF00_0000 | (c(0) << 16) | (c(1) << 8) | c(2)
}

/// A ring as an answer: square miles, then the points (count, then longitude, latitude pairs).
fn ring_answer(ring: &[[f64; 2]]) -> Vec<u8> {
    let mut o = Out::ok();
    o.f64(search::shape::square_miles(&[ring.to_vec()])).u32(ring.len() as u32);
    for p in ring {
        o.f64(p[0]).f64(p[1]);
    }
    o.finish()
}

/// `Core.shape`: a drawn outline (count, then longitude, latitude pairs) as one whole shape (`search::shape`).
pub fn shape(request: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = In::new(request);
    let line: Vec<[f64; 2]> = (0..r.u32()?).map(|_| Ok([r.f64()?, r.f64()?])).collect::<Result<_, String>>()?;
    let ring = search::shape::whole_shape(&line).ok_or("Draw a bigger area")?;
    Ok(ring_answer(&ring))
}

/// `Core.circle`: the circle a pin (latitude, longitude) and miles make, for the map.
pub fn circle(request: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = In::new(request);
    let (lat, lon, miles) = (r.f64()?, r.f64()?, r.f64()?);
    Ok(ring_answer(&search::shape::circle(lat, lon, miles, 96)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real state file when `POTHOLE_TEST_PACK` names one (such as Oklahoma's from `pothole-cli pack`): imported,
    /// opened again, and searched around Tulsa.
    #[test]
    fn import_and_search() {
        let Some(file) = std::env::var_os("POTHOLE_TEST_PACK") else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        let st = phone.import(Path::new(&file)).unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        assert_eq!(phone.states.len(), 1);
        let mut req = Out::default();
        req.text(st.usps()).u8(0).f64(36.154).f64(-95.9928).f64(25.0).u32(0).u8(1).u32(5).text("blue dream");
        req.text("").u32(1).text("productTypes").u8(0).u32(1).text("Flower");
        let answer = phone.search(&req.finish()).unwrap();
        let mut a = In::new(&answer);
        assert_eq!(a.u8().unwrap(), 0);
        let (offers, stores, ms, _sq, rows) = (a.u32().unwrap(), a.u32().unwrap(), a.f64().unwrap(), a.f64().unwrap(), a.u32().unwrap());
        eprintln!("{offers} offers at {stores} stores in {ms:.1} ms, {rows} rows; first: {}", a.text().unwrap());
        assert!(rows > 0 && rows <= 5);
    }

    /// A state taken off the phone (Settings, Remove a state): its file is gone, the phone has no states, a search
    /// there says so, and opening again finds none.
    #[test]
    fn remove_a_state() {
        let Some(file) = std::env::var_os("POTHOLE_TEST_PACK") else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        let st = phone.import(Path::new(&file)).unwrap();
        let path = dir.path().join("states").join(file_name(st));
        assert!(path.exists());
        phone.remove(st).unwrap();
        assert!(!path.exists());
        assert!(phone.states.is_empty());
        assert!(phone.remove(st).is_err());
        let mut req = Out::default();
        req.text("").u8(0).f64(36.154).f64(-95.9928).f64(25.0).u32(0).u8(0).u32(5).text("").text("").u32(0);
        assert!(phone.search(&req.finish()).is_err());
        assert!(Phone::open(dir.path()).unwrap().states.is_empty());
    }

    /// Every screen's call on a real state file (`POTHOLE_TEST_PACK`): the product page, the deals list, the Reports
    /// screen, the cart, a saved search with an alert, and a finished trip.
    #[test]
    fn screens_on_a_real_file() {
        let Some(file) = std::env::var_os("POTHOLE_TEST_PACK") else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        phone.import(Path::new(&file)).unwrap();
        let mut req = Out::default();
        req.text("").u8(0).f64(36.154).f64(-95.9928).f64(25.0).u32(0).u8(0).u32(20).text("blue dream").text("").u32(0);
        let req = req.finish();
        let a_bytes = phone.search(&req).unwrap();
        let mut a = In::new(&a_bytes).skip_ok();
        let (offers, _, _, _, rows) = (a.u32().unwrap(), a.u32().unwrap(), a.f64().unwrap(), a.f64().unwrap(), a.u32().unwrap());
        assert!(rows > 0);
        for _ in 0..4 {
            a.text().unwrap();
        }
        a.f64().unwrap();
        a.text().unwrap();
        for _ in 0..4 {
            a.f64().unwrap();
        }
        a.text().unwrap();
        a.u32().unwrap();
        a.u32().unwrap();
        let (item, tier) = (a.i64().unwrap(), a.u32().unwrap());

        let p_bytes = phone.product(&Out::default().i64(item).finish()).unwrap();
        let mut p = In::new(&p_bytes).skip_ok();
        let name = p.text().unwrap().to_owned();
        for _ in 0..10 {
            p.text().unwrap();
        }
        let (_cheapest, _closest) = (p.u32().unwrap(), p.u32().unwrap());
        let same = p.u32().unwrap();
        eprintln!("{offers} offers; product {name}: {same} offers of it");
        assert!(same >= 1);

        let d_bytes = phone.deals(&Out::default().text("").u32(0).u8(0).finish()).unwrap();
        let mut d = In::new(&d_bytes).skip_ok();
        eprintln!("deals: {} at {} stores", d.u32().unwrap(), d.u32().unwrap());
        let r_bytes = phone.reports(&Out::default().u8(0).finish()).unwrap();
        let mut r = In::new(&r_bytes).skip_ok();
        assert_eq!(r.text().unwrap(), "OK");

        let cart = phone.profile_op(&Out::default().u8(3).i64(item).u32(tier).finish()).unwrap();
        let mut c = In::new(&cart).skip_ok();
        assert_eq!(c.u32().unwrap(), 1, "one store in the cart");
        let mut save = Out::default();
        save.u8(8).text("Blue dream near Tulsa").u32(req.len() as u32);
        for b in &req {
            save.u8(*b);
        }
        save.text("new_low").f64(0.0);
        phone.profile_op(&save.finish()).unwrap();
        // The first check sets the best; nothing new yet.
        let n_bytes = phone.profile_op(&[12]).unwrap();
        let mut n = In::new(&n_bytes).skip_ok();
        assert_eq!(n.u32().unwrap(), 0);
        let t_bytes = phone.profile_op(&[15]).unwrap();
        let mut t = In::new(&t_bytes).skip_ok();
        assert_eq!(t.u32().unwrap(), 1, "one trip");
        // The profile was written and reads back.
        assert_eq!(crate::profile::Profile::load(dir.path()).trips.len(), 1);
    }

    /// Milestone 11 on a real state file (`POTHOLE_TEST_PACK`), asking the routing servers (`POTHOLE_LIVE`): a 20-minute
    /// drive-time search from Miami, OK sorted by drive time, then a cart at two of its stores with its bill and route.
    #[test]
    fn drive_and_trip_on_a_real_file() {
        let (Some(file), Some(_)) = (std::env::var_os("POTHOLE_TEST_PACK"), std::env::var_os("POTHOLE_LIVE")) else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        phone.import(Path::new(&file)).unwrap();
        let mut req = Out::default();
        req.text("").u8(0).f64(36.8745).f64(-94.8775).f64(0.0).u32(0).u8(0).u32(2000).text("").text("drive").u32(0);
        req.f64(20.0).u8(1);
        let result = phone.prepare(&req.finish(), None).unwrap().run().unwrap().result.json();
        let items = result["items"].as_array().unwrap();
        let stores = result["stores"].as_array().unwrap();
        eprintln!("{} offers at {} stores; warnings {}", result["total"]["offers"], stores.len(), result["warnings"]);
        assert!(!stores.is_empty() && result["warnings"].as_array().unwrap().is_empty());
        let mins: Vec<f64> = items.iter().filter_map(|i| i["driveMin"].as_f64()).collect();
        assert_eq!(mins.len(), items.len(), "every row has its drive minutes");
        assert!(mins.windows(2).all(|w| w[0] <= w[1]), "sorted by drive time");
        assert!(mins.iter().all(|m| *m <= 25.0), "inside the 20-minute area, give or take the area's smoothing");
        let mut req = Out::default();
        req.text("").u8(0).f64(36.8745).f64(-94.8775).f64(0.0).u32(0).u8(0).u32(2000).text("").text("drive").u32(0);
        req.f64(20.0).u8(1);
        phone.search(&req.finish()).unwrap();

        // One item at each of the two nearest stores by road.
        let mut picked: Vec<(i64, u32, u64)> = Vec::new();
        for i in items {
            let store = i["storeId"].as_u64().unwrap();
            if !picked.iter().any(|p| p.2 == store) {
                picked.push((i["id"].as_i64().unwrap(), i["tier"].as_u64().unwrap() as u32, store));
            }
            if picked.len() == 2 {
                break;
            }
        }
        for (id, tier, _) in &picked {
            phone.profile_op(&Out::default().u8(3).i64(*id).u32(*tier).finish()).unwrap();
        }
        let bill = phone.cart_bill();
        eprintln!("bill: subtotal {} tax {} total {} at {} stores", bill.subtotal, bill.tax, bill.total, bill.stores.len());
        for s in &bill.stores {
            let row = items.iter().find(|i| i["storeId"].as_u64() == Some(u64::from(s.store_id))).unwrap();
            eprintln!("  {}: tax {} rate {:?} included {}; the search's after tax {} for {}", s.store_name, s.tax, s.tax_rate, s.tax_included, row["afterTax"], row["effPrice"]);
            // The bill's tax agrees with the search's after-tax price.
            assert_eq!(s.tax_included, row["taxIncluded"].as_bool().unwrap());
        }
        assert_eq!(bill.stores.len(), picked.len());
        assert!(bill.stores.iter().all(|s| !s.tax_unknown), "Oklahoma's file has its tax rates");
        let t = phone.trip(&Out::default().f64(f64::NAN).f64(f64::NAN).u32(15).i64(0).u8(0).finish()).unwrap();
        let mut a = In::new(&t).skip_ok();
        let (min, miles, fits, leave, leaves) = (a.f64().unwrap(), a.f64().unwrap(), a.u8().unwrap(), a.text().unwrap().to_owned(), a.u8().unwrap());
        let problems: Vec<String> = (0..a.u32().unwrap()).map(|_| a.text().unwrap().to_owned()).collect();
        let n = a.u32().unwrap();
        eprintln!("{min} min, {miles} mi, fits {fits}: {leave}; leaves the state {leaves}; {problems:?}");
        assert_eq!(n as usize, picked.len());
        for _ in 0..n {
            let (id, name, city) = (a.u32().unwrap(), a.text().unwrap().to_owned(), a.text().unwrap().to_owned());
            let (_lat, _lon, times) = (a.f64().unwrap(), a.f64().unwrap(), a.text().unwrap().to_owned());
            a.text().unwrap();
            eprintln!("  {id} {name}, {city}: {times}");
        }
        let whole = a.text().unwrap().to_owned();
        assert!(whole.starts_with("https://www.google.com/maps/dir/?api=1&origin="));
        // The split links: one for a trip this short, the same as the whole link, for the app and the browser.
        for _ in 0..2 {
            let parts: Vec<String> = (0..a.u32().unwrap()).map(|_| a.text().unwrap().to_owned()).collect();
            assert!(!parts.is_empty() && parts[0].starts_with("https://www.google.com/maps/dir/?api=1&origin="));
            if picked.len() <= 4 {
                assert_eq!(parts, [whole.clone()]);
            }
        }
        assert_eq!(phone.cart_stores().len(), picked.len(), "the planned order is kept");
    }

    #[test]
    fn pin_colours() {
        assert_eq!(price_colour(Some(5.0), 5.0, 10.0), 0xFF15_803D);
        assert_eq!(price_colour(Some(10.0), 5.0, 10.0), 0xFFB9_1C1C);
        assert_eq!(price_colour(None, 5.0, 10.0), GREY);
        let mut req = Out::default();
        req.u32(4).f64(0.0).f64(0.0).f64(0.1).f64(0.1).f64(0.1).f64(0.0).f64(0.0).f64(0.1);
        let a = shape(&req.finish()).unwrap();
        let mut a = In::new(&a);
        assert_eq!(a.u8().unwrap(), 0);
        assert!(a.f64().unwrap() > 0.0);
    }
}
