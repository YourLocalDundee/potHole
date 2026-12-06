//! The phone's own refresh, for when minime can't be reached (PLAN-REWRITE.md "Updating states on the phone": "the same
//! button and timer then run the phone's own Rust fetcher as a backup"). Joseph, 2026-10-26: the whole state, so any
//! radius has everything, deals too, with the phone's data brought up to date by itself.
//!
//! Each state on the phone gets its own store (`backup/<ST>/`, LMDB as on minime): loaded from the state file
//! (`store::unpack`), refreshed from every source `fetcherd` uses (Weedmaps, Dutchie, Jane, Leafly, store websites, the
//! license list) for the whole state, the data checks run again, and packed into a new state file with the code `packd`
//! uses, which takes the old one's place as an update does.
//!
//! Joseph, 2026-10-26, for big states: by default the area around the phone in the state it's in ("50 mile radius default state
//! they're in", then "Make the default 25 miles radius instead"); 0 miles for the whole state. Stores outside the area keep what the file had.
//!
//! Android stops a background job after about ten minutes, so a refresh runs in slices: each `Core.backup` call works
//! until its time is up and keeps its place in `progress.json`; the next one goes on, skipping the stores a source
//! already finished (`skip_got_within_hours`, as `fetcherd` resumes). Once the new file is in, the store is deleted
//! (Oklahoma's is about 0.45 GB); the next refresh loads it from the file again (seconds).

/// The area the phone refreshes when nothing says otherwise.
pub const DEFAULT_MILES: f64 = 25.0;

use crate::phone::{file_name, Kept, Phone};
use crate::wire::{In, Out};
use model::{Source, State, Time};
use store::View;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The sources, in the order `fetcherd`'s schedule runs them.
const SOURCES: [Source; 6] = [Source::Weedmaps, Source::Dutchie, Source::Jane, Source::Leafly, Source::Website, Source::Registry];

/// LMDB's reserved map: it costs nothing until used (Oklahoma's store is about 0.45 GB).
/// (A 32-bit phone can't map that much; `backup_ask` turns those away.)
const MAP_BYTES: usize = (16u64 << 30) as usize;

static RUNNING: AtomicBool = AtomicBool::new(false);
static PROGRESS: Mutex<String> = Mutex::new(String::new());

fn progress(text: impl Into<String>) {
    *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
}

/// Whether the phone's own refresh is running now (a state can't be removed meanwhile: it would put it back).
pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// What the running refresh is doing ("" when none runs).
pub fn progress_text() -> String {
    if RUNNING.load(Ordering::Relaxed) { PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { String::new() }
}

fn now() -> Time {
    Time(crate::screens::now_ms())
}

/// Where a state's refresh is (`backup/<ST>/progress.json`).
#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(default)]
struct Progress {
    /// The state file the store holds: its sequence and build time.
    from: (u64, i64),
    /// When this round of refreshes started (ms); 0 for none running.
    started_at: i64,
    /// The sources finished this round.
    done: Vec<String>,
    /// What each source said, for the screen.
    notes: Vec<String>,
}

/// A refresh to run (`Phone::backup_ask`): owned, so it runs with no lock held.
pub struct BackupAsk {
    root: PathBuf,
    states_dir: PathBuf,
    files: Vec<Arc<Kept>>,
    budget: Duration,
    /// The sources to run (`SOURCES`; tests run fewer).
    sources: Vec<Source>,
    /// The middle of the area and its miles; None for every state on the phone, whole.
    area: Option<(f64, f64, f64)>,
    _running: Running,
}

struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Relaxed);
        progress("");
    }
}

/// One state's slice.
pub struct Step {
    state: State,
    /// The new file, checked, ready to swap in; once every source is done.
    file: Option<PathBuf>,
    /// The sources done, of how many.
    done: usize,
    total: usize,
    note: String,
}

impl Phone {
    /// `Core.backup`'s first step, under the lock. The request: the seconds this slice may take (0 for no limit); then,
    /// when it goes on, the area's middle (latitude, longitude; NaN for the last search's) and miles (0 for the whole of
    /// every state on the phone; NaN for the miles set, 25 unless changed).
    pub fn backup_ask(&self, request: &[u8]) -> Result<BackupAsk, String> {
        if !cfg!(target_pointer_width = "64") {
            return Err("Refreshing from the sources needs a 64-bit phone".into());
        }
        let mut r = In::new(request);
        let secs = r.u32()?;
        let (lat, lon, miles) = if r.at_end() { (f64::NAN, f64::NAN, f64::NAN) } else { (r.f64()?, r.f64()?, r.f64()?) };
        let miles = if miles.is_nan() { self.profile.updates.backup_miles.unwrap_or(DEFAULT_MILES) } else { miles };
        let (lat, lon) = if lat.is_nan() || lon.is_nan() { self.centre().unwrap_or((f64::NAN, f64::NAN)) } else { (lat, lon) };
        // With no place known, the whole state.
        let area = (miles > 0.0 && !lat.is_nan()).then_some((lat, lon, miles));
        if self.kept().is_empty() {
            return Err("No state is downloaded yet".into());
        }
        if RUNNING.swap(true, Ordering::Relaxed) {
            return Err("A refresh from the sources is already running".into());
        }
        let budget = if secs == 0 { Duration::from_secs(u64::MAX / 4) } else { Duration::from_secs(u64::from(secs)) };
        Ok(BackupAsk {
            root: self.files_dir().join("backup"), states_dir: self.dir.clone(), files: self.kept().to_vec(), budget, sources: SOURCES.to_vec(),
            area, _running: Running,
        })
    }

