//! State updates from minime (PLAN-REWRITE.md milestone 12, "Updating states on the phone"). `packd` keeps each
//! state's newest file with deltas from the last few (`index.json`); the phone takes the delta from the file it has,
//! or the whole file when it's further behind than the deltas go, rebuilds the new file byte for byte, checks it
//! against the index's hash, and swaps it in. The saved searches' alerts run again after.
//!
//! An update runs in three steps so the lock isn't held while it downloads: `Phone::update_ask` (under the lock),
//! `UpdateAsk::fetch` (none), `Phone::update_done` (under it).

use crate::phone::{file_name, Kept, Phone};
use crate::wire::{In, Out};
use model::State;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// minime's state files as Caddy would serve `packd`'s folder. Not served yet: Caddy's rule for it is Joseph's call.
pub const STATES_URL: &str = "https://pothole.minijoe.dev/states/";
/// Stage 6: where the state files are hosted off minime (Cloudflare R2), set when the app is built
/// (`POTHOLE_HOSTED_URL=https://.../ bash rs/android/build.sh`). Phones ask there first and fall back to minime.
pub const HOSTED_URL: Option<&str> = option_env!("POTHOLE_HOSTED_URL");

/// How often the phone updates on its own (Android's `JobScheduler` runs it, give or take), and how old the last check
/// must be for opening the app to update. 3 h until 2026-11-19, then Android's shortest period (Joseph: new prices "as
/// fast as possible"); packd packs a state as soon as a refresh finishes.
pub const EVERY_MS: i64 = 15 * 60_000;

const INDEX_TIMEOUT: Duration = Duration::from_secs(30);
/// A whole state file on a slow phone connection.
const FILE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// No state file is near this size (Michigan's, the largest, is 387 MB): a download claiming more isn't one.
const MAX_PACK_BYTES: u64 = 4 << 30;

/// One update at a time (the Update now button and the timer's job).
static RUNNING: AtomicBool = AtomicBool::new(false);
/// What the update running now is doing, for the screen (`Core.updateProgress`).
static PROGRESS: Mutex<String> = Mutex::new(String::new());

fn progress(text: impl Into<String>) {
    *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
}

/// Whether an update is running now (a state can't be removed meanwhile: the update would put it back).
pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// What the running update is doing ("" when none runs).
pub fn progress_text() -> String {
    if RUNNING.load(Ordering::Relaxed) { PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { String::new() }
}

/// `packd`'s `index.json`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    format: u32,
    states: BTreeMap<String, Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    seq: u64,
    built_at: String,
    full: FileRef,
    /// The file's size once unpacked or rebuilt from a delta (0 from an index that doesn't say).
    #[serde(default)]
    pack_bytes: u64,
    pack_sha256: String,
    #[serde(default)]
    deltas: Vec<Delta>,
}

#[derive(Deserialize)]
struct FileRef {
    file: String,
    bytes: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct Delta {
    from: u64,
    file: String,
    bytes: u64,
    sha256: String,
}

/// A web page in the index's place (the address answers, but not with packd's folder).
fn not_states(base: &str) -> String {
    format!("{base} doesn't offer state files (index.json isn't a list of them)")
}

/// The last `index.json` the server gave, with the validators it came with, for the next conditional check. Kept as
/// two files in the states folder: `index.json.kept` (the body) and `index.json.tags` (the server's address, the
/// `ETag` and the `Last-Modified`, a line each). Kept for one address: another server starts afresh.
struct KeptIndex {
    etag: String,
    modified: String,
    body: Vec<u8>,
}

impl KeptIndex {
    const BODY: &'static str = "index.json.kept";
    const TAGS: &'static str = "index.json.tags";

    fn read(dir: &std::path::Path, base: &str) -> Option<KeptIndex> {
        let tags = std::fs::read_to_string(dir.join(Self::TAGS)).ok()?;
        let mut lines = tags.lines();
        if lines.next()? != base {
            return None;
        }
        let etag = lines.next().unwrap_or("").to_owned();
        let modified = lines.next().unwrap_or("").to_owned();
        if etag.is_empty() && modified.is_empty() {
            return None;
        }
        let body = std::fs::read(dir.join(Self::BODY)).ok()?;
        Some(KeptIndex { etag, modified, body })
    }

