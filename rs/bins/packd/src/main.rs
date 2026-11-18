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
//!
//! The folder:
//! - `<ST>/full-<seq>.pack.zst`: the whole state at sequence `seq`.
//! - `<ST>/delta-<from>-<seq>.zst`: from the file at `from` to the one at `seq`, for each of the last `POTHOLE_DELTAS` files
//!   (`pack::apply_delta`, or `zstd -d --long=31 --patch-from=<the file at from>`). A phone further behind takes the
//!   full file.
//! - `index.json`: each state's newest sequence, its files, their sizes and SHA-256 hashes. It's written last, and
//!   every file goes to a temporary name first, so a phone never sees a half-built one.

use model::{Source, State};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use store::{schedule, Store, View};

const LOOK_EVERY: Duration = Duration::from_secs(60);
/// A state is packed at most this often, however many of its areas finish.
const MIN_GAP_MS: i64 = 30 * 60_000;
/// A state whose areas keep running back to back (a busy state, or catching up after an outage) is packed anyway once
/// its last file is this old and something finished since: phones mustn't wait for a quiet moment that may not come.
const MAX_WAIT_MS: i64 = 2 * 3_600_000;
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
    loop {
        let states = states(&store, only.as_deref()).unwrap_or_else(|e| {
            eprintln!("packd: {e}");
            vec![]
        });
        for st in states {
            let last = index.states.get(st.usps()).cloned();
            let result = due(&store, st, last.as_ref()).and_then(|due| match due {
                Some(refreshed) => pack_state(&store, &root, st, last.as_ref(), refreshed, workers).map(Some),
                None => Ok(None),
            });
            match result {
                Ok(Some(entry)) => {
                    index.states.insert(st.usps().to_owned(), entry.clone());
                    match write_atomic(&root.join("index.json"), &serde_json::to_vec_pretty(&index).unwrap()) {
                        // Old files go only once the index no longer names them.
                        Ok(()) => prune(&root.join(st.usps()), &entry),
                        Err(e) => eprintln!("packd: index.json: {e}"),
                    }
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

/// Whether a state wants a new file: one of its areas finished since the last file, none of them is still running
/// (or the last file is `MAX_WAIT_MS` old),
/// and the last file is at least `MIN_GAP_MS` old (a finished fast fill skips both). A state never packed is packed
/// now. Gives the latest finish.
fn due(store: &Store, st: State, last: Option<&Entry>) -> Result<Option<i64>, String> {
    let e = |e: store::Error| e.to_string();
    let r = store.read().map_err(e)?;
    let areas: Vec<model::RefreshArea> = r.areas().map_err(e)?.into_iter().filter(|a| a.state == Some(st)).collect();
    // A product merge made or undone changes every state's file, as a refresh does.
    let merged = r.merges_changed_at().map_err(e)?.map_or(0, |t| t.0);
    let latest = areas.iter().filter_map(|a| a.last_run_at).map(|t| t.0).max().unwrap_or(0).max(merged);
    let Some(last) = last else { return Ok(Some(latest)) };
    if latest <= last.refreshed_at {
        return Ok(None);
    }
    // A pin's fast fill (a disabled area fetcherd's check-in asked for) finished: someone is waiting on that area, so
    // no gap and no waiting for the state's longer refreshes.
    if areas.iter().any(|a| !a.enabled && a.last_run_at.is_some_and(|t| t.0 > last.refreshed_at)) {
        return Ok(Some(latest));
    }
    let built = store::save::parse_time(&last.built_at).map_or(0, |t| t.0);
    if now_ms() - built < MIN_GAP_MS {
        return Ok(None);
    }
    if now_ms() - built >= MAX_WAIT_MS {
        return Ok(Some(latest));
    }
    let mut keys: HashSet<(Source, String)> = HashSet::new();
    for a in &areas {
        keys.insert((a.source, schedule::canonical(&r.text(a.args).map_err(e)?.unwrap_or_default())));
    }
    for run in r.recent_runs(200).map_err(e)? {
        if r.text(run.status).map_err(e)?.as_deref() == Some("running")
            && keys.contains(&(run.source, schedule::canonical(&r.text(run.args).map_err(e)?.unwrap_or_default())))
        {
            return Ok(None);
        }
    }
    Ok(Some(latest))
}

fn full_name(seq: u64) -> String {
    format!("full-{seq}.pack.zst")
}

/// A full file, decompressed.
fn read_full(dir: &Path, seq: u64) -> Result<Vec<u8>, String> {
    let zst = std::fs::read(dir.join(full_name(seq))).map_err(|e| format!("{}: {e}", full_name(seq)))?;
    zstd::decode_all(&zst[..]).map_err(|e| format!("{}: {e}", full_name(seq)))
}

fn compress(data: &[u8], workers: u32) -> Result<Vec<u8>, String> {
    let e = |e: std::io::Error| e.to_string();
    let mut enc = zstd::stream::Encoder::new(Vec::new(), LEVEL).map_err(e)?;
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

/// The state's new file built on the last one (so texts and product groups keep their numbers), its full download,
/// and a delta from each of the last `POTHOLE_DELTAS` files.
fn pack_state(store: &Store, root: &Path, st: State, last: Option<&Entry>, refreshed: i64, workers: u32) -> Result<Entry, String> {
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
    let zst = compress(&bytes, workers)?;
    write_atomic(&dir.join(full_name(seq)), &zst)?;
    let full = FileRef { file: format!("{}/{}", st.usps(), full_name(seq)), bytes: zst.len() as u64, sha256: sha256(&zst) };
    // Deltas from the last file and the ones kept before it.
    let from: Vec<u64> = last.map_or(vec![], |l| std::iter::once(l.seq).chain(l.kept.iter().copied()).take(kept()).collect());
    let mut deltas = Vec::new();
    let mut kept = Vec::new();
    for f in from {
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
        let d = pack::delta(&reference, &bytes, delta_level(), workers).map_err(|e| e.to_string())?;
        let name = format!("delta-{f}-{seq}.zst");
        write_atomic(&dir.join(&name), &d)?;
        deltas.push(Delta { from: f, file: format!("{}/{name}", st.usps()), bytes: d.len() as u64, sha256: sha256(&d) });
        kept.push(f);
    }
    let list = deltas.iter().map(|d| format!("from {} {:.2} MB", d.from, d.bytes as f64 / 1e6)).collect::<Vec<_>>();
    eprintln!(
        "packd: {st} {seq}: {:.1} MB, full {:.1} MB, deltas {}; built in {built:.0} s, all in {:.0} s",
        bytes.len() as f64 / 1e6,
        zst.len() as f64 / 1e6,
        if list.is_empty() { "none".into() } else { list.join(", ") },
        t.elapsed().as_secs_f64()
    );
    Ok(Entry {
        seq,
        built_at: normalize::deals::iso(now),
        refreshed_at: refreshed,
        full,
        pack_bytes: bytes.len() as u64,
        pack_sha256: sha256(&bytes),
        deltas,
        kept,
    })
}

/// Removes the state's files the index no longer names (temporary ones too).
fn prune(dir: &Path, entry: &Entry) {
    let mut keep: HashSet<String> = entry.kept.iter().map(|s| full_name(*s)).collect();
    keep.insert(full_name(entry.seq));
    keep.extend(entry.deltas.iter().filter_map(|d| d.file.rsplit('/').next().map(str::to_owned)));
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for f in list.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if !keep.contains(&name) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}
