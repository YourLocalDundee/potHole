//! Refresh by demand's check-in (HANDOFF.md, stage 4): phones say where home is and which pins they searched, so
//! fetcherd keeps those menus on the 12-hour cycle and fills a new pin's area right away.
//!
//! `POST /checkin` with JSON `{"profile": "<the phone's private id>", "home": {"lat", "lon", "miles"}, "pins":
//! [{"lat", "lon"}]}` (home and pins optional). The answer: `{"ok": true, "filling": N}`, N being how many sources
//! were asked to fill a new pin's area. Caddy sends `pothole.minijoe.dev/checkin` here (POTHOLE_CHECKIN).

use model::{Source, State, Time};
use serde_json::{json, Value};
use store::{DemandKind, Store, View};

/// A home area is at most this wide (Settings allows bigger; the refresh doesn't follow).
const MAX_HOME_MILES: f64 = 60.0;
/// A searched pin keeps this much around it in demand.
const PIN_MILES: f64 = store::PIN_MILES;
/// Pins a phone may have waiting at once (the plan's "at most 3 waiting refresh areas per profile").
const MAX_PINS: usize = 3;
/// The sources a pin's fast fill asks, store by store (Leafly reads town pages, not boxes).
const FILL_SOURCES: [Source; 3] = [Source::Dutchie, Source::Weedmaps, Source::Jane];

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
    if let Some(home) = v.get("home") {
        if let Some((lat, lon)) = point(home) {
            let miles = home.get("miles").and_then(Value::as_f64).unwrap_or(35.0).clamp(1.0, MAX_HOME_MILES);
            // A moved home replaces the old one; cells nobody checked in for in 14 days go too.
            w.clear_demand(DemandKind::Home, profile, since).map_err(e)?;
            for cell in store::demand_cells_around(lat, lon, miles) {
                w.put_demand(cell, DemandKind::Home, profile, t).map_err(e)?;
            }
            if let Some(st) = state_at(&w, lat, lon).map_err(e)? {
                w.put_state_use(st, t).map_err(e)?;
            }
        }
    }
    let mut filling = 0;
    for pin in v.get("pins").and_then(Value::as_array).into_iter().flatten().take(MAX_PINS) {
        let Some((lat, lon)) = point(pin) else { continue };
        let cell = store::demand_cell(lat, lon);
        let known = w.demand_cells(since).map_err(e)?.contains(&cell);
        if !known && w.demand_pins_of(profile, since).map_err(e)? >= MAX_PINS {
            continue;
        }
        w.put_demand(cell, DemandKind::Pin, profile, t).map_err(e)?;
        let Some(st) = state_at(&w, lat, lon).map_err(e)? else { continue };
        w.put_state_use(st, t).map_err(e)?;
        // Fast fill: an area nobody wanted yet gets a one-off refresh of the pin's 25 miles, first in line.
        if !known {
            filling += fill(&mut w, st, lat, lon, t).map_err(e)?;
        }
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
        let since = Time(now().0 - 1000);
        let cells = r.demand_cells(since).unwrap();
        assert!(cells.contains(&store::demand_cell(37.2, -93.29)));
        assert!(cells.contains(&store::demand_cell(36.15, -95.99)));
        assert!(!cells.contains(&store::demand_cell(40.0, -100.0)));
        assert_eq!(r.demand_pins_of("test-phone-1", since).unwrap(), 1);
        drop(r);
        // A moved home replaces the old cells.
        handle(&store, br#"{"profile":"test-phone-1","home":{"lat":42.33,"lon":-83.05,"miles":10}}"#).unwrap();
        let cells = store.read().unwrap().demand_cells(since).unwrap();
        assert!(!cells.contains(&store::demand_cell(37.2, -93.29)));
        assert!(cells.contains(&store::demand_cell(42.33, -83.05)));
        assert!(handle(&store, br#"{"profile":"x"}"#).is_err());
    }
}