    /// `Core.backup`'s last step, under the lock: swaps in the files that are done. The answer: each state (count, then
    /// its code, 1 when its new file is in, the sources done and how many there are, and what happened), then 1 when
    /// any state still has sources to go (call again).
    pub fn backup_done(&mut self, steps: Vec<Step>) -> Result<(Vec<u8>, bool), String> {
        let mut o = Out::ok();
        let mut changed = false;
        let mut more = false;
        o.u32(steps.len() as u32);
        for s in steps {
            let mut swapped = false;
            let mut note = s.note;
            if let Some(path) = &s.file {
                match self.swap_in(s.state, path) {
                    Ok(()) => swapped = true,
                    Err(e) => {
                        let _ = std::fs::remove_file(path);
                        note = format!("couldn't keep the new file: {e}");
                    }
                }
            }
            changed |= swapped;
            more |= s.file.is_none() && s.done < s.total;
            o.text(s.state.usps()).u8(u8::from(swapped)).u32(s.done as u32).u32(s.total as u32).text(&note);
        }
        o.u8(u8::from(more));
        Ok((o.finish(), changed))
    }

    /// `Core.backup` in one go (tests; the phone's call lets go of the lock while it runs).
    pub fn backup(&mut self, request: &[u8]) -> Result<Vec<u8>, String> {
        let steps = self.backup_ask(request)?.run();
        Ok(self.backup_done(steps)?.0)
    }
}

impl BackupAsk {
    /// Runs each state's refresh until the slice's time is up.
    pub fn run(self) -> Vec<Step> {
        let deadline = Instant::now() + self.budget.min(Duration::from_secs(365 * 86_400));
        self.files
            .iter()
            .filter(|k| match self.area {
                // The state the area's middle is in; the others on the phone keep their files.
                Some((lat, lon, _)) => k.file().outline.iter().any(|poly| {
                    let rings: Vec<Vec<[f64; 2]>> = poly.iter().map(|r| r.iter().map(|x| [x[0].to_native(), x[1].to_native()]).collect()).collect();
                    search::in_shape(lon, lat, &rings)
                }),
                None => true,
            })
            .map(|k| {
                let st = k.state;
                match self.one(k, deadline) {
                    Ok(step) => step,
                    Err(e) => Step { state: st, file: None, done: 0, total: self.sources.len(), note: e },
                }
            })
            .collect()
    }

