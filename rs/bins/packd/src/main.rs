//! minime service: each state's file once its refreshes finish, and the deltas phones catch up with (PLAN-REWRITE.md
//! "State file format"). Caddy serves the folder as plain files.
//!
//! Settings from the environment:
//! - `POTHOLE_LMDB`: the store's folder (default /data/lmdb).
//! - `POTHOLE_STATES_DIR`: where the files go (default /data/states).
//! - `POTHOLE_STATES`: only these states (comma-separated); every state with stores when unset.
//! - `POTHOLE_PACK_WORKERS`: zstd threads per file (default 2).
//! - `POTHOLE_DELTAS`: how many older files each new one gets a delta from (default 2: older phones take the full file; 6 until 2026-11-18, most of California's 12 minutes).
//! - `POTHOLE_DELTA_LEVEL`: the zstd level of the deltas (default 19, as the full files). Changing these needs only
//!   packd recreated, which doesn't stop fetcherd's refreshes.
//! - `POTHOLE_OLD_DELTAS`: how many files before those also get a delta (default 10), made at
//!   `POTHOLE_OLD_DELTA_LEVEL` (default 9) once the new file is out, so a phone that slept through a few files still
//!   takes a small download. On Oklahoma (158 MB) a level 9 delta is 1.37 MB in 0.8 s against 0.75 MB in 18 s at 19,
//!   and the full file is 20 MB.
//!
//! The folder:
//! - `<ST>/full-<seq>.pack.zst`: the whole state at sequence `seq`.
//! - `<ST>/delta-<from>-<seq>.zst`: from the file at `from` to the one at `seq`, for each of the last `POTHOLE_DELTAS`
//!   and `POTHOLE_OLD_DELTAS` files (`pack::unpack_into`, or `zstd -d --long=31 --patch-from=<the file at from>`). A
//!   phone further behind takes the full file.
//! - `index.json`: each state's newest sequence, its files, their sizes and SHA-256 hashes. It's written last, and
//!   every file goes to a temporary name first, so a phone never sees a half-built one. It's written once with the
//!   new file and its first deltas, and again when the older files' deltas are made.
//!
//! A state's new prices go out twice. First fast: the file and the deltas from the last `POTHOLE_DELTAS` files at a
//! light zstd level (`POTHOLE_FAST_LEVEL`, default 6), as `fast-<seq>.pack.zst` and `fast-delta-<from>-<seq>.zst`,
//! with the index written at once: seconds after the file is built, where level 19 took a minute for Oklahoma and
//! over three for Michigan. Then, on a second thread, the level 19 files and the older files' deltas under the names
//! above, and the index again. The fast files stay until the state's next file, for a phone that read the first index.
//!
//! A refresh that changed nothing makes no new file (`pack::same_but_header`): each new file moves every phone on a
//! number and has it write the whole state again, and 2 of 15 files on 2026-11-19 differed from the one before only in
//! their number and time.

use model::State;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use store::{Store, View};

/// How often packd looks for finished refreshes. Until 2026-11-19 a state also waited 30 min after its last file and
/// for its other running areas (up to 2 h); Joseph wanted new prices on phones as fast as possible, so a state is
/// packed as soon as any of its areas finishes.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// The zstd level of the full files.
const LEVEL: i32 = 19;
/// The full files' long-distance window: 2^26 = 64 MB. On Oklahoma's 145 MB file (2026-11-07, zstd 1.5.7 at 19) it
/// took the download from 18.56 MB to 17.64 MB (5% less) at the same time; 128 MB gave the same, 32 MB 18.07 MB. It
/// stays under the 2^27 window a zstd decoder takes by default, so phones and `zstd -d` read it with no setting.
const FULL_WINDOW_LOG: u32 = 26;

fn env_number<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// The older files each new one gets a delta from (`POTHOLE_DELTAS`).
fn kept() -> usize {
    static K: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *K.get_or_init(|| env_number("POTHOLE_DELTAS", 2usize).clamp(1, 48))
}

/// The deltas' zstd level (`POTHOLE_DELTA_LEVEL`).
fn delta_level() -> i32 {
    static L: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *L.get_or_init(|| env_number("POTHOLE_DELTA_LEVEL", LEVEL).clamp(1, 22))
}

/// The files before the last `POTHOLE_DELTAS` that also get a delta, a lighter one (`POTHOLE_OLD_DELTAS`).
fn old_kept() -> usize {
    static K: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *K.get_or_init(|| env_number("POTHOLE_OLD_DELTAS", 10usize).min(48))
}