    /// Best effort: if it can't be kept, the next check asks for the whole index again.
    fn write(&self, dir: &std::path::Path, base: &str) {
        let clean = |s: &str| s.replace(['\r', '\n'], "");
        let _ = std::fs::remove_file(dir.join(Self::TAGS));
        if self.etag.is_empty() && self.modified.is_empty() {
            return;
        }
        if std::fs::write(dir.join(Self::BODY), &self.body).is_ok() {
            let _ = std::fs::write(dir.join(Self::TAGS), format!("{}\n{}\n{}\n", clean(base), clean(&self.etag), clean(&self.modified)));
        }
    }
}

/// When the server built a state's newest file (ms; 0 when it doesn't say).
fn built_ms(e: &Entry) -> i64 {
    e.built_at.parse::<jiff::Timestamp>().map_or(0, |t| t.as_millisecond())
}

fn sha256(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

/// An update to run (`Phone::update_ask`): owned, so it downloads with no lock held. It holds the files it starts
/// from, which deltas are applied to.
pub struct UpdateAsk {
    base: String,
    /// minime's address when `base` is the hosted copy: asked when the hosted one can't be reached.
    fallback: Option<String>,
    dir: PathBuf,
    /// Only look: say what's newer, download nothing.
    look: bool,
    have: Vec<Arc<Kept>>,
    add: Vec<State>,
    _running: Running,
}

/// Clears `RUNNING` however the update ends.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Relaxed);
        progress("");
    }
}

/// What came of one state.
struct Got {
    state: State,
    from: u64,
    to: u64,
    downloaded: u64,
    how: String,
    /// The new file, checked, under a temporary name.
    file: Option<PathBuf>,
    /// Put in place of the old one.
    swapped: bool,
}

/// What the download step found (`UpdateAsk::fetch`).
pub struct Fetched {
    reached: bool,
    note: String,
    /// The server's states: code, sequence, built (ms), full file's bytes.
    offered: Vec<(String, u64, i64, u64)>,
    got: Vec<Got>,
    look: bool,
}

impl Fetched {
    /// Whether a state file changed (once `update_done` swapped it in), so the saved searches' alerts run again.
    pub fn changed(&self) -> bool {
        self.got.iter().any(|g| g.swapped)
    }
}

impl Phone {
    /// `Core.update`'s first step, under the lock. The request: 1 to download and apply updates (0 only looks), then
    /// the states to add (count, then each one's code).
    pub fn update_ask(&self, request: &[u8]) -> Result<UpdateAsk, String> {
        let mut r = In::new(request);
        let look = r.u8()? == 0;
        // States kept in an older format come again whole, as if added.
        let mut add = self.carried.clone();
        for _ in 0..r.u32()? {
            let code = r.text()?;
            let st = State::parse(code).ok_or_else(|| format!("{code} isn't a state"))?;
            if !self.kept().iter().any(|k| k.state == st) && !add.contains(&st) {
                add.push(st);
            }
        }
        if RUNNING.swap(true, Ordering::Relaxed) {
            return Err("An update is already running".into());
        }
        progress("Asking for the newest files");
        let url = &self.profile.updates.url;
        let hosted = url.trim().is_empty().then_some(HOSTED_URL).flatten().filter(|h| !h.is_empty());
        let mut base = match hosted {
            Some(h) => h.to_owned(),
            None if url.trim().is_empty() => STATES_URL.to_owned(),
            None => url.trim().to_owned(),
        };
        if !base.ends_with('/') {
            base.push('/');
        }
        let fallback = hosted.map(|_| STATES_URL.to_owned());
        Ok(UpdateAsk { base, fallback, dir: self.dir.clone(), look, have: self.kept().to_vec(), add, _running: Running })
    }

    /// `Core.update`'s third step, under the lock: swaps the new files in and keeps when it ran. Then, when a file
    /// changed, the saved searches' alerts run again (`saved_runs`, with the lock let go, then `check_alerts`), and
    /// `update_answer` gives the answer.
    pub fn update_done(&mut self, fetched: Fetched) -> Result<Fetched, String> {
        let mut fetched = fetched;
        for g in &mut fetched.got {
            if let Some(path) = g.file.take() {
                match self.swap_in(g.state, &path) {
                    Ok(()) => g.swapped = true,
                    Err(e) => {
                        let _ = std::fs::remove_file(&path);
                        g.to = g.from;
                        g.how = format!("couldn't keep the new file: {e}");
                    }
                }
            }
        }
        // Only looking doesn't count as an update.
        if !fetched.look {
            let now = crate::screens::now_ms();
            let u = &mut self.profile.updates;
            u.last_check = now;
            if fetched.reached {
                u.last_ok = now;
            }
            u.note = fetched.note.clone();
            self.save_profile()?;
        }
        Ok(fetched)
    }

