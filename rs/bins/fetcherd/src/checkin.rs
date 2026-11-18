//! Refresh by demand's check-in (HANDOFF.md, stage 4): phones say where home is and which pins they searched, so
//! fetcherd keeps those menus on the 12-hour cycle and fills a new pin's area right away.
//!
//! `POST /checkin` with JSON `{"profile": "<the phone's private id>", "home": {"lat", "lon", "miles"}, "pins":
//! [{"lat", "lon"}]}` (home and pins optional). The answer: `{"ok": true, "filling": N}`, N being how many sources
//! were asked to fill a new pin's area. Caddy sends `pothole.minijoe.dev/checkin` here (POTHOLE_CHECKIN).

use model::{Source, State, Time};
use serde_json::{json, Value};
use store::{Store, View};

/// A home area is at most this wide (Settings allows bigger; the refresh doesn't follow).
const MAX_HOME_MILES: f64 = 60.0;
/// A searched pin keeps this much around it in demand.
const PIN_MILES: f64 = store::PIN_MILES;
/// Pins a phone may have waiting at once (the plan's "at most 3 waiting refresh areas per profile").
const MAX_PINS: usize = 3;
/// Expired phones taken out per check-in (enough to keep up: each phone checks in every 3 hours).
const EXPIRE_PER_CHECKIN: usize = 50;
/// The sources a pin's fast fill asks, store by store (Leafly reads town pages, not boxes).
// Jane removed (Joseph, 2026-11-18): little next to the other sources.
const FILL_SOURCES: [Source; 2] = [Source::Dutchie, Source::Weedmaps];

fn now() -> Time {
    Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64)
}

/// A point inside the US's rough box.
fn point(v: &Value) -> Option<(f64, f64)> {
    let (lat, lon) = (v.get("lat")?.as_f64()?, v.get("lon")?.as_f64()?);
    ((15.0..72.0).contains(&lat) && (-170.0..-60.0).contains(&lon)).then_some((lat, lon))
}

fn state_at(v: &impl View, lat: f64, lon: f64) -> Result<Option<State>, store::Error> {
    for st in State::all() {
        if v.outline(st)?.is_some_and(|o| o.contains(lon, lat)) {
            return Ok(Some(st));
        }
    }
    Ok(None)
}

/// One check-in. Errors are the caller's fault (a bad body) or the store's.
pub fn handle(store: &Store, body: &[u8]) -> Result<Value, String> {
    let e = |e: store::Error| e.to_string();
    let v: Value = serde_json::from_slice(body).map_err(|_| "the body isn't JSON".to_string())?;
    let profile = v.get("profile").and_then(Value::as_str).unwrap_or_default();
    if !(8..=64).contains(&profile.len()) || !profile.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("a profile id of 8 to 64 letters, digits or dashes is needed".into());
    }
    let t = now();
    let since = Time(t.0 - store::DEMAND_DAYS * 86_400_000);
    let mut w = store.write().map_err(e)?;
    // Phones quiet for 14 days go; this reads only those, a few at a time.
    w.expire_demand(since, EXPIRE_PER_CHECKIN).map_err(e)?;
    let mut p = w.demand_profile(profile).map_err(e)?.unwrap_or_default();
    p.pins.retain(|pin| pin.2 >= since.0);
    if let Some(home) = v.get("home") {
        if let Some((lat, lon)) = point(home) {
            let miles = home.get("miles").and_then(Value::as_f64).unwrap_or(35.0).clamp(1.0, MAX_HOME_MILES);
            // A moved home replaces the old one at once (set_demand_profile below takes the old cells out).
            p.home = Some((lat, lon, miles));
            if let Some(st) = state_at(&w, lat, lon).map_err(e)? {
                w.put_state_use(st, t).map_err(e)?;
            }
        }
    }
    let mut filling = 0;
    for pin in v.get("pins").and_then(Value::as_array).into_iter().flatten().take(MAX_PINS) {
        let Some((lat, lon)) = point(pin) else { continue };
        let cell = store::demand_cell(lat, lon);
        // Counted for the sponsored-spot numbers (`pothole-cli searches`).
        w.add_search(t, cell, profile).map_err(e)?;
        let known = w.demand_wanted(cell).map_err(e)?;
        match p.pins.iter().position(|q| store::demand_cell(q.0, q.1) == cell) {
            Some(i) => p.pins[i].2 = t.0,
            None => {
                if p.pins.len() >= MAX_PINS {
                    if !known {
                        continue;
                    }
                    // A pin in an area already kept fresh costs nothing: it takes the oldest pin's place.
                    let oldest = (0..p.pins.len()).min_by_key(|&i| p.pins[i].2).unwrap();
                    p.pins.remove(oldest);
                }
                p.pins.push((lat, lon, t.0));
            }
        }
        let Some(st) = state_at(&w, lat, lon).map_err(e)? else { continue };
        w.put_state_use(st, t).map_err(e)?;
        // Fast fill: an area nobody wanted yet gets a one-off refresh of the pin's 25 miles, first in line.
        if !known {
            filling += fill(&mut w, st, lat, lon, t).map_err(e)?;
        }
    }
    // Sponsored spots this phone showed and had tapped since its last check-in: {"sponsor": {"273": [12, 1]}}
    // (counts only; at most 50 stores and 10,000 a store a check-in).
    if let Some(sp) = v.get("sponsor").and_then(Value::as_object) {
        for (id, n) in sp.iter().take(50) {
            let (Ok(id), Some(n)) = (id.parse::<u32>(), n.as_array()) else { continue };
            let get = |i: usize| n.get(i).and_then(Value::as_u64).unwrap_or(0).min(10_000) as u32;
            w.add_sponsor_stat(t, id, get(0), get(1)).map_err(e)?;
        }
    }
    if p.home.is_some() || !p.pins.is_empty() {
        p.last = t.0;
        w.set_demand_profile(profile, Some(&p)).map_err(e)?;
    }
    w.commit().map_err(e)?;
    Ok(json!({ "ok": true, "filling": filling }))
}

