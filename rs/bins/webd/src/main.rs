//! potHole in a web browser, for phones that can't install the Android app (iPhones). It runs the Android app's own
//! search (`search::search_lean`, with the app's default settings) on the same state files the app downloads: packd's
//! `states/` folder, read-only, each state unpacked once into a cache folder and memory-mapped. It gives prices, the
//! stores and their pages, and places for "Where?". No routes, trips or anything saved per person. Caddy serves it at
//! https://pothole.minijoe.dev/web/ (deploy/minime/deploy-web.sh).
//!
//! Settings: `POTHOLE_STATES` (packd's folder, `/data/states`), `POTHOLE_WEB_CACHE` (the unpacked files, `/cache`),
//! `POTHOLE_WEB_ADDR` (`0.0.0.0:8080`).

use pothole::wire::{In, Out};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, RwLock, mpsc};
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("page/index.html");
const SCRIPT: &str = include_str!("page/app.js");
const STYLE: &str = include_str!("page/app.css");

/// Connections handled at once, and searches run at once (minime has 4 cores, and its jobs keep near 80%).
const WORKERS: usize = 8;
const SEARCHES_AT_ONCE: usize = 2;
/// A search that can't start in this long is told to try again.
const SEARCH_WAIT: Duration = Duration::from_secs(15);
/// The rows a search gives (the Android app asks for 500; a phone's browser does better with fewer).
const ROWS: usize = 200;
const MAX_MILES: f64 = 100.0;
/// How often packd's index is read for newer state files.
const CHECK_EVERY: Duration = Duration::from_secs(120);

/// One state's file, unpacked and mapped.
struct Loaded {
    code: String,
    seq: u64,
    built_at: i64,
    path: PathBuf,
    map: memmap2::Mmap,
}

impl Loaded {
    fn file(&self) -> &pack::ArchivedStateFile {
        // Safety: checked with `pack::open` when it was loaded; the cache file is this program's and never written again.
        unsafe { pack::open_unchecked(&self.map) }
    }
}

impl Drop for Loaded {
    /// A newer file took its place and the last search reading this one is done.
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The states by code.
type States = RwLock<HashMap<String, Arc<Loaded>>>;

/// Lets `SEARCHES_AT_ONCE` searches run at a time.
struct Gate {
    running: Mutex<usize>,
    freed: Condvar,
}

struct Pass<'a>(&'a Gate);

impl Gate {
    fn enter(&self) -> Option<Pass<'_>> {
        let started = Instant::now();
        let mut n = self.running.lock().unwrap_or_else(|e| e.into_inner());
        while *n >= SEARCHES_AT_ONCE {
            let left = SEARCH_WAIT.checked_sub(started.elapsed())?;
            n = self.freed.wait_timeout(n, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        *n += 1;
        Some(Pass(self))
    }
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        *self.0.running.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        self.0.freed.notify_one();
    }
}