    /// The answer: 1 when the server answered, and why not or what went wrong ("" when nothing did); the server's
    /// states (count, then each one's code, sequence, build time in ms and full file's bytes); what came of each state
    /// updated or added (count, then each one's code, the sequence it had (0 for none) and has now, bytes downloaded and
    /// how: "delta from 7", "whole file", "up to date", or why it failed); the alerts the saved searches raised; then
    /// when the phone last checked and when it will next, in ms.
    pub fn update_answer(&self, done: &Fetched, alerts: u32) -> Vec<u8> {
        let mut o = Out::ok();
        o.u8(u8::from(done.reached)).text(&done.note);
        o.u32(done.offered.len() as u32);
        for (code, seq, built, bytes) in &done.offered {
            o.text(code).i64(*seq as i64).i64(*built).i64(*bytes as i64);
        }
        o.u32(done.got.len() as u32);
        for g in &done.got {
            o.text(g.state.usps()).i64(g.from as i64).i64(g.to as i64).i64(g.downloaded as i64).text(&g.how);
        }
        let u = &self.profile.updates;
        o.u32(alerts).i64(u.last_check).i64(u.last_check + EVERY_MS);
        o.finish()
    }

    /// `Core.update` in one go (tests; the phone's call lets go of the lock while it downloads and runs searches).
    pub fn update(&mut self, request: &[u8]) -> Result<Vec<u8>, String> {
        let fetched = self.update_ask(request)?.fetch();
        let done = self.update_done(fetched)?;
        let alerts = if done.changed() {
            let n = self.alerts_checked_count(&crate::screens::ran(self.saved_runs(false)))?;
            let measured = crate::trackers::measure(self.tracker_runs(&[]));
            self.tracked(measured)?;
            n
        } else {
            0
        };
        Ok(self.update_answer(&done, alerts))
    }

    /// The update settings and when it last ran (profile op 21): the server ("" for minime's), minime's address, when
    /// the phone last checked and last reached the server, why the last one didn't (""), how often it updates on its
    /// own, and when it will next (all ms); then the miles the phone's own refresh covers (0 for the whole state).
    pub(crate) fn updates_answer(&self) -> Vec<u8> {
        let u = &self.profile.updates;
        let mut o = Out::ok();
        o.text(&u.url).text(STATES_URL).i64(u.last_check).i64(u.last_ok).text(&u.note).i64(EVERY_MS).i64(u.last_check + EVERY_MS);
        o.f64(u.backup_miles.unwrap_or(crate::backup::DEFAULT_MILES));
        o.finish()
    }
}

impl UpdateAsk {
    /// Downloads and checks what's newer, with no lock held. Each new file is written beside the state's under a
    /// temporary name, checked (its hash is the index's, and it opens as this build's format).
    pub fn fetch(mut self) -> Fetched {
        let mut out = Fetched { reached: false, note: String::new(), offered: vec![], got: vec![], look: self.look };
        // The hosted copy first; minime when it can't be reached (stage 6).
        let mut first = self.index();
        if first.is_err() {
            if let Some(f) = self.fallback.take() {
                self.base = f;
                first = self.index();
            }
        }
        let index = match first {
            Ok(i) => i,
            Err(e) => {
                out.note = e;
                return out;
            }
        };
        out.reached = true;
        out.offered = index
            .states
            .iter()
            .map(|(code, e)| (code.clone(), e.seq, built_ms(e), e.full.bytes))
            .collect();
        if index.format != pack::FORMAT_VERSION {
            out.note = format!("The server's state files are format {}; this app reads format {}. Update the app, or wait for the server.", index.format, pack::FORMAT_VERSION);
            return out;
        }
        let wanted: Vec<(State, Option<&Arc<Kept>>)> =
            self.have.iter().map(|k| (k.state, Some(k))).chain(self.add.iter().map(|st| (*st, None))).collect();
        for (st, kept) in wanted {
            let from = kept.map_or(0, |k| k.file().seq.to_native());
            let mut g = Got { state: st, from, to: from, downloaded: 0, how: String::new(), file: None, swapped: false };
            // The same file only when the number and the build time agree: a server whose folder started over numbers
            // from 1 again, so a different file can have the phone's number. Anything else comes as the whole file
            // (`one` takes a delta only from the same number, and falls back when it doesn't give the listed file).
            // packd writes the index's build time from the same instant as the file's, to the millisecond.
            let same = |e: &Entry| e.seq == from && kept.is_some_and(|k| built_ms(e) == k.file().built_at.to_native());
            match index.states.get(st.usps()) {
                None => g.how = format!("the server has no file for {st}"),
                Some(e) if same(e) => g.how = "up to date".into(),
                // The phone's own refresh (`backup`) keeps the number it started from and is newer than the server's
                // file with that number: keep it until the server has a newer one.
                Some(e) if e.seq == from && kept.is_some_and(|k| built_ms(e) < k.file().built_at.to_native()) => {
                    g.how = "up to date (the phone's own refresh is newer)".into();
                }
                Some(e) if self.look => {
                    let d = e.deltas.iter().find(|d| d.from == from && kept.is_some() && e.seq > from);
                    g.how = d.map_or_else(|| format!("{} to download (whole file)", mb(e.full.bytes)), |d| format!("{} to download", mb(d.bytes)));
                    g.to = e.seq;
                }
                Some(e) => match self.one(st, kept.map(Arc::as_ref), e) {
                    Ok((path, bytes, how)) => {
                        g.to = e.seq;
                        g.downloaded = bytes;
                        g.how = how;
                        g.file = Some(path);
                    }
                    Err(err) => g.how = err,
                },
            }
            out.got.push(g);
        }
        if let Some(g) = out.got.iter().find(|g| g.file.is_none() && !g.how.contains("up to date") && !self.look) {
            out.note = format!("{}: {}", g.state, g.how);
        }
        out
    }