/// Those deltas' zstd level (`POTHOLE_OLD_DELTA_LEVEL`).
fn old_delta_level() -> i32 {
    static L: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *L.get_or_init(|| env_number("POTHOLE_OLD_DELTA_LEVEL", 9).clamp(1, 22))
}

/// The level a state's new file and its first deltas go out at (`POTHOLE_FAST_LEVEL`), before the level 19 ones.
fn fast_level() -> i32 {
    static L: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *L.get_or_init(|| env_number("POTHOLE_FAST_LEVEL", 6).clamp(1, 19))
}

/// What packing a state came to.
enum Packed {
    /// A new file, out at the fast level (`finish_state` makes the level 19 files after).
    New(Entry),
    /// The refresh changed nothing: no new file.
    Same,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Index {
    format: u32,
    states: BTreeMap<String, Entry>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Entry {
    seq: u64,
    built_at: String,
    /// The latest finished refresh of the state's areas this file holds (ms).
    refreshed_at: i64,
    full: FileRef,
    /// The file once decompressed or rebuilt from a delta, which the phone checks.
    pack_bytes: u64,
    pack_sha256: String,
    deltas: Vec<Delta>,
    /// Older sequences whose full files are still here, newest first: the next file's deltas start from them.
    kept: Vec<u64>,
    /// Files no longer offered but kept until the state's next file: the fast ones the first index named.
    #[serde(default)]
    spare: Vec<String>,
}

impl Entry {
    /// Still the fast files: `finish_state` hasn't made the level 19 ones.
    fn is_fast(&self) -> bool {
        self.full.file.rsplit('/').next().is_some_and(|name| name.starts_with("fast-"))
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct FileRef {
    file: String,
    bytes: u64,
    sha256: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Delta {
    from: u64,
    file: String,
    bytes: u64,
    sha256: String,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn sha256(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn main() {
    let dir = std::env::var("POTHOLE_LMDB").unwrap_or_else(|_| "/data/lmdb".into());
    let root = PathBuf::from(std::env::var("POTHOLE_STATES_DIR").unwrap_or_else(|_| "/data/states".into()));
    let only: Option<Vec<State>> =
        std::env::var("POTHOLE_STATES").ok().map(|v| v.split(',').filter_map(|x| State::parse(x.trim())).collect());
    let workers: u32 = std::env::var("POTHOLE_PACK_WORKERS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let store = Store::open(Path::new(&dir), 256 << 30).unwrap_or_else(|e| {
        eprintln!("packd: can't open the store in {dir}: {e}");
        std::process::exit(1);
    });
    if let Err(e) = std::fs::create_dir_all(&root) {
        eprintln!("packd: can't make {}: {e}", root.display());
        std::process::exit(1);
    }
    let mut index: Index = std::fs::read(root.join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if index.format != pack::FORMAT_VERSION {
        // A new layout: every state starts over from a full file.
        index = Index { format: pack::FORMAT_VERSION, states: BTreeMap::new() };
    }
    eprintln!("packd: store {dir}, files in {}, {} states packed before", root.display(), index.states.len());
    let write_index = |index: &Index| write_atomic(&root.join("index.json"), &serde_json::to_vec_pretty(index).unwrap());
    let index = std::sync::Arc::new(std::sync::Mutex::new(index));
    // The level 19 files are made on their own thread, a state at a time, so a state whose refresh has just finished
    // goes out without waiting for another's minute or three of compressing.
    let (finish, to_finish) = std::sync::mpsc::channel::<State>();
    {
        let (index, root) = (std::sync::Arc::clone(&index), root.clone());
        std::thread::spawn(move || {
            for st in to_finish {
                let Some(entry) = index.lock().unwrap_or_else(|e| e.into_inner()).states.get(st.usps()).cloned() else { continue };
                if !entry.is_fast() {
                    continue;
                }
                match finish_state(&root, st, &entry, workers) {
                    Ok(done) => {
                        let mut index = index.lock().unwrap_or_else(|e| e.into_inner());
                        // A newer file went out meanwhile: these are for a number no longer the newest.
                        if index.states.get(st.usps()).is_none_or(|now| now.seq != done.seq) {
                            continue;
                        }
                        index.states.insert(st.usps().to_owned(), done.clone());
                        match write_atomic(&root.join("index.json"), &serde_json::to_vec_pretty(&*index).unwrap()) {
                            Ok(()) => prune(&root.join(st.usps()), &done),
                            Err(e) => eprintln!("packd: index.json: {e}"),
                        }
                    }
                    Err(e) => eprintln!("packd: {st}: the level {LEVEL} files: {e}"),
                }
            }
        });
    }
    // A restart between a state's two steps: its level 19 files are still to make.
    for (code, entry) in &index.lock().unwrap_or_else(|e| e.into_inner()).states {
        if let (true, Some(st)) = (entry.is_fast(), State::parse(code)) {
            let _ = finish.send(st);
        }
    }
    // The refreshes looked at that changed nothing, so they aren't looked at again (kept in memory: after a restart
    // such a state is built once more and found the same).
    let mut seen: std::collections::HashMap<State, i64> = std::collections::HashMap::new();
    loop {
        let states = states(&store, only.as_deref()).unwrap_or_else(|e| {
            eprintln!("packd: {e}");
            vec![]
        });
        for st in states {
            let last = index.lock().unwrap_or_else(|e| e.into_inner()).states.get(st.usps()).cloned();
            let result = due(&store, st, last.as_ref(), seen.get(&st).copied()).and_then(|due| match due {
                Some(refreshed) => pack_state(&store, &root, st, last.as_ref(), refreshed, workers).map(|p| Some((refreshed, p))),
                None => Ok(None),
            });
            match result {
                Ok(Some((_, Packed::New(entry)))) => {
                    let mut index = index.lock().unwrap_or_else(|e| e.into_inner());
                    index.states.insert(st.usps().to_owned(), entry.clone());
                    match write_index(&index) {
                        // Old files go only once the index no longer names them.
                        Ok(()) => prune(&root.join(st.usps()), &entry),
                        Err(e) => eprintln!("packd: index.json: {e}"),
                    }
                    let _ = finish.send(st);
                }
                Ok(Some((refreshed, Packed::Same))) => {
                    seen.insert(st, refreshed);
                }
                Ok(None) => {}
                Err(e) => eprintln!("packd: {st}: {e}"),
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The states to keep packed: the ones asked for, or every state with stores.
fn states(store: &Store, only: Option<&[State]>) -> Result<Vec<State>, String> {
    let r = store.read().map_err(|e| e.to_string())?;
    Ok(State::all().filter(|st| only.is_none_or(|l| l.contains(st))).filter(|st| r.stores_in(*st).is_ok_and(|s| !s.is_empty())).collect())
}

/// Whether a state wants a new file: one of its areas finished since the last file (or a product merge changed), and
/// since the last refresh `seen` to have changed nothing. A state never packed is packed now. Gives the latest finish.
fn due(store: &Store, st: State, last: Option<&Entry>, seen: Option<i64>) -> Result<Option<i64>, String> {
    let e = |e: store::Error| e.to_string();
    let r = store.read().map_err(e)?;
    let areas: Vec<model::RefreshArea> = r.areas().map_err(e)?.into_iter().filter(|a| a.state == Some(st)).collect();
    // A product merge made or undone changes every state's file, as a refresh does; so does `pothole-cli repack-all`
    // (a change in how files are built, such as a fix that leaves something out, reaching every state at once).
    let repack = r.meta_text(store::REPACK_ALL_AT).map_err(e)?.and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
    let merged = r.merges_changed_at().map_err(e)?.map_or(0, |t| t.0).max(repack);
    let latest = areas.iter().filter_map(|a| a.last_run_at).map(|t| t.0).max().unwrap_or(0).max(merged);
    let Some(last) = last else { return Ok(Some(latest)) };
    Ok((latest > last.refreshed_at.max(seen.unwrap_or(0))).then_some(latest))
}

fn full_name(seq: u64) -> String {
    format!("full-{seq}.pack.zst")
}

/// A state's file at the fast level, out before `full_name`'s.
fn fast_name(seq: u64) -> String {
    format!("fast-{seq}.pack.zst")
}

/// A full file, decompressed: the level 19 one, or the fast one when that's all there is yet.
fn read_full(dir: &Path, seq: u64) -> Result<Vec<u8>, String> {
    let zst = std::fs::read(dir.join(full_name(seq))).or_else(|_| std::fs::read(dir.join(fast_name(seq)))).map_err(|e| format!("{}: {e}", full_name(seq)))?;
    zstd::decode_all(&zst[..]).map_err(|e| format!("{}: {e}", full_name(seq)))
}

fn compress(data: &[u8], level: i32, workers: u32) -> Result<Vec<u8>, String> {
    let e = |e: std::io::Error| e.to_string();
    let mut enc = zstd::stream::Encoder::new(Vec::new(), level).map_err(e)?;
    enc.include_contentsize(true).map_err(e)?;
    enc.set_pledged_src_size(Some(data.len() as u64)).map_err(e)?;
    enc.long_distance_matching(true).map_err(e)?;
    enc.window_log(FULL_WINDOW_LOG).map_err(e)?;
    if workers > 0 {
        enc.multithread(workers).map_err(e)?;
    }
    std::io::Write::write_all(&mut enc, data).map_err(e)?;
    enc.finish().map_err(e)
}

/// Written under a temporary name, then renamed into place.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    std::fs::write(&part, data).map_err(|e| format!("{}: {e}", part.display()))?;
    std::fs::rename(&part, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The state's new file built on the last one (so texts and product groups keep their numbers), with its full download
/// and a delta from each of the last `POTHOLE_DELTAS` files at the fast level, to go out at once (`finish_state` makes
/// the level 19 ones and the older files' deltas after). No file when the refresh changed nothing.
fn pack_state(store: &Store, root: &Path, st: State, last: Option<&Entry>, refreshed: i64, workers: u32) -> Result<Packed, String> {
    let t = std::time::Instant::now();
    let dir = root.join(st.usps());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let last_raw = last.and_then(|l| read_full(&dir, l.seq).inspect_err(|e| eprintln!("packd: {st}: the last file: {e}")).ok());
    let seq = last.map_or(1, |l| l.seq + 1);
    let now = now_ms();
    let bytes = {
        let base_bytes = last_raw.as_deref().map(pack::aligned);
        let base = base_bytes.as_deref().and_then(|b| pack::open(b).ok());
        let r = store.read().map_err(|e| e.to_string())?;
        let file = store::packing::build(&r, st, seq, model::Time(now), base).map_err(|e| e.to_string())?;
        pack::write(&file).map_err(|e| e.to_string())?
    };
    let built = t.elapsed().as_secs_f64();
    if let (Some(raw), Some(l)) = (&last_raw, last)
        && pack::same_but_header(raw, &bytes)
    {
        eprintln!("packd: {st}: the refresh changed nothing since {}; no new file (built in {built:.0} s)", l.seq);
        return Ok(Packed::Same);
    }
    let zst = compress(&bytes, fast_level(), workers)?;
    write_atomic(&dir.join(fast_name(seq)), &zst)?;
    let full = FileRef { file: format!("{}/{}", st.usps(), fast_name(seq)), bytes: zst.len() as u64, sha256: sha256(&zst) };
    // Deltas from the last file and the ones kept before it; the files before those wait for `finish_state`.
    let older: Vec<u64> = last.map_or(vec![], |l| std::iter::once(l.seq).chain(l.kept.iter().copied()).take(kept() + old_kept()).collect());
    let (from, later) = older.split_at(older.len().min(kept()));
    let mut deltas = Vec::new();
    let mut kept = Vec::new();
    for &f in from {
        let reference = match (&last_raw, last) {
            (Some(raw), Some(l)) if l.seq == f => std::borrow::Cow::Borrowed(raw),
            _ => match read_full(&dir, f) {
                Ok(b) => std::borrow::Cow::Owned(b),
                Err(e) => {
                    eprintln!("packd: {st}: no delta from {f}: {e}");
                    continue;
                }
            },
        };
        let d = pack::delta(&reference, &bytes, fast_level(), workers).map_err(|e| e.to_string())?;
        let name = format!("fast-delta-{f}-{seq}.zst");
        write_atomic(&dir.join(&name), &d)?;
        deltas.push(Delta { from: f, file: format!("{}/{name}", st.usps()), bytes: d.len() as u64, sha256: sha256(&d) });
        kept.push(f);
    }
    kept.extend(later.iter().copied().filter(|f| dir.join(full_name(*f)).exists() || dir.join(fast_name(*f)).exists()));
    eprintln!(
        "packd: {st} {seq}: out in {:.0} s (built in {built:.0} s): {:.1} MB, full {:.1} MB, deltas {}",
        t.elapsed().as_secs_f64(),
        bytes.len() as f64 / 1e6,
        zst.len() as f64 / 1e6,
        delta_list(&deltas),
    );
    Ok(Packed::New(Entry {
        seq,
        built_at: normalize::deals::iso(now),
        refreshed_at: refreshed,
        full,
        pack_bytes: bytes.len() as u64,
        pack_sha256: sha256(&bytes),
        deltas,
        kept,
        spare: Vec::new(),
    }))
}

fn delta_list(deltas: &[Delta]) -> String {
    if deltas.is_empty() {
        return "none".into();
    }
    deltas.iter().map(|d| format!("from {} {:.2} MB", d.from, d.bytes as f64 / 1e6)).collect::<Vec<_>>().join(", ")
}

/// A state's level 19 files, after its fast ones went out (`entry`): the full file, a delta from each of the last
/// `POTHOLE_DELTAS` files at `POTHOLE_DELTA_LEVEL`, and a lighter one from each kept file before those. The fast files
/// become spares: kept for a phone that read the first index, until the state's next file.
fn finish_state(root: &Path, st: State, entry: &Entry, workers: u32) -> Result<Entry, String> {
    let t = std::time::Instant::now();
    let dir = root.join(st.usps());
    let seq = entry.seq;
    let fast = std::fs::read(dir.join(fast_name(seq))).map_err(|e| format!("{}: {e}", fast_name(seq)))?;
    let bytes = zstd::decode_all(&fast[..]).map_err(|e| format!("{}: {e}", fast_name(seq)))?;
    drop(fast);
    if sha256(&bytes) != entry.pack_sha256 {
        return Err(format!("{} isn't the file the index lists", fast_name(seq)));
    }
    let zst = compress(&bytes, LEVEL, workers)?;
    write_atomic(&dir.join(full_name(seq)), &zst)?;
    let full = FileRef { file: format!("{}/{}", st.usps(), full_name(seq)), bytes: zst.len() as u64, sha256: sha256(&zst) };
    let mut deltas = Vec::new();
    for (n, &f) in entry.kept.iter().enumerate() {
        let level = if n < kept() { delta_level() } else { old_delta_level() };
        let made = read_full(&dir, f).and_then(|reference| {
            let d = pack::delta(&reference, &bytes, level, workers).map_err(|e| e.to_string())?;
            let name = format!("delta-{f}-{seq}.zst");
            write_atomic(&dir.join(&name), &d)?;
            Ok(Delta { from: f, file: format!("{}/{name}", st.usps()), bytes: d.len() as u64, sha256: sha256(&d) })
        });
        match made {
            Ok(d) => deltas.push(d),
            Err(e) => eprintln!("packd: {st}: no delta from {f}: {e}"),
        }
    }
    // A fast delta whose level 19 one couldn't be made stays offered; the others become spares with the fast file.
    let mut spare = vec![fast_name(seq)];
    for d in &entry.deltas {
        if deltas.iter().any(|made| made.from == d.from) {
            spare.extend(d.file.rsplit('/').next().map(str::to_owned));
        } else {
            deltas.push(d.clone());
        }
    }
    eprintln!(
        "packd: {st} {seq}: level {LEVEL} files in {:.0} s: full {:.1} MB, deltas {}",
        t.elapsed().as_secs_f64(),
        zst.len() as f64 / 1e6,
        delta_list(&deltas),
    );
    Ok(Entry { full, deltas, spare, ..entry.clone() })
}

/// Removes the state's files the index no longer names: every file but the newest's, its deltas, its spares and the
/// kept numbers' full files (a kept number's fast file only while it has no level 19 one). A file still being written
/// (`.part`) is left alone unless it's over an hour old.
fn prune(dir: &Path, entry: &Entry) {
    let mut keep: HashSet<String> = entry.kept.iter().map(|s| if dir.join(full_name(*s)).exists() { full_name(*s) } else { fast_name(*s) }).collect();
    keep.extend(entry.full.file.rsplit('/').next().map(str::to_owned));
    keep.extend(entry.deltas.iter().filter_map(|d| d.file.rsplit('/').next().map(str::to_owned)));
    keep.extend(entry.spare.iter().cloned());
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for f in list.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let fresh_part = name.ends_with(".part") && f.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < Duration::from_secs(3600)));
        if !keep.contains(&name) && !fresh_part {
            let _ = std::fs::remove_file(f.path());
        }
    }
}