/// Asks each of `FILL_SOURCES` for the box around a pin, as a disabled area (so the schedule leaves it alone after)
/// marked requested. An identical area already there is asked again instead.
fn fill(w: &mut store::Writer, st: State, lat: f64, lon: f64, t: Time) -> Result<usize, store::Error> {
    let dlat = PIN_MILES / 69.0;
    let dlon = PIN_MILES / (69.0 * lat.to_radians().cos().max(0.2));
    // Rounded to the cell, so pins close together share one area.
    let r = |x: f64| (x * 100.0).round() / 100.0;
    let bbox = format!("{},{},{},{}", r(lat - dlat), r(lon - dlon), r(lat + dlat), r(lon + dlon));
    let args = json!({ "bbox": bbox, "inState": st.usps() }).to_string();
    let key = store::schedule::canonical(&args);
    let areas = w.areas()?;
    let mut next = areas.iter().map(|a| a.id).max().unwrap_or(0) + 1;
    let mut n = 0;
    for source in FILL_SOURCES {
        let same = areas.iter().find(|a| a.source == source && w.text(a.args).ok().flatten().is_some_and(|x| store::schedule::canonical(&x) == key));
        let mut a = match same {
            Some(a) => a.clone(),
            None => {
                let id = next;
                next += 1;
                model::RefreshArea {
                    id, source, args: w.string(&args)?, every_hours: 12.0, enabled: false, last_run_at: None,
                    requested_at: None, pass_requested_at: None, state: Some(st),
                }
            }
        };
        // Already filled in the last 12 hours: nothing to ask.
        if a.last_run_at.is_some_and(|l| t.0 - l.0 < 12 * 3_600_000) {
            continue;
        }
        a.requested_at = Some(t);
        w.put_area(&a)?;
        n += 1;
    }
    Ok(n)
}