    fn get(&self, path: &str, timeout: Duration) -> Result<Vec<u8>, String> {
        let url = format!("{}{path}", self.base);
        let res = crate::roads::block_on(crate::place::net()?.download(&url, timeout))?.map_err(|e| e.to_string())?;
        if !res.ok() {
            return Err(format!("{path}: HTTP {}", res.status));
        }
        Ok(res.body)
    }

    /// The server's index, or why there's none, worded for the screen. Asked conditionally: the last index the server
    /// gave is kept beside the state files with its `ETag` and `Last-Modified`, sent back as `If-None-Match` and
    /// `If-Modified-Since`, and on 304 the kept copy is used, so a check when nothing changed costs a few hundred bytes.
    fn index(&self) -> Result<Index, String> {
        let kept = KeptIndex::read(&self.dir, &self.base);
        let mut headers = Vec::new();
        if let Some(k) = &kept {
            if !k.etag.is_empty() {
                headers.push(("if-none-match", k.etag.as_str()));
            }
            if !k.modified.is_empty() {
                headers.push(("if-modified-since", k.modified.as_str()));
            }
        }
        let url = format!("{}index.json", self.base);
        let res = crate::roads::block_on(crate::place::net().map_err(|e| format!("Couldn't reach the server for updates: {e}"))?.download_with(&url, INDEX_TIMEOUT, &headers))
            .map_err(|e| format!("Couldn't reach the server for updates: {e}"))?
            .map_err(|e| format!("Couldn't reach the server for updates: {e}"))?;
        let body = match (res.status, kept) {
            (304, Some(k)) => k.body,
            _ if res.ok() => {
                let k = KeptIndex {
                    etag: res.header("etag").unwrap_or("").to_owned(),
                    modified: res.header("last-modified").unwrap_or("").to_owned(),
                    body: res.body,
                };
                let parsed = serde_json::from_slice::<Index>(&k.body);
                // Only an index that reads is kept to be asked against.
                if parsed.is_ok() {
                    k.write(&self.dir, &self.base);
                }
                return parsed.map_err(|_| not_states(&self.base));
            }
            _ => return Err(format!("Couldn't reach the server for updates: index.json: HTTP {}", res.status)),
        };
        serde_json::from_slice(&body).map_err(|_| not_states(&self.base))
    }

    /// One state's new file: the delta from the file the phone has when the server still has one, else the whole
    /// file. Gives the checked file's temporary path, the bytes downloaded, and how.
    fn one(&self, st: State, kept: Option<&Kept>, e: &Entry) -> Result<(PathBuf, u64, String), String> {
        let delta = kept.and_then(|k| e.deltas.iter().find(|d| d.from == k.file().seq.to_native() && e.seq > d.from).map(|d| (k, d)));
        match self.fetch_one(st, delta, e) {
            // A delta that doesn't give the listed file (or doesn't apply at all) started from another file with the
            // same number: take the whole.
            Err(err) if delta.is_some() && (err.contains("isn't the one the server built") || err.contains("don't apply")) => self.fetch_one(st, None, e),
            r => r,
        }
    }

