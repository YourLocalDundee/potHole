//! The camera loads (`src/server/cameras.ts`, `src/server/suspected-cameras.ts`): street cameras mapped in
//! OpenStreetMap, from the Overpass API, and the spots Flock Finder suspects hold a Flock camera. Today's server fetches
//! map squares as someone looks at them; the state files carry the camera layer (PLAN-REWRITE.md "State file format"),
//! so here every state with stores is loaded ahead, a degree square at a time, each 0.25° square kept a week.
//! OSM data is ODbL ("© OpenStreetMap contributors"); Flock Finder's spots credit WiGLE as its terms ask.

use crate::{camera_cell, Store, View, CAMERA_CELL};
use model::{Camera, CameraCell, State, SuspectedCamera, Time};
use net::{Body, Net};
use normalize::js::{num_text, number, string_of};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

const OVERPASS: [&str; 2] = ["https://overpass-api.de/api/interpreter", "https://overpass.kumi.systems/api/interpreter"];
/// A square's cameras are fetched again after this long.
pub const KEEP_MS: i64 = 7 * 24 * 3_600_000;
const RELEASES: &str = "https://api.github.com/repos/simeononsecurity/flock-finder/releases?per_page=10";
/// A new Flock Finder snapshot is looked for this often.
pub const SUSPECTED_EVERY_MS: i64 = 7 * 24 * 3_600_000;

const COMPASS: [(&str, f64); 16] = [
    ("N", 0.0), ("NNE", 22.5), ("NE", 45.0), ("ENE", 67.5), ("E", 90.0), ("ESE", 112.5), ("SE", 135.0), ("SSE", 157.5),
    ("S", 180.0), ("SSW", 202.5), ("SW", 225.0), ("WSW", 247.5), ("W", 270.0), ("WNW", 292.5), ("NW", 315.0), ("NNW", 337.5),
];

/// `camera:direction` / `direction`: "45", "N", "45;135", "0-90" (the middle), ...
pub fn directions(v: Option<&str>) -> Vec<f64> {
    let Some(v) = v.filter(|v| !v.is_empty()) else { return vec![] };
    let range = regex::Regex::new(r"^([0-9]+(?:\.[0-9]+)?)\s*-\s*([0-9]+(?:\.[0-9]+)?)$").unwrap();
    v.split([';', ','])
        .map(|p| normalize::js::trim(p).to_uppercase())
        .map(|p| {
            if let Some((_, d)) = COMPASS.iter().find(|(k, _)| *k == p) {
                return *d;
            }
            if let Some(c) = range.captures(&p) {
                return ((number(&c[1]) + number(&c[2])) / 2.0) % 360.0;
            }
            let n = number(&p);
            if n.is_finite() { ((n % 360.0) + 360.0) % 360.0 } else { f64::NAN }
        })
        .filter(|n| !n.is_nan())
        .collect()
}

/// One Overpass element as a camera; its texts as they are (the caller keeps them as strings).
struct Found {
    id: u64,
    lat: f64,
    lon: f64,
    alpr: bool,
    manufacturer: Option<String>,
    operator: Option<String>,
    directions: Vec<f64>,
}

fn to_camera(el: &Value) -> Option<Found> {
    let t = el.get("tags");
    let tag = |k: &str| t.and_then(|t| t.get(k)).filter(|v| !v.is_null());
    let text = |k: &str| tag(k).map(|v| string_of(Some(v)));
    let lat = el.get("lat").filter(|v| !v.is_null()).or_else(|| el.pointer("/center/lat"))?.as_f64()?;
    let lon = el.get("lon").filter(|v| !v.is_null()).or_else(|| el.pointer("/center/lon"))?.as_f64()?;
    let kinds = format!("{} {}", text("surveillance:type").unwrap_or_default(), text("camera:type").unwrap_or_default()).to_lowercase();
    Some(Found {
        id: el.get("id")?.as_u64()?,
        lat,
        lon,
        alpr: ["alpr", "anpr", "plate"].iter().any(|k| kinds.contains(k)),
        manufacturer: text("manufacturer").or_else(|| text("brand")),
        operator: text("operator"),
        directions: directions(text("camera:direction").or_else(|| text("direction")).as_deref()),
    })
}