struct App {
    states: States,
    gate: Gate,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// ---- the state files ----

/// A writer that hashes what goes through it.
struct Hashing<W>(W, sha2::Sha256);

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        use sha2::Digest;
        let n = self.0.write(b)?;
        self.1.update(&b[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// Unpacks a `.pack.zst` to `to`, which it becomes only when its SHA-256 is the index's.
fn unpack(from: &Path, to: &Path, sha: &str) -> Result<(), String> {
    use sha2::Digest;
    let e = |e: std::io::Error| format!("{}: {e}", from.display());
    let part = to.with_extension("part");
    let src = std::fs::File::open(from).map_err(e)?;
    let mut out = Hashing(std::io::BufWriter::new(std::fs::File::create(&part).map_err(e)?), sha2::Sha256::new());
    let done = zstd::stream::copy_decode(src, &mut out).and_then(|()| out.flush());
    let got = format!("{:x}", out.1.finalize());
    drop(out.0);
    if let Err(err) = done {
        let _ = std::fs::remove_file(&part);
        return Err(e(err));
    }
    if got != sha {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{}: unpacked to SHA-256 {got}, the index says {sha}", from.display()));
    }
    std::fs::rename(&part, to).map_err(e)
}

fn load(code: &str, seq: u64, path: &Path) -> Result<Loaded, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // Safety: the file is this program's own, unpacked once and never written again.
    let map = unsafe { memmap2::Mmap::map(&f) }.map_err(|e| format!("{}: {e}", path.display()))?;
    let file = pack::open(&map).map_err(|e| e.0)?;
    if file.seq.to_native() != seq {
        return Err(format!("{}: sequence {}, the index says {seq}", path.display(), file.seq));
    }
    let built_at = file.built_at.to_native();
    Ok(Loaded { code: code.to_owned(), seq, built_at, path: path.to_owned(), map })
}

/// Takes in every state whose sequence in packd's index is newer than the one held. A state that fails stays as it
/// was, and is tried again next time.
fn refresh(dir: &Path, cache: &Path, states: &States) -> Result<(), String> {
    let index: Value = serde_json::from_slice(&std::fs::read(dir.join("index.json")).map_err(|e| format!("index.json: {e}"))?)
        .map_err(|e| format!("index.json: {e}"))?;
    if index["format"].as_u64() != Some(u64::from(pack::FORMAT_VERSION)) {
        return Err(format!("index.json is format {}, this build reads {}", index["format"], pack::FORMAT_VERSION));
    }
    for (code, e) in index["states"].as_object().ok_or("index.json has no states")? {
        let Some(seq) = e["seq"].as_u64() else { continue };
        if states.read().unwrap_or_else(|e| e.into_inner()).get(code).is_some_and(|l| l.seq == seq) {
            continue;
        }
        // The code names files here: only a state's own two letters.
        if model::State::parse(code).map(model::State::usps) != Some(code.as_str()) {
            continue;
        }
        let (Some(file), Some(sha)) = (e["full"]["file"].as_str(), e["packSha256"].as_str()) else { continue };
        if file.contains("..") || file.starts_with('/') {
            continue;
        }
        let path = cache.join(format!("{code}-{seq}.pack"));
        let t = Instant::now();
        let got = if path.exists() { Ok(()) } else { unpack(&dir.join(file), &path, sha) }.and_then(|()| load(code, seq, &path));
        match got {
            Ok(l) => {
                states.write().unwrap_or_else(|e| e.into_inner()).insert(code.clone(), Arc::new(l));
                eprintln!("webd: {code} {seq} ready in {:.1} s", t.elapsed().as_secs_f64());
            }
            Err(err) => {
                let _ = std::fs::remove_file(&path);
                eprintln!("webd: {code} {seq}: {err}");
            }
        }
    }
    // Files no state holds now: earlier sequences, and pieces of an unpack that was cut off.
    let held: Vec<PathBuf> = states.read().unwrap_or_else(|e| e.into_inner()).values().map(|l| l.path.clone()).collect();
    for entry in std::fs::read_dir(cache).map_err(|e| format!("{}: {e}", cache.display()))?.flatten() {
        let p = entry.path();
        if !held.contains(&p) && p.extension().is_some_and(|x| x == "pack" || x == "part") {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(())
}

// ---- the answers ----

type Params = HashMap<String, String>;

/// `%41` and `+` as the browser writes them.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = |c: u8| (c as char).to_digit(16);
                match (hex(b[i + 1]), hex(b[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn params(query: &str) -> Params {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (unescape(k), unescape(v))
        })
        .collect()
}

/// Typed text, trimmed and cut to `max` characters.
fn text(p: &Params, key: &str, max: usize) -> String {
    p.get(key).map_or(String::new(), |v| v.trim().chars().take(max).collect())
}

fn number(p: &Params, key: &str) -> Option<f64> {
    p.get(key).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
}

/// A number the JSON can hold: none for NaN.
fn fin(v: Option<f64>) -> Value {
    v.filter(|x| x.is_finite()).map_or(Value::Null, |x| json!((x * 100.0).round() / 100.0))
}

/// An answer that went wrong: its status and what to tell the person.
struct Fail(u16, String);

fn bad(m: impl Into<String>) -> Fail {
    Fail(400, m.into())
}

/// The states held, by name.
fn states_list(app: &App) -> Value {
    let held = app.states.read().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Value> = held
        .values()
        .filter_map(|l| model::State::parse(&l.code).map(|st| json!({ "code": l.code, "name": st.name(), "builtMs": l.built_at })))
        .collect();
    list.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    json!({ "states": list })
}

/// The Android app's search around a spot, with its default settings (best price, no discounts or eligibility).
fn search(app: &App, p: &Params) -> Result<Value, Fail> {
    let (Some(lat), Some(lon)) = (number(p, "lat"), number(p, "lon")) else { return Err(bad("Pick a place first.")) };
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(bad("That place isn't on the map."));
    }
    let miles = number(p, "miles").unwrap_or(25.0).clamp(0.5, MAX_MILES);
    let q = text(p, "q", 100);
    let kind = text(p, "type", 40);
    let sort = match p.get("sort").map(String::as_str) {
        Some("price") => "price",
        Some("distance") => "distance",
        Some("deal_score") => "deal_score",
        Some("price_per_100mg_thc") => "price_per_100mg_thc",
        _ => "price_per_g",
    };
    let held: Vec<Arc<Loaded>> = app.states.read().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
    let Some(l) = held.iter().find(|l| search::state_holds(l.file(), lon, lat)) else {
        return Err(bad("potHole doesn't have prices for that place yet."));
    };
    let mut filters = json!({ "minPrice": 1.0 });
    if !kind.is_empty() {
        filters["productTypes"] = json!([kind]);
    }
    if p.get("sale").is_some_and(|v| v == "1") {
        filters["onSaleOnly"] = json!(true);
    }
    let body = json!({
        "area": { "type": "Point", "coordinates": [lon, lat] },
        "travelMiles": miles,
        "q": (!q.is_empty()).then_some(&q),
        "sort": sort,
        "sortDesc": false,
        "group": p.get("group").is_some_and(|v| v == "1"),
        "limit": ROWS,
        "filters": filters,
        "priceBasis": "best",
        "lean": true,
    });
    let query: search::Query = serde_json::from_value(body).map_err(|e| bad(e.to_string()))?;
    let _pass = app.gate.enter().ok_or_else(|| Fail(503, "potHole is busy. Try again in a moment.".into()))?;
    let started = Instant::now();
    let r = search::search_lean(l.file(), &query, now_ms(), None).map_err(|e| bad(e.0))?;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let now = now_ms();
    let rows: Vec<Value> = r
        .rows
        .iter()
        .map(|it| {
            json!({
                "name": it.name, "brand": it.brand, "type": it.product_type, "size": it.label, "grams": fin(it.weight_g),
                "price": fin(Some(it.eff)), "listed": fin(Some(it.price)), "was": fin(it.original),
                "perG": fin(it.eff_ppg), "per100mg": fin(it.eff_per100), "typicalPerG": fin(it.typical_ppg),
                "thc": fin(it.thc), "thcUnit": it.thc_unit, "thcMg": fin(it.thc_mg), "deal": it.reasons,
                "store": it.store_id, "miles": fin(Some(it.miles)), "offers": it.group_offers, "stores": it.group_stores,
            })
        })
        .collect();
    let stores: serde_json::Map<String, Value> = r
        .stores
        .iter()
        .filter(|s| s.matches > 0)
        .map(|s| {
            let days = s.menu_fetched_ms.map(|t| ((now - t) as f64 / 86_400_000.0).floor());
            (s.id.to_string(), json!({ "name": s.name, "city": s.city, "lat": s.lat, "lon": s.lon, "miles": fin(Some(s.miles)), "menuDays": days }))
        })
        .collect();
    let name = model::State::parse(&l.code).map_or("", model::State::name);
    Ok(json!({
        "state": l.code, "stateName": name, "offers": r.offers, "storesMatched": r.stores_matched, "ms": ms.round(),
        "rows": rows, "stores": stores, "warnings": r.warnings,
    }))
}

/// A store's page: where it is, how to reach it, its hours and its deals.
fn store(app: &App, p: &Params) -> Result<Value, Fail> {
    let code = text(p, "st", 2).to_uppercase();
    let id: u32 = p.get("id").and_then(|v| v.parse().ok()).ok_or_else(|| bad("Which store?"))?;
    let l = app.states.read().unwrap_or_else(|e| e.into_inner()).get(&code).cloned().ok_or_else(|| bad("That state isn't here."))?;
    let v = search::store_page(l.file(), id, now_ms()).ok_or_else(|| Fail(404, "That store isn't listed any more.".into()))?;
    let deals: Vec<Value> = v["deals"]
        .as_array()
        .map(|a| a.iter().map(|d| json!({ "title": d["title"], "label": d["discountLabel"], "detail": d["detail"], "for": d["eligibility"], "weekdays": d["weekdays"] })).collect())
        .unwrap_or_default();
    Ok(json!({
        "name": v["name"], "address": v["address"], "city": v["city"], "zip": v["zip"], "phone": v["phone"],
        "website": v["website"], "lat": v["lat"], "lon": v["lon"], "openNow": v["openNow"], "status": v["status"],
        "week": v["week"], "services": v["services"], "deals": deals,
    }))
}

/// Places for typed text (a city, an address or a ZIP code), as the Android app finds them.
fn places(p: &Params) -> Result<Value, Fail> {
    let q = text(p, "q", 120);
    if q.chars().count() < 2 {
        return Ok(json!({ "places": [] }));
    }
    let mut ask = Out::default();
    ask.text(&q).u8(0);
    let answer = pothole::place::places(&ask.finish()).map_err(|e| Fail(502, format!("Places couldn't be looked up: {e}")))?;
    let mut r = In::new(&answer);
    let read = |r: &mut In| -> Result<Vec<Value>, String> {
        if r.u8()? != 0 {
            return Err(r.text()?.to_owned());
        }
        (0..r.u32()?)
            .map(|_| {
                let (label, lat, lon) = (r.text()?.to_owned(), r.f64()?, r.f64()?);
                for _ in 0..4 {
                    r.f64()?;
                }
                Ok(json!({ "label": label, "lat": lat, "lon": lon }))
            })
            .collect()
    };
    let found = read(&mut r).map_err(|e| Fail(502, format!("Places couldn't be looked up: {e}")))?;
    Ok(json!({ "places": found }))
}

// ---- HTTP ----

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

const PAGE_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; \
    frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

fn reply(s: &mut TcpStream, status: u16, kind: &str, body: &[u8], head_only: bool) {
    let policy = if kind.starts_with("text/html") { format!("content-security-policy: {PAGE_POLICY}\r\n") } else { String::new() };
    let cache = if kind.starts_with("application/json") { "no-store" } else { "no-cache" };
    let head = format!(
        "HTTP/1.1 {status} {}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\ncache-control: {cache}\r\n\
         x-content-type-options: nosniff\r\nreferrer-policy: same-origin\r\n{policy}connection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    if !head_only {
        let _ = s.write_all(body);
    }
}

fn handle(mut s: TcpStream, app: &App) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
    let mut got = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let end = loop {
        if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if got.len() > 16 * 1024 {
            return reply(&mut s, 431, "text/plain", b"too long", false);
        }
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => got.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&got[..end]).into_owned();
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or("/"));
    let head_only = method == "HEAD";
    if method != "GET" && !head_only {
        return reply(&mut s, 405, "text/plain", b"GET only", false);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let json_of = |r: Result<Value, Fail>| match r {
        Ok(v) => (200, v),
        Err(Fail(status, message)) => (status, json!({ "error": message })),
    };
    let (status, body) = match path {
        "/" | "/index.html" => return reply(&mut s, 200, "text/html; charset=utf-8", PAGE.as_bytes(), head_only),
        "/app.js" => return reply(&mut s, 200, "text/javascript; charset=utf-8", SCRIPT.as_bytes(), head_only),
        "/app.css" => return reply(&mut s, 200, "text/css; charset=utf-8", STYLE.as_bytes(), head_only),
        "/health" => (200, json!({ "states": app.states.read().unwrap_or_else(|e| e.into_inner()).len() })),
        "/api/states" => (200, states_list(app)),
        "/api/search" => json_of(search(app, &params(query))),
        "/api/store" => json_of(store(app, &params(query))),
        "/api/places" => json_of(places(&params(query))),
        _ => (404, json!({ "error": "Not here." })),
    };
    reply(&mut s, status, "application/json", body.to_string().as_bytes(), head_only);
}

fn main() {
    let dir = PathBuf::from(std::env::var("POTHOLE_STATES").unwrap_or_else(|_| "/data/states".into()));
    let cache = PathBuf::from(std::env::var("POTHOLE_WEB_CACHE").unwrap_or_else(|_| "/cache".into()));
    let addr = std::env::var("POTHOLE_WEB_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());
    if let Err(e) = std::fs::create_dir_all(&cache) {
        eprintln!("webd: {}: {e}", cache.display());
        std::process::exit(1);
    }
    let app = Arc::new(App { states: RwLock::default(), gate: Gate { running: Mutex::new(0), freed: Condvar::new() } });
    // The states come in the background: the page answers at once, and a search finds each state as it's ready.
    {
        let app = Arc::clone(&app);
        std::thread::spawn(move || {
            loop {
                if let Err(e) = refresh(&dir, &cache, &app.states) {
                    eprintln!("webd: {e}");
                }
                std::thread::sleep(CHECK_EVERY);
            }
        });
    }
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("webd: {addr}: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("webd: on {addr}");
    let (send, take) = mpsc::sync_channel::<TcpStream>(64);
    let take = Arc::new(Mutex::new(take));
    for _ in 0..WORKERS {
        let (app, take) = (Arc::clone(&app), Arc::clone(&take));
        std::thread::spawn(move || {
            loop {
                let next = take.lock().unwrap_or_else(|e| e.into_inner()).recv();
                match next {
                    Ok(s) => handle(s, &app),
                    Err(_) => return,
                }
            }
        });
    }
    for s in listener.incoming().flatten() {
        // Every worker busy and the queue full: this one is let go rather than waited on.
        let _ = send.try_send(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_text() {
        let p = params("q=blue+dream&city=Tulsa%2C%20OK&bad=%zz&end=%4");
        assert_eq!(p["q"], "blue dream");
        assert_eq!(p["city"], "Tulsa, OK");
        assert_eq!(p["bad"], "%zz");
        assert_eq!(p["end"], "%4");
        assert_eq!(text(&params("q=%20%20x%20"), "q", 100), "x");
        assert_eq!(text(&params("q=abcdef"), "q", 3), "abc");
    }

    #[test]
    fn a_search_needs_a_place() {
        let app = App { states: RwLock::default(), gate: Gate { running: Mutex::new(0), freed: Condvar::new() } };
        assert!(matches!(search(&app, &params("q=x")), Err(Fail(400, _))));
        assert!(matches!(search(&app, &params("lat=36.15&lon=-95.99")), Err(Fail(400, m)) if m.contains("doesn't have prices")));
        assert!(matches!(search(&app, &params("lat=200&lon=0")), Err(Fail(400, _))));
    }

    #[test]
    fn the_gate_lets_two_through() {
        let gate = Gate { running: Mutex::new(0), freed: Condvar::new() };
        let (a, b) = (gate.enter(), gate.enter());
        assert!(a.is_some() && b.is_some());
        drop(a);
        assert!(gate.enter().is_some());
    }

    /// A real state file when `POTHOLE_TEST_PACK` names one (a `.pack`, such as Oklahoma's from `pothole-cli pack`):
    /// searched around Tulsa as the page asks.
    #[test]
    fn searches_a_real_file() {
        let Ok(pack) = std::env::var("POTHOLE_TEST_PACK") else { return };
        let bytes = std::fs::read(&pack).expect("the test pack");
        let f = pack::open(&bytes).expect("a state file");
        let (code, seq) = (model::State::from_code(f.state).expect("a state").usps(), f.seq.to_native());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{code}-{seq}.pack"));
        std::fs::write(&path, &bytes).unwrap();
        let app = App { states: RwLock::default(), gate: Gate { running: Mutex::new(0), freed: Condvar::new() } };
        app.states.write().unwrap().insert(code.to_owned(), Arc::new(load(code, seq, &path).expect("loads")));
        let found = search(&app, &params("lat=36.154&lon=-95.993&miles=25&type=Flower")).unwrap_or_else(|f| panic!("{}", f.1));
        assert!(!found["rows"].as_array().unwrap().is_empty(), "{found}");
        let id = found["rows"][0]["store"].as_u64().unwrap();
        assert!(found["stores"][id.to_string()]["name"].is_string());
        let page = store(&app, &params(&format!("st={code}&id={id}"))).unwrap_or_else(|f| panic!("{}", f.1));
        assert!(page["name"].is_string());
    }
}