/// The check-in listener: a minimal HTTP/1.1 server for one small POST at a time.
pub async fn serve(app: std::sync::Arc<crate::App>, addr: String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(err) => {
            eprintln!("fetcherd: no check-in on {addr}: {err}");
            return;
        }
    };
    eprintln!("fetcherd: check-ins on {addr}");
    loop {
        let Ok((mut sock, _)) = listener.accept().await else { continue };
        let app = app.clone();
        tokio::spawn(async move {
            let mut buf = Vec::with_capacity(4096);
            let mut chunk = [0u8; 4096];
            // Headers and a body of at most 16 KB, within 10 seconds.
            let read = tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    let n = sock.read(&mut chunk).await.ok()?;
                    if n == 0 {
                        return Some(());
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.len() > 16 * 1024 {
                        return None;
                    }
                    if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                        let len: usize = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:").and_then(|x| x.trim().parse().ok()))
                            .unwrap_or(0);
                        if buf.len() >= end + 4 + len {
                            return Some(());
                        }
                    }
                }
            })
            .await;
            let (status, body) = match read {
                Ok(Some(())) => {
                    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").map_or(buf.len(), |p| p + 4);
                    let first = String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == b'\r').unwrap_or(0)]).to_string();
                    if !first.starts_with("POST ") {
                        ("405 Method Not Allowed", json!({ "error": "POST a check-in" }))
                    } else {
                        let body = buf[end..].to_vec();
                        let app = app.clone();
                        match tokio::task::spawn_blocking(move || handle(&app.store, &body)).await {
                            Ok(Ok(v)) => ("200 OK", v),
                            Ok(Err(err)) => ("400 Bad Request", json!({ "error": err })),
                            Err(_) => ("500 Internal Server Error", json!({ "error": "the check-in failed" })),
                        }
                    }
                }
                _ => ("400 Bad Request", json!({ "error": "too big or too slow" })),
            };
            let body = body.to_string();
            let reply = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = sock.write_all(reply.as_bytes()).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_and_pins() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        // No outlines in a test store: the pins land in no state, so no fill, but they still count.
        let body = br#"{"profile":"test-phone-1","home":{"lat":37.2,"lon":-93.29,"miles":35},"pins":[{"lat":36.15,"lon":-95.99}]}"#;
        assert_eq!(handle(&store, body).unwrap()["ok"], true);
        let r = store.read().unwrap();
        let cells = r.demand_cells().unwrap();
        assert!(cells.contains(&store::demand_cell(37.2, -93.29)));
        assert!(cells.contains(&store::demand_cell(36.15, -95.99)));
        assert!(!cells.contains(&store::demand_cell(40.0, -100.0)));
        assert_eq!(r.demand_profile("test-phone-1").unwrap().unwrap().pins.len(), 1);
        // The pin counts as a search near Tulsa; the home doesn't.
        let searched = r.searches_since(0).unwrap();
        assert_eq!(searched.len(), 1);
        assert_eq!((searched[0].1, searched[0].2.as_str(), searched[0].3), (store::demand_cell(36.15, -95.99), "test-phone-1", 1));
        drop(r);
        let body = br#"{"profile":"test-phone-1","sponsor":{"273":[12,1],"x":[1,1]}}"#;
        assert_eq!(handle(&store, body).unwrap()["ok"], true);
        let stats = store.read().unwrap().sponsor_stats(273, 0).unwrap();
        assert_eq!(stats.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), vec![(12, 1)]);
        // A moved home replaces the old cells.
        handle(&store, br#"{"profile":"test-phone-1","home":{"lat":42.33,"lon":-83.05,"miles":10}}"#).unwrap();
        let cells = store.read().unwrap().demand_cells().unwrap();
        assert!(!cells.contains(&store::demand_cell(37.2, -93.29)));
        assert!(cells.contains(&store::demand_cell(42.33, -83.05)));
        assert!(handle(&store, br#"{"profile":"x"}"#).is_err());
    }

    #[test]
    fn shared_cells_moves_and_expiry() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let tulsa = store::demand_cell(36.15, -95.99);
        let a = br#"{"profile":"phone-aaaa","home":{"lat":36.15,"lon":-95.99,"miles":10}}"#;
        let b = br#"{"profile":"phone-bbbb","home":{"lat":36.15,"lon":-95.99,"miles":10}}"#;
        handle(&store, a).unwrap();
        handle(&store, b).unwrap();
        // One phone moves away: Tulsa stays wanted for the other, and the mover's new cells are in.
        handle(&store, br#"{"profile":"phone-aaaa","home":{"lat":42.33,"lon":-83.05,"miles":10}}"#).unwrap();
        let cells = store.read().unwrap().demand_cells().unwrap();
        assert!(cells.contains(&tulsa));
        assert!(cells.contains(&store::demand_cell(42.33, -83.05)));
        // The other moves too: Tulsa goes at once, not after 14 days.
        handle(&store, br#"{"profile":"phone-bbbb","home":{"lat":42.33,"lon":-83.05,"miles":10}}"#).unwrap();
        let cells = store.read().unwrap().demand_cells().unwrap();
        assert!(!cells.contains(&tulsa));
        // A phone quiet past the cutoff is dropped with its cells; the counts don't go below zero.
        let mut w = store.write().unwrap();
        assert_eq!(w.expire_demand(Time(now().0 + 1000), 10).unwrap(), 2);
        w.commit().unwrap();
        let r = store.read().unwrap();
        assert!(r.demand_cells().unwrap().is_empty());
        assert!(r.demand_profile("phone-aaaa").unwrap().is_none());
    }

    #[test]
    fn pins_capped_per_phone() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        for lat in [33.0, 34.0, 35.0, 36.0, 37.0] {
            let body = format!(r#"{{"profile":"phone-pins","pins":[{{"lat":{lat},"lon":-97.0}}]}}"#);
            handle(&store, body.as_bytes()).unwrap();
        }
        let r = store.read().unwrap();
        assert_eq!(r.demand_profile("phone-pins").unwrap().unwrap().pins.len(), MAX_PINS);
        assert!(!r.demand_cells().unwrap().contains(&store::demand_cell(37.0, -97.0)));
    }
}