/// The cameras in a box (south, west, north, east), from the first Overpass server that answers.
async fn fetch_box(net: &Net, s: f64, w: f64, n: f64, e: f64) -> Result<Vec<Found>, String> {
    let bbox = format!("{},{},{},{}", num_text(s), num_text(w), num_text(n), num_text(e));
    let q = format!(r#"[out:json][timeout:25];(node["man_made"="surveillance"]({bbox});node["surveillance:type"]({bbox}););out body;"#);
    let mut last = String::from("Overpass didn't answer");
    for url in OVERPASS {
        let res = net.request(url, Body::Form(&[("data", &q)]), &[], Duration::from_secs(1)).await;
        match res {
            Ok(r) if r.ok() => match r.json() {
                Ok(j) => {
                    let mut seen = HashSet::new();
                    let els = j.get("elements").and_then(Value::as_array).cloned().unwrap_or_default();
                    return Ok(els.iter().filter_map(to_camera).filter(|c| seen.insert(c.id)).collect());
                }
                Err(err) => last = err.to_string(),
            },
            Ok(r) => last = format!("{} from {}", r.status, net::site_of(url)),
            Err(err) => last = err.to_string(),
        }
    }
    Err(last)
}

fn saved(w: &mut crate::Writer<'_>, c: &Found) -> crate::Result<Camera> {
    Ok(Camera {
        id: c.id,
        lat: c.lat,
        lon: c.lon,
        alpr: c.alpr,
        manufacturer: c.manufacturer.as_deref().map(|t| w.string(t)).transpose()?,
        operator: c.operator.as_deref().map(|t| w.string(t)).transpose()?,
        directions: c.directions.clone(),
    })
}

/// How a state's camera load went.
#[derive(Debug, Default)]
pub struct Loaded {
    pub squares: usize,
    pub fetched: usize,
    pub failed: usize,
    pub cameras: usize,
}

/// Fetches a state's camera squares that are a week old or were never fetched: a degree square at a time (16 of them
/// in one Overpass request), or one by one when a degree square's request fails.
pub async fn load_state(net: &Net, store: &Store, st: State, now: Time) -> Result<Loaded, String> {
    let e = |e: crate::Error| e.to_string();
    let mut out = Loaded::default();
    // The degree squares to fetch, each with its quarter squares in the state.
    let blocks: Vec<((i16, i16), Vec<(i16, i16)>)> = {
        let r = store.read().map_err(e)?;
        let Some(outline) = r.outline(st).map_err(e)? else { return Err(format!("{st} has no outline")) };
        let Some((s, w, n, ea)) = outline.bounds() else { return Ok(out) };
        let mut blocks = Vec::new();
        for lat in (s.floor() as i16)..=(n.floor() as i16) {
            for lon in (w.floor() as i16)..=(ea.floor() as i16) {
                let mut wanted = Vec::new();
                for dl in 0..4 {
                    for dn in 0..4 {
                        let cell = (lat * 4 + dl, lon * 4 + dn);
                        let (cs, cw) = (f64::from(cell.0) * CAMERA_CELL, f64::from(cell.1) * CAMERA_CELL);
                        // Some of the square in the state: one of nine points on it inside the outline.
                        let inside = (0..3).any(|i| (0..3).any(|j| outline.contains(cw + CAMERA_CELL * f64::from(j) / 2.0, cs + CAMERA_CELL * f64::from(i) / 2.0)));
                        if inside {
                            wanted.push(cell);
                        }
                    }
                }
                out.squares += wanted.len();
                let mut stale = Vec::new();
                for c in wanted {
                    if r.camera_cell(c).map_err(e)?.is_none_or(|x| now.0 - x.fetched_at.0 >= KEEP_MS) {
                        stale.push(c);
                    }
                }
                if !stale.is_empty() {
                    blocks.push(((lat, lon), stale));
                }
            }
        }
        blocks
    };
    for ((lat, lon), stale) in blocks {
        let (s, w) = (f64::from(lat), f64::from(lon));
        let mut got: Vec<((i16, i16), Vec<Found>)> = Vec::new();
        match fetch_box(net, s, w, s + 1.0, w + 1.0).await {
            Ok(found) => {
                // Every quarter square of the degree, so neighbouring states' squares are fresh too.
                for dl in 0..4 {
                    for dn in 0..4 {
                        got.push(((lat * 4 + dl, lon * 4 + dn), Vec::new()));
                    }
                }
                for c in found {
                    let cell = camera_cell(c.lat, c.lon);
                    if let Some((_, v)) = got.iter_mut().find(|(k, _)| *k == cell) {
                        v.push(c);
                    }
                }
            }
            Err(_) => {
                for cell in &stale {
                    let (cs, cw) = (f64::from(cell.0) * CAMERA_CELL, f64::from(cell.1) * CAMERA_CELL);
                    match fetch_box(net, cs, cw, cs + CAMERA_CELL, cw + CAMERA_CELL).await {
                        Ok(found) => got.push((*cell, found)),
                        Err(_) => out.failed += 1,
                    }
                }
            }
        }
        let mut wr = store.write().map_err(e)?;
        for (cell, found) in &got {
            let cameras = found.iter().map(|c| saved(&mut wr, c)).collect::<crate::Result<Vec<_>>>().map_err(e)?;
            if stale.contains(cell) {
                out.fetched += 1;
                out.cameras += cameras.len();
            }
            wr.put_camera_cell(*cell, &CameraCell { fetched_at: now, cameras }).map_err(e)?;
        }
        wr.commit().map_err(e)?;
    }
    Ok(out)
}

/// 12345 as "12,345" (`toLocaleString` in en-US).
fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Loads the newest Flock Finder snapshot when it's newer than the one loaded. Returns a line for the log.
pub async fn load_suspected(net: &Net, store: &Store, now: Time) -> Result<String, String> {
    let e = |e: crate::Error| e.to_string();
    let snapshot = regex::Regex::new(r"^flock-finder-snapshot-.*\.tar\.gz$").unwrap();
    let res = net.request(RELEASES, Body::None, &[("accept", "application/vnd.github+json")], Duration::from_secs(2)).await.map_err(|e| e.to_string())?;
    let releases = res.json().map_err(|e| e.to_string())?;
    let releases = releases.as_array().cloned().unwrap_or_default();
    let asset_of = |r: &Value| {
        r.get("assets").and_then(Value::as_array).and_then(|a| a.iter().find(|a| a.get("name").and_then(Value::as_str).is_some_and(|n| snapshot.is_match(n))).cloned())
    };
    let Some((rel, asset)) = releases.iter().find_map(|r| asset_of(r).map(|a| (r, a))) else {
        return Ok("suspected cameras: no Flock Finder snapshot found".into());
    };
    let tag = string_of(rel.get("tag_name"));
    if store.read().map_err(e)?.meta_text("suspected_release").map_err(e)?.as_deref() == Some(tag.as_str()) {
        // Nothing newer: counted as loaded, so it's looked for again in a week.
        let mut w = store.write().map_err(e)?;
        w.put_meta_text("suspected_loaded_at", &now.0.to_string()).map_err(e)?;
        w.commit().map_err(e)?;
        return Ok(format!("suspected cameras: {tag} already loaded"));
    }
    let name = string_of(asset.get("name"));
    let res = net.get(&string_of(asset.get("browser_download_url")), Duration::from_secs(2)).await.map_err(|e| e.to_string())?;
    if !res.ok() {
        return Err(format!("{} downloading {name}", res.status));
    }
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&res.body[..]));
    let mut geojson = None;
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.to_string_lossy().trim_start_matches("./").to_owned();
        if path == "data/flock_cameras.geojson" {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut entry, &mut text).map_err(|e| e.to_string())?;
            geojson = Some(text);
            break;
        }
    }
    let fc: Value = serde_json::from_str(&geojson.ok_or("no data/flock_cameras.geojson in the snapshot")?).map_err(|e| e.to_string())?;
    let features = fc.get("features").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut w = store.write().map_err(e)?;
    let mut seen = HashSet::new();
    let mut cams = Vec::new();
    for f in &features {
        let p = f.get("properties");
        let prop = |k: &str| p.and_then(|p| p.get(k)).filter(|v| !v.is_null());
        if prop("country").and_then(Value::as_str) != Some("US") || prop("blocked_reason").is_some_and(normalize::js::truthy) {
            continue;
        }
        let id = string_of(prop("netid"));
        // The first of a network id wins, as ON CONFLICT DO NOTHING.
        if !seen.insert(id.clone()) {
            continue;
        }
        let (Some(lon), Some(lat)) = (f.pointer("/geometry/coordinates/0").and_then(Value::as_f64), f.pointer("/geometry/coordinates/1").and_then(Value::as_f64)) else {
            continue;
        };
        // Some network names hold NUL characters.
        let ssid = prop("ssid").map(|v| string_of(Some(v)).replace('\0', "")).filter(|s| !s.is_empty());
        let c = SuspectedCamera {
            id: w.string(&id).map_err(e)?,
            lat,
            lon,
            confidence: w.string(&string_of(prop("confidence"))).map_err(e)?,
            ssid: ssid.as_deref().map(|s| w.string(s)).transpose().map_err(e)?,
            last_seen: prop("lasttime").and_then(Value::as_str).and_then(crate::save::parse_time),
        };
        cams.push((id, c));
    }
    w.replace_suspected(&cams).map_err(e)?;
    w.put_meta_text("suspected_release", &tag).map_err(e)?;
    w.put_meta_text("suspected_loaded_at", &now.0.to_string()).map_err(e)?;
    w.commit().map_err(e)?;
    Ok(format!("suspected cameras: loaded {} US spots from {tag} ({} worldwide)", thousands(cams.len()), thousands(features.len())))
}