    fn fetch_one(&self, st: State, delta: Option<(&Kept, &Delta)>, e: &Entry) -> Result<(PathBuf, u64, String), String> {
        let (body, name, how) = match delta {
            Some((_, d)) => {
                progress(format!("{st}: downloading {}", mb(d.bytes)));
                let body = self.get(&d.file, FILE_TIMEOUT)?;
                if sha256(&body) != d.sha256 {
                    return Err(format!("{}: the download isn't the file the server lists", d.file));
                }
                progress(format!("{st}: applying the changes"));
                (body, &d.file, format!("delta from {}", d.from))
            }
            None => {
                progress(format!("{st}: downloading the whole file, {}", mb(e.full.bytes)));
                let body = self.get(&e.full.file, FILE_TIMEOUT)?;
                if sha256(&body) != e.full.sha256 {
                    return Err(format!("{}: the download isn't the file the server lists", e.full.file));
                }
                progress(format!("{st}: unpacking"));
                (body, &e.full.file, "whole file".to_owned())
            }
        };
        // The new file is unpacked straight into its place on storage through a memory map, so an update takes no
        // memory of its own (until 0.6.9 the whole new file was built in memory first: 387 MB for Michigan).
        // Its size is the index's (what the hash is of), or else what the download says of itself.
        let size = Some(e.pack_bytes)
            .filter(|n| *n > 0)
            .or_else(|| pack::unpacked_size(&body))
            .filter(|n| (1..MAX_PACK_BYTES).contains(n))
            .ok_or_else(|| format!("{name}: neither the server's list nor the download says how big the file is"))?;
        let path = self.dir.join(format!("{}.new", file_name(st)));
        let unpacked = (|| {
            let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).map_err(|err| format!("{}: {err}", path.display()))?;
            f.set_len(size).map_err(|err| format!("{}: {err}", path.display()))?;
            // Safety: the app's own new file, which nothing else opens until it's renamed into place.
            let mut out = unsafe { memmap2::MmapMut::map_mut(&f) }.map_err(|err| format!("{}: {err}", path.display()))?;
            let reference: &[u8] = delta.map_or(&[], |(k, _)| &k.map);
            pack::unpack_into(reference, &body, &mut out).map_err(|err| if delta.is_some() { format!("{name}: the changes don't apply ({err})") } else { format!("{name}: {err}") })?;
            if sha256(&out) != e.pack_sha256 {
                return Err(format!("the new {st} file isn't the one the server built"));
            }
            progress(format!("{st}: checking the new file"));
            let file = pack::open(&out).map_err(|err| err.to_string())?;
            if State::from_code(file.state) != Some(st) {
                return Err(format!("the server's {st} file is for another state"));
            }
            Ok(())
        })();
        if let Err(err) = unpacked {
            let _ = std::fs::remove_file(&path);
            return Err(err);
        }
        Ok((path, body.len() as u64, how))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::path::Path;

    /// How many times `serve` answered 304 (every test's servers together).
    static NOT_MODIFIED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// The index is asked for with the last one's ETag; on 304 the kept copy is read, and a changed index comes whole.
    #[test]
    fn asks_for_the_index_conditionally() {
        let root = std::env::temp_dir().join(format!("pothole-index-{}", std::process::id()));
        let phone_dir = root.join("phone");
        let served = root.join("served");
        std::fs::create_dir_all(&phone_dir).unwrap();
        std::fs::create_dir_all(&served).unwrap();
        let index = |n: u64| serde_json::json!({ "format": pack::FORMAT_VERSION, "states": { "OK": {
            "seq": n, "builtAt": "2026-11-07T00:00:00Z", "refreshedAt": 0,
            "full": { "file": format!("OK/full-{n}.pack.zst"), "bytes": 1, "sha256": "x" },
            "packBytes": 1, "packSha256": "x", "deltas": [], "kept": [] } } });
        std::fs::write(served.join("index.json"), index(1).to_string()).unwrap();
        let base = serve(served.clone());
        let ask = || UpdateAsk { base: base.clone(), fallback: None, dir: phone_dir.clone(), look: true, have: vec![], add: vec![], _running: Running };
        let before = NOT_MODIFIED.load(Ordering::Relaxed);
        assert_eq!(ask().index().unwrap().states["OK"].seq, 1);
        assert!(phone_dir.join(KeptIndex::TAGS).exists(), "the ETag is kept");
        assert_eq!(ask().index().unwrap().states["OK"].seq, 1, "304: the kept copy");
        assert!(NOT_MODIFIED.load(Ordering::Relaxed) > before, "the second ask was answered 304");
        std::fs::write(served.join("index.json"), index(2).to_string()).unwrap();
        assert_eq!(ask().index().unwrap().states["OK"].seq, 2, "a changed index comes whole");
        // Another server's address doesn't use this one's ETag.
        assert!(KeptIndex::read(&phone_dir, "http://elsewhere/").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder served as plain files on a local port, as Caddy serves `packd`'s; gives its address.
    fn serve(root: PathBuf) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let root = root.clone();
                std::thread::spawn(move || {
                    let mut s = stream;
                    let mut buf = vec![0u8; 8192];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let path = head.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
                    // Like Caddy's file server: an ETag from the content, and 304 with no body when it matches.
                    let asked = head
                        .lines()
                        .find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("if-none-match")).map(|(_, v)| v.trim().to_owned()));
                    match std::fs::read(root.join(&path)) {
                        Ok(b) => {
                            let tag = format!("\"{}\"", &sha256(&b)[..16]);
                            if asked.as_deref() == Some(tag.as_str()) {
                                NOT_MODIFIED.fetch_add(1, Ordering::Relaxed);
                                let _ = write!(s, "HTTP/1.1 304 Not Modified\r\netag: {tag}\r\nconnection: close\r\n\r\n");
                            } else {
                                let _ = write!(s, "HTTP/1.1 200 OK\r\netag: {tag}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", b.len());
                                let _ = s.write_all(&b);
                            }
                        }
                        Err(_) => {
                            let _ = write!(s, "HTTP/1.1 404 Not Found\r\ncontent-length: 8\r\nconnection: close\r\n\r\nnot here");
                        }
                    }
                });
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    /// The state file as `packd` would build it after a refresh: `seq`, built an hour later, every price `times`.
    fn refreshed(base: &[u8], seq: u64, times: f64) -> Vec<u8> {
        let bytes = pack::aligned(base);
        let mut f: pack::StateFile = rkyv::deserialize::<_, rkyv::rancor::Error>(pack::open(&bytes).unwrap()).unwrap();
        f.seq = seq;
        // Each file built at its own time, as packd's are (two builds with the same number differ by it).
        f.built_at += 3_600_000 * (seq - 1) as i64 + (times * 1000.0) as i64;
        // Whole cents: prices are kept in hundredths of a cent, prices per gram in cents.
        for p in f.prices.price.iter_mut() {
            *p = (f64::from(*p) * times / 100.0).round() as i32 * 100;
        }
        for p in f.prices.price_per_g.iter_mut() {
            *p = (f64::from(*p) * times).round() as i32;
        }
        pack::write(&f).unwrap()
    }