    fn one(&self, kept: &Kept, deadline: Instant) -> Result<Step, String> {
        let st = kept.state;
        let f = kept.file();
        let dir = self.root.join(st.usps());
        let progress_path = dir.join("progress.json");
        let file_id = (f.seq.to_native(), f.built_at.to_native());
        let mut p: Progress = std::fs::read(&progress_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let e = |e: store::Error| e.to_string();
        // A newer file from minime (or none loaded yet): the store starts again from it.
        if p.from != file_id {
            progress(format!("{st}: loading the state file"));
            let _ = std::fs::remove_dir_all(&dir);
            let store = store::Store::open(&dir, MAP_BYTES).map_err(e)?;
            let mut w = store.write().map_err(e)?;
            store::unpack::load(&mut w, f).map_err(e)?;
            w.commit().map_err(e)?;
            p = Progress { from: file_id, ..Default::default() };
        }
        if p.started_at == 0 {
            p.started_at = now().0;
            p.done.clear();
            p.notes.clear();
        }
        let save = |p: &Progress| std::fs::write(&progress_path, serde_json::to_vec(p).unwrap_or_default()).map_err(|e| e.to_string());
        save(&p)?;
        let store = store::Store::open(&dir, MAP_BYTES).map_err(e)?;
        let net = crate::place::net()?;
        let outline = store.read().map_err(e)?.outline(st).map_err(e)?.ok_or("the state's outline isn't in its file")?;
        let (s, w, n, ea) = outline.bounds().ok_or("the state's outline is empty")?;
        // The area around the phone (inside the state's box), or the whole state.
        let (s, w, n, ea) = match self.area {
            Some((lat, lon, miles)) => {
                let dlat = miles / 69.0;
                let dlon = miles / (69.0 * lat.to_radians().cos().max(0.1));
                (s.max(lat - dlat), w.max(lon - dlon), n.min(lat + dlat), ea.min(lon + dlon))
            }
            None => (s, w, n, ea),
        };
        let bbox = || sources::Bbox { min_lat: s, min_lon: w, max_lat: n, max_lon: ea };
        for (i, source) in self.sources.iter().enumerate() {
            if p.done.iter().any(|d| d == source.text()) {
                continue;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(Step { state: st, file: None, done: p.done.len(), total: self.sources.len(), note: format!("{} of {} sources done; going on next time", p.done.len(), self.sources.len()) });
            }
            progress(format!("{st}: {} ({} of {})", store::save::source_name(*source), i + 1, self.sources.len()));
            // Stores this round already finished are skipped, so a slice cut short goes on where it stopped.
            let skip = Some(((now().0 - p.started_at) as f64 / 3_600_000.0).max(0.01));
            let args = store::run::Args { bbox: bbox(), in_state: Some(st), no_menus: false, skip_got_within_hours: skip, stable_skip: false, known_area: true, spread_minutes: 0.0 };
            let run = async {
                match source {
                    Source::Weedmaps => store::run::weedmaps(net, &store, &args).await,
                    Source::Dutchie => store::run::dutchie(net, &store, &args).await,
                    Source::Jane => store::run::jane(net, &store, &args).await,
                    Source::Leafly => {
                        let la = store::run::LeaflyArgs {
                            state: Some(store::run::leafly_slug(st)), towns: vec![], bbox: None, in_state: Some(st), no_menus: false,
                            skip_got_within_hours: skip, stable_skip: false, known_area: true, inside_box: self.area.is_some(),
                        };
                        store::run::leafly(net, &store, &la).await
                    }
                    Source::Registry => store::run::registry(net, &store, st, true).await,
                    _ => store::run::websites(net, &store, &args).await,
                }
            };
            // The timer is made inside the runtime it runs on.
            match crate::roads::block_on(async { tokio::time::timeout(left, run).await })? {
                Err(_) => {
                    save(&p)?;
                    return Ok(Step { state: st, file: None, done: p.done.len(), total: self.sources.len(), note: format!("{} of {} sources done; going on next time", p.done.len(), self.sources.len()) });
                }
                Ok(result) => {
                    let note = match result {
                        Ok(sum) => format!("{}: {} stores, {} items ({})", store::save::source_name(*source), sum.stores_total, sum.items, sum.status()),
                        Err(err) => format!("{}: {err}", store::save::source_name(*source)),
                    };
                    p.notes.push(note);
                    p.done.push(source.text().to_owned());
                    save(&p)?;
                }
            }
        }
        // Every source done: the data checks, then the new file.
        progress(format!("{st}: checking the data and packing the new file"));
        let at = now();
        {
            let mut w = store.write().map_err(e)?;
            store::flags::flag_pins_outside_state(&mut w).map_err(e)?;
            store::flags::flag_prices(&mut w, &[st], at).map_err(e)?;
            store::unpack::drop_restored(&mut w, st).map_err(e)?;
            w.commit().map_err(e)?;
        }
        let mut new = store::packing::build(&store.read().map_err(e)?, st, f.seq.to_native(), at, Some(f)).map_err(e)?;
        store::unpack::keep_us_reports(&mut new, f);
        let bytes = pack::write(&new).map_err(|e| e.to_string())?;
        drop(new);
        let path = self.states_dir.join(format!("{}.new", file_name(st)));
        std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        drop(bytes);
        {
            let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
            // Safety: the app's own file, written above and not changed while it's checked.
            let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| e.to_string())?;
            pack::open(&map).map_err(|e| e.to_string())?;
        }
        let note = p.notes.join("; ");
        // The store is done with: the next refresh loads the new file again, rather than keep half a gigabyte.
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(Step { state: st, file: Some(path), done: self.sources.len(), total: self.sources.len(), note })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The phone's own refresh on a real state file (`POTHOLE_TEST_PACK`) against the real sources (`POTHOLE_LIVE`),
    /// with Jane only (5 Oklahoma stores) so it takes a minute: a slice with no time left keeps its place; the next
    /// one loads the file into the store, refreshes, packs and swaps the new file in; its Jane listings are fresh, the
    /// restored ones gone, and it searches as before with every other store kept.
    #[test]
    fn refresh_from_the_sources() {
        let (Some(file), Some(_)) = (std::env::var_os("POTHOLE_TEST_PACK"), std::env::var_os("POTHOLE_LIVE")) else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        phone.import(Path::new(&file)).unwrap();
        let before = phone.files().next().map(|f| (f.stores.id.len(), f.items.id.len(), f.built_at.to_native())).unwrap();

        let mut ask = phone.backup_ask(&Out::default().u32(0).finish()).unwrap();
        ask.sources = vec![Source::Jane];
        ask.budget = Duration::ZERO;
        let steps = ask.run();
        let (a, changed) = phone.backup_done(steps).unwrap();
        let mut r = In::new(&a).skip_ok();
        r.u32().unwrap();
        let (code, swapped, done, total, note) = (r.text().unwrap().to_owned(), r.u8().unwrap(), r.u32().unwrap(), r.u32().unwrap(), r.text().unwrap().to_owned());
        eprintln!("slice 1: {code} swapped {swapped} {done}/{total}: {note}");
        assert!(!changed && done == 0 && r.u8().unwrap() == 1, "nothing done, more to go");

        let t = Instant::now();
        let mut ask = phone.backup_ask(&Out::default().u32(0).finish()).unwrap();
        ask.sources = vec![Source::Jane];
        let steps = ask.run();
        let (a, changed) = phone.backup_done(steps).unwrap();
        let mut r = In::new(&a).skip_ok();
        r.u32().unwrap();
        let (_, swapped, done, total, note) = (r.text().unwrap().to_owned(), r.u8().unwrap(), r.u32().unwrap(), r.u32().unwrap(), r.text().unwrap().to_owned());
        eprintln!("slice 2 in {:.1} s: swapped {swapped} {done}/{total}: {note}", t.elapsed().as_secs_f64());
        assert!(changed && swapped == 1 && r.u8().unwrap() == 0);

        let f = phone.files().next().unwrap();
        let after = (f.stores.id.len(), f.items.id.len(), f.built_at.to_native());
        eprintln!("stores {} -> {}, items {} -> {}", before.0, after.0, before.1, after.1);
        assert!(after.2 > before.2, "a newer file");
        assert!(after.0 >= before.0, "every store kept");
        assert!(after.0 <= before.0 + 1, "fresh listings found their stores, not new ones");
        let jane = Source::Jane.code();
        let fresh = f.listings.iter().filter(|l| l.source == jane && l.menu_fetched_at.to_native() > before.2).count();
        eprintln!("{fresh} Jane listings fetched now");
        assert!(fresh > 0, "Jane's listings are fresh");
        let made = (f.seq.to_native(), f.built_at.to_native());
        let mut req = Out::default();
        req.text("").u8(0).f64(36.154).f64(-95.9928).f64(25.0).u32(0).u8(0).u32(5).text("").text("").u32(0);
        let a = phone.search(&req.finish()).unwrap();
        let mut s = In::new(&a).skip_ok();
        let (offers, stores) = (s.u32().unwrap(), s.u32().unwrap());
        eprintln!("Tulsa 25 mi now: {offers} offers at {stores} stores");
        assert!(offers > 50_000 && stores > 100);
        // The store is deleted once the file is in.
        let _ = made;
        assert!(!dir.path().join("backup/OK").exists());
    }

    /// The whole refresh, every source for all of Oklahoma (`POTHOLE_BACKUP_ALL`, with the two above): how long a phone
    /// would take, in slices of ten minutes as the job runs them.
    #[test]
    fn whole_state() {
        let (Some(file), Some(_)) = (std::env::var_os("POTHOLE_TEST_PACK"), std::env::var_os("POTHOLE_BACKUP_ALL")) else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        phone.import(Path::new(&file)).unwrap();
        let before = phone.files().next().map(|f| (f.stores.id.len(), f.items.id.len(), f.deals.len())).unwrap();
        let t = Instant::now();
        for slice in 1.. {
            let steps = phone.backup_ask(&Out::default().u32(600).finish()).unwrap().run();
            let (a, _) = phone.backup_done(steps).unwrap();
            let mut r = In::new(&a).skip_ok();
            r.u32().unwrap();
            let (_, swapped, done, total, note) = (r.text().unwrap().to_owned(), r.u8().unwrap(), r.u32().unwrap(), r.u32().unwrap(), r.text().unwrap().to_owned());
            eprintln!("slice {slice} at {:.0} min: {done}/{total} swapped {swapped}: {note}", t.elapsed().as_secs_f64() / 60.0);
            if r.u8().unwrap() == 0 {
                break;
            }
        }
        let f = phone.files().next().unwrap();
        eprintln!("stores {} -> {}, items {} -> {}, deals {} -> {}", before.0, f.stores.id.len(), before.1, f.items.id.len(), before.2, f.deals.len());
    }
}