/// A snapshot is looked for when none is loaded or the last look is a week old.
pub fn suspected_due(v: &impl View, now: Time) -> crate::Result<bool> {
    let at = v.meta_text("suspected_loaded_at")?.and_then(|t| t.parse::<i64>().ok());
    Ok(v.suspected_count()? == 0 || at.is_none_or(|t| now.0 - t >= SUSPECTED_EVERY_MS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_directions() {
        assert_eq!(directions(Some("45")), vec![45.0]);
        assert_eq!(directions(Some("N;se")), vec![0.0, 135.0]);
        assert_eq!(directions(Some("0-90")), vec![45.0]);
        assert_eq!(directions(Some("-90")), vec![270.0]);
        assert_eq!(directions(Some("400, x")), vec![40.0]);
        // Number("") is 0, as in the TypeScript.
        assert_eq!(directions(Some("45;")), vec![45.0, 0.0]);
        assert!(directions(Some("")).is_empty() && directions(None).is_empty());
    }

    #[test]
    fn overpass_elements() {
        let el = serde_json::json!({"id": 7, "lat": 36.1, "lon": -95.9, "tags": {"surveillance:type": "ALPR", "brand": "Flock Safety", "direction": "NE"}});
        let c = to_camera(&el).unwrap();
        assert!(c.alpr && c.manufacturer.as_deref() == Some("Flock Safety") && c.operator.is_none() && c.directions == vec![45.0]);
        assert!(to_camera(&serde_json::json!({"id": 8, "tags": {}})).is_none());
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(12), "12");
    }

    #[test]
    fn squares_in_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 1 << 26).unwrap();
        let mut w = store.write().unwrap();
        let cam = |id, lat, lon| Camera { id, lat, lon, alpr: false, manufacturer: None, operator: None, directions: vec![] };
        w.put_camera_cell(camera_cell(36.1, -95.9), &CameraCell { fetched_at: Time(1000), cameras: vec![cam(1, 36.1, -95.9), cam(2, 36.2, -95.8)] }).unwrap();
        let sus = |w: &mut crate::Writer<'_>, id: &str, lat, lon| {
            let c = SuspectedCamera { id: w.string(id).unwrap(), lat, lon, confidence: w.string("oui_only").unwrap(), ssid: None, last_seen: None };
            (id.to_owned(), c)
        };
        let list = vec![sus(&mut w, "a", 36.1, -95.9), sus(&mut w, "b", 36.6, -95.1), sus(&mut w, "c", -33.0, 151.0)];
        w.replace_suspected(&list).unwrap();
        w.commit().unwrap();
        let r = store.read().unwrap();
        let (cams, missing) = r.cameras_in(-96.0, 36.0, -95.85, 36.15, Time(0)).unwrap();
        assert_eq!((cams.iter().map(|c| c.id).collect::<Vec<_>>(), missing), (vec![1], 0));
        // A square fetched before `since` counts as missing.
        assert_eq!(r.cameras_in(-96.0, 36.0, -95.85, 36.15, Time(2000)).unwrap().1, 1);
        assert_eq!(r.cameras_in(-96.0, 36.0, -95.5, 36.15, Time(0)).unwrap().1, 2);
        let ids = |v: Vec<SuspectedCamera>| v.iter().map(|c| r.text(c.id).unwrap().unwrap()).collect::<Vec<_>>();
        assert_eq!(ids(r.suspected_in(-96.0, 36.0, -95.0, 37.0).unwrap()), ["a", "b"]);
        assert_eq!(ids(r.suspected_in(150.0, -34.0, 152.0, -32.0).unwrap()), ["c"]);
        assert!(suspected_due(&r, Time(0)).unwrap());
    }
}