    /// `packd`'s folder: the newest file of `files` (sequence, bytes; oldest first) as the full one, and deltas to it
    /// from the sequences in `deltas_from`.
    fn publish(root: &Path, files: &[(u64, &[u8])], deltas_from: &[u64]) {
        let dir = root.join("OK");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (seq, newest) = *files.last().unwrap();
        let zst = zstd::encode_all(newest, 3).unwrap();
        std::fs::write(dir.join(format!("full-{seq}.pack.zst")), &zst).unwrap();
        let mut deltas = Vec::new();
        for from in deltas_from {
            let older = files.iter().find(|f| f.0 == *from).unwrap().1;
            let d = pack::delta(older, newest, 3, 0).unwrap();
            let name = format!("delta-{from}-{seq}.zst");
            std::fs::write(dir.join(&name), &d).unwrap();
            deltas.push(serde_json::json!({ "from": from, "file": format!("OK/{name}"), "bytes": d.len(), "sha256": sha256(&d) }));
        }
        // As packd writes it: the file's own build time.
        let built = jiff::Timestamp::from_millisecond(pack::open(&pack::aligned(newest)).unwrap().built_at.to_native()).unwrap().to_string();
        let index = serde_json::json!({ "format": pack::FORMAT_VERSION, "states": { "OK": {
            "seq": seq, "builtAt": built, "refreshedAt": 0,
            "full": { "file": format!("OK/full-{seq}.pack.zst"), "bytes": zst.len(), "sha256": sha256(&zst) },
            "packBytes": newest.len(), "packSha256": sha256(newest), "deltas": deltas, "kept": deltas_from,
        } } });
        std::fs::write(root.join("index.json"), serde_json::to_vec_pretty(&index).unwrap()).unwrap();
    }

    /// One state's result: code, from, to, downloaded, how.
    type Result1 = (String, i64, i64, i64, String);

    /// Whether the server answered, the note, each state's result, and the alerts raised.
    fn results(answer: &[u8]) -> (bool, String, Vec<Result1>, u32) {
        let mut a = In::new(answer).skip_ok();
        let (reached, note) = (a.u8().unwrap() == 1, a.text().unwrap().to_owned());
        for _ in 0..a.u32().unwrap() {
            a.text().unwrap();
            for _ in 0..3 {
                a.i64().unwrap();
            }
        }
        let got = (0..a.u32().unwrap())
            .map(|_| (a.text().unwrap().to_owned(), a.i64().unwrap(), a.i64().unwrap(), a.i64().unwrap(), a.text().unwrap().to_owned()))
            .collect();
        (reached, note, got, a.u32().unwrap())
    }

    fn tulsa() -> Vec<u8> {
        let mut req = Out::default();
        req.text("").u8(0).f64(36.154).f64(-95.9928).f64(25.0).u32(0).u8(1).u32(50).text("blue dream").text("");
        req.u32(1).text("productTypes").u8(0).u32(1).text("Flower");
        req.finish()
    }

    /// Milestone 12's check on a real state file (`POTHOLE_TEST_PACK`): a phone two refreshes behind catches up from
    /// a delta, its file is the server's byte for byte and its searches match a phone given the newest file outright;
    /// a saved search's new-low alert fires after the update. Then a phone further behind than the deltas takes the
    /// whole file, a server with another format is turned down, and a server that's down leaves the phone as it was.
    #[test]
    fn catches_up() {
        let Some(file) = std::env::var_os("POTHOLE_TEST_PACK") else { return };
        let raw = std::fs::read(&file).unwrap();
        let base = if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) { zstd::decode_all(&raw[..]).unwrap() } else { raw };
        let seq0 = pack::open(&pack::aligned(&base)).unwrap().seq.to_native();
        let (s1, s2) = (seq0 + 1, seq0 + 2);
        let (f1, f2) = (refreshed(&base, s1, 1.05), refreshed(&base, s2, 0.9));
        let server = tempfile::tempdir().unwrap();
        publish(server.path(), &[(seq0, &base), (s1, &f1), (s2, &f2)], &[s1, seq0]);
        // The same folder kept, to try a phone against (POTHOLE_TEST_SERVER_DIR, served as plain files).
        if let Some(keep) = std::env::var_os("POTHOLE_TEST_SERVER_DIR") {
            publish(Path::new(&keep), &[(seq0, &base), (s1, &f1), (s2, &f2)], &[s1, seq0]);
        }
        let url = serve(server.path().to_owned());

        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        phone.import(Path::new(&file)).unwrap();
        phone.profile_op(&Out::default().u8(22).text(&url).finish()).unwrap();
        // A saved search with a new-low alert, checked once so it has a best price.
        let req = tulsa();
        let mut save = Out::default();
        save.u8(8).text("Near Tulsa").u32(req.len() as u32);
        for b in &req {
            save.u8(*b);
        }
        save.text("new_low").f64(0.0);
        phone.profile_op(&save.finish()).unwrap();
        phone.profile_op(&[12]).unwrap();

        // Looking downloads nothing.
        let (reached, note, got, _) = results(&phone.update(&[0, 0, 0, 0, 0]).unwrap());
        eprintln!("look: {got:?}");
        assert!(reached && note.is_empty(), "{note}");
        assert_eq!(got[0].2 as u64, s2);
        assert!(got[0].4.ends_with("to download"));
        assert_eq!(phone.files().next().unwrap().seq.to_native(), seq0);

        let t = std::time::Instant::now();
        let (reached, note, got, alerts) = results(&phone.update(&[1, 0, 0, 0, 0]).unwrap());
        eprintln!("update in {:.1} s: {got:?}, {alerts} alerts", t.elapsed().as_secs_f64());
        assert!(reached && note.is_empty(), "{note}");
        assert_eq!(got[0], ("OK".into(), seq0 as i64, s2 as i64, got[0].3, format!("delta from {seq0}")));
        assert_eq!(phone.files().next().unwrap().seq.to_native(), s2);
        let kept = std::fs::read(dir.path().join("states").join(file_name(State::parse("OK").unwrap()))).unwrap();
        assert_eq!(sha256(&kept), sha256(&f2), "the phone's file is the server's, byte for byte");
        assert_eq!(alerts, 1, "prices fell 10%: a new low");
        let alert_list = phone.profile_op(&[13]).unwrap();
        let mut al = In::new(&alert_list).skip_ok();
        al.u32().unwrap();
        eprintln!("alert: {} / {}", al.text().unwrap(), al.text().unwrap());

        // Its searches are the newest file's.
        let fresh_dir = tempfile::tempdir().unwrap();
        let newest = fresh_dir.path().join("OK.pack");
        std::fs::write(&newest, &f2).unwrap();
        let mut fresh = Phone::open(fresh_dir.path()).unwrap();
        fresh.import(&newest).unwrap();
        let strip = |a: Vec<u8>| {
            // Leave out the search's own milliseconds (after offers and stores).
            let mut a = a;
            a[9..17].fill(0);
            a
        };
        assert_eq!(strip(phone.search(&req).unwrap()), strip(fresh.search(&req).unwrap()));

        // Up to date now.
        let (_, _, got, alerts) = results(&phone.update(&[1, 0, 0, 0, 0]).unwrap());
        assert_eq!((got[0].4.as_str(), alerts), ("up to date", 0));

        // Further behind than the deltas go: the whole file.
        publish(server.path(), &[(seq0, &base), (s1, &f1), (s2, &f2)], &[s1]);
        let behind = tempfile::tempdir().unwrap();
        let mut old = Phone::open(behind.path()).unwrap();
        old.import(Path::new(&file)).unwrap();
        old.profile_op(&Out::default().u8(22).text(&url).finish()).unwrap();
        let (_, note, got, _) = results(&old.update(&[1, 0, 0, 0, 0]).unwrap());
        assert!(note.is_empty(), "{note}");
        assert_eq!(got[0].4, "whole file");
        assert_eq!(old.files().next().unwrap().seq.to_native(), s2);

        // A state added from the server.
        let empty = tempfile::tempdir().unwrap();
        let mut new_phone = Phone::open(empty.path()).unwrap();
        new_phone.profile_op(&Out::default().u8(22).text(&url).finish()).unwrap();
        let (_, _, got, _) = results(&new_phone.update(&Out::default().u8(1).u32(1).text("OK").finish()).unwrap());
        assert_eq!((got[0].1, got[0].4.as_str()), (0, "whole file"));
        assert_eq!(new_phone.files().count(), 1);

        // The phone's own refresh: the server's number, built after the server's file. It's kept.
        let own = tempfile::tempdir().unwrap();
        let mut mine = Phone::open(own.path()).unwrap();
        let newer = own.path().join("own.pack");
        std::fs::write(&newer, refreshed(&base, s2, 0.95)).unwrap();
        mine.import(&newer).unwrap();
        mine.profile_op(&Out::default().u8(22).text(&url).finish()).unwrap();
        let (_, _, got, _) = results(&mine.update(&[1, 0, 0, 0, 0]).unwrap());
        assert_eq!(got[0].4, "up to date (the phone's own refresh is newer)");

        // A server that started over: its newest file has the number the phone's file has, but it's another file.
        // (Built after the phone's file, as a folder that started over is.)
        publish(server.path(), &[(seq0, &base), (s1, &f1), (s2, &refreshed(&base, seq0 + 2, 1.2))], &[s1, seq0]);
        let (_, note, got, _) = results(&old.update(&[1, 0, 0, 0, 0]).unwrap());
        assert!(note.is_empty(), "{note}");
        assert_eq!(got[0].4, "whole file", "same number, another file");

        // A server with files of another format.
        let index = std::fs::read_to_string(server.path().join("index.json")).unwrap();
        std::fs::write(server.path().join("index.json"), index.replacen(&format!("\"format\": {}", pack::FORMAT_VERSION), "\"format\": 2", 1)).unwrap();
        let (reached, note, got, _) = results(&old.update(&[1, 0, 0, 0, 0]).unwrap());
        assert!(reached && note.contains("format 2") && got.is_empty(), "{note}");

        // A server that's down: nothing changes, and the screen is told.
        old.profile_op(&Out::default().u8(22).text("http://127.0.0.1:9/").finish()).unwrap();
        let (reached, note, _, _) = results(&old.update(&[1, 0, 0, 0, 0]).unwrap());
        eprintln!("down: {note}");
        assert!(!reached && note.starts_with("Couldn't reach"));
        assert_eq!(old.files().next().unwrap().seq.to_native(), s2);
        assert!(progress_text().is_empty() && !RUNNING.load(Ordering::Relaxed));
    }

    /// The milestone's check on minime's own files (`POTHOLE_MINIME=1`): a phone given an older file minime still keeps
    /// catches up from minime by a delta, to the file minime lists, byte for byte.
    #[test]
    fn catches_up_from_minime() {
        if std::env::var_os("POTHOLE_MINIME").is_none() {
            return;
        }
        let get = |path: &str| {
            let url = format!("{STATES_URL}{path}");
            let res = crate::roads::block_on(crate::place::net().unwrap().download(&url, FILE_TIMEOUT)).unwrap().unwrap();
            assert!(res.ok(), "{url}: {}", res.status);
            res.body
        };
        let index: serde_json::Value = serde_json::from_slice(&get("index.json")).unwrap();
        let e = &index["states"]["OK"];
        let delta = e["deltas"].as_array().unwrap().iter().max_by_key(|d| d["from"].as_u64()).expect("minime keeps a delta");
        let from = delta["from"].as_u64().unwrap();
        let older = get(&format!("OK/full-{from}.pack.zst"));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("older.pack.zst");
        std::fs::write(&file, &older).unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        phone.import(&file).unwrap();
        assert_eq!(phone.files().next().unwrap().seq.to_native(), from);
        let (reached, note, got, _) = results(&phone.update(&[1, 0, 0, 0, 0]).unwrap());
        eprintln!("from minime: {got:?} {note}");
        assert!(reached && note.is_empty(), "{note}");
        assert_eq!(got[0].4, format!("delta from {from}"));
        assert_eq!(got[0].2 as u64, e["seq"].as_u64().unwrap());
        let kept = std::fs::read(dir.path().join("states").join(file_name(State::parse("OK").unwrap()))).unwrap();
        assert_eq!(sha256(&kept), e["packSha256"].as_str().unwrap(), "minime's file, byte for byte");
        let (_, _, got, _) = results(&phone.update(&[1, 0, 0, 0, 0]).unwrap());
        assert_eq!(got[0].4, "up to date");
    }
}
