//! Drive times and routes from Valhalla (`src/lib/valhalla.ts`): `/sources_to_targets` (drive times from a start to many
//! stores, or between every pair), `/isochrone` (the area reachable in N minutes) and `/route` (the trip's line). The
//! servers are tried in order, minime's first and the public FOSSGIS server last (PLAN-NO-NODE.md "Routing plan"),
//! through Rust's own client (`net`).
//!
//! As in the TypeScript: a server that can't be reached, times out (30 s) or answers with a server error is skipped,
//! and the next goes first for a minute after the main one fails; a "not on this map" answer tries the next server;
//! any other refusal ("no route found") is final. A 404, or an answer that isn't a JSON object (a web page), is taken
//! as a server without Valhalla behind it and skipped.
//!
//! On the phone, its own router ([`set_local`], valhalla-mobile with the state's road tiles) is asked before any
//! server, for routes and drive times; whatever it can't answer goes to the servers as before.

use serde_json::{json, Value};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Routing on the phone itself (valhalla-mobile with a state's road tiles, PLAN-REWRITE.md "Routing and
/// navigation"): given an action ("route" or "sources_to_targets") and Valhalla's JSON request, the JSON answer, or
/// None when it has no roads for these places or failed. Asked before any server; None falls through to them.
pub type Local = Arc<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

static LOCAL: RwLock<Option<Local>> = RwLock::new(None);

/// Sets (or with None, clears) the phone's own router for every `Router`.
pub fn set_local(local: Option<Local>) {
    *LOCAL.write().unwrap() = local;
}

/// The phone's own answer for this request, when it gives a JSON object without an error.
fn ask_local(path: &str, body: &Value) -> Option<Value> {
    let action = match path {
        "/route" => "route",
        "/sources_to_targets" => "sources_to_targets",
        // valhalla-mobile has no isochrone.
        _ => return None,
    };
    let local = LOCAL.read().unwrap().clone()?;
    let text = local(action, &body.to_string())?;
    let d: Value = serde_json::from_str(&text).ok()?;
    (d.is_object() && d.get("error").is_none() && d.get("error_code").is_none()).then_some(d)
}

/// The public server, the last fallback.
pub const PUBLIC: &str = "https://valhalla1.openstreetmap.de";
const TIMEOUT: Duration = Duration::from_secs(30);
const RETRY_MAIN_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug)]
pub enum Error {
    /// No server could be reached; the text says why.
    Unreachable(String),
    /// A server answered with a refusal, such as no route found.
    Refused(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unreachable(m) | Error::Refused(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Drive times between points: seconds and miles, None where no road route was found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Matrix {
    pub sec: Vec<Vec<Option<f64>>>,
    pub miles: Vec<Vec<Option<f64>>>,
}

/// A driving route: its line as longitude, latitude pairs, and each leg's seconds and miles.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Route {
    pub line: Vec<[f64; 2]>,
    pub legs: Vec<(f64, f64)>,
}

/// Answers that mean "this server's map doesn't cover these places": the next server gets a try.
fn not_on_map(error: &str) -> bool {
    let e = error.to_lowercase();
    ["unconnected regions", "no suitable edges", "no data found"].iter().any(|w| e.contains(w))
}

pub struct Router {
    net: net::Net,
    servers: Vec<String>,
    main_down_until: Mutex<Option<Instant>>,
}

impl Router {
    /// `servers` in the order to try them; the public server is added last unless it's there already.
    pub fn new(servers: &[&str]) -> std::result::Result<Router, String> {
        let mut list: Vec<String> = servers.iter().map(|s| s.trim_end_matches('/').to_owned()).filter(|s| !s.is_empty()).collect();
        if !list.iter().any(|s| s == PUBLIC) {
            list.push(PUBLIC.to_owned());
        }
        Ok(Router { net: net::Net::new().map_err(|e| e.to_string())?, servers: list, main_down_until: Mutex::new(None) })
    }

    pub fn servers(&self) -> &[String] {
        &self.servers
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value> {
        if let Some(d) = ask_local(path, body) {
            return Ok(d);
        }
        let main = self.servers[0].clone();
        let main_down = self.main_down_until.lock().unwrap().is_some_and(|t| Instant::now() < t);
        let order: Vec<String> = if main_down && self.servers.len() > 1 {
            self.servers[1..].iter().chain(std::iter::once(&main)).cloned().collect()
        } else {
            self.servers.clone()
        };
        let mut why = String::new();
        for (i, server) in order.iter().enumerate() {
            let url = format!("{server}{path}");
            let sent = tokio::time::timeout(TIMEOUT, self.net.post_json(&url, body, &[("content-type", "application/json")], Duration::ZERO)).await;
            let failed = match sent {
                Err(_) => "timed out".to_owned(),
                Ok(Err(e)) => e.to_string(),
                Ok(Ok(res)) if res.status >= 500 || res.status == 404 => format!("answered {}", res.status),
                // A web page instead of Valhalla's JSON (minime's web app answers any path it doesn't know).
                Ok(Ok(res)) if !res.json().is_ok_and(|d| d.is_object()) => format!("not a routing server (answered {})", res.status),
                Ok(Ok(res)) => {
                    if *server == main {
                        *self.main_down_until.lock().unwrap() = None;
                    }
                    let data = res.json().unwrap_or(Value::Null);
                    if res.ok() {
                        return Ok(data);
                    }
                    let error = data["error"].as_str().map_or_else(|| res.status.to_string(), str::to_owned);
                    let message = format!("Routing server: {error}");
                    if not_on_map(&error) && i < order.len() - 1 {
                        why = message;
                        continue;
                    }
                    return Err(Error::Refused(message));
                }
            };
            if *server == main {
                *self.main_down_until.lock().unwrap() = Some(Instant::now() + RETRY_MAIN_AFTER);
            }
            why = failed;
        }
        Err(Error::Unreachable(format!("Can't reach the routing server at {} ({why}).", self.servers.join(" or "))))
    }

    /// Drive time and distance between every pair of points.
    pub async fn matrix(&self, points: &[LatLon]) -> Result<Matrix> {
        let locs: Vec<Value> = points.iter().map(|p| json!({ "lat": p.lat, "lon": p.lon })).collect();
        let d = self.post("/sources_to_targets", &json!({ "sources": locs, "targets": locs, "costing": "auto", "units": "miles" })).await?;
        Ok(matrix_of(&d))
    }

    /// Drive minutes from one point to each target, to a tenth (None where no road route was found). Targets go in
    /// batches of 99 so each request stays under the public server's 100 locations (today's TypeScript sends 400 to
    /// minime's own server, which has no such limit; the phone may be on either).
    pub async fn minutes_from(&self, from: LatLon, targets: &[LatLon]) -> Result<Vec<Option<f64>>> {
        let mut out = Vec::with_capacity(targets.len());
        for batch in targets.chunks(99) {
            let d = self
                .post("/sources_to_targets", &json!({
                    "sources": [{ "lat": from.lat, "lon": from.lon }],
                    "targets": batch.iter().map(|p| json!({ "lat": p.lat, "lon": p.lon })).collect::<Vec<_>>(),
                    "costing": "auto",
                }))
                .await?;
            let row = d["sources_to_targets"][0].as_array().cloned().unwrap_or_default();
            out.extend(row.iter().map(|c| c["time"].as_f64().map(|t| normalize::js::round(t / 6.0) / 10.0)));
        }
        Ok(out)
    }

    /// The area reachable within `minutes` of driving (up to 120) from a point: its Polygon and MultiPolygon
    /// geometries, as GeoJSON.
    pub async fn isochrone(&self, from: LatLon, minutes: f64) -> Result<Vec<Value>> {
        let d = self
            .post("/isochrone", &json!({
                "locations": [{ "lat": from.lat, "lon": from.lon }],
                "costing": "auto",
                "contours": [{ "time": minutes.min(120.0) }],
                "polygons": true,
                "denoise": 0.5,
                "generalize": 150,
            }))
            .await?;
        Ok(d["features"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| f["geometry"].clone())
            .filter(|g| matches!(g["type"].as_str(), Some("Polygon" | "MultiPolygon")))
            .collect())
    }

    /// The driving route through the points in order.
    pub async fn route(&self, points: &[LatLon]) -> Result<Route> {
        let locs: Vec<Value> = points.iter().map(|p| json!({ "lat": p.lat, "lon": p.lon, "type": "break" })).collect();
        let d = self.post("/route", &json!({ "locations": locs, "costing": "auto", "units": "miles" })).await?;
        let mut out = Route::default();
        for leg in d["trip"]["legs"].as_array().into_iter().flatten() {
            out.line.extend(decode_polyline6(leg["shape"].as_str().unwrap_or("")));
            out.legs.push((leg["summary"]["time"].as_f64().unwrap_or(0.0), leg["summary"]["length"].as_f64().unwrap_or(0.0)));
        }
        Ok(out)
    }
}

/// A `/sources_to_targets` answer as seconds and miles.
pub fn matrix_of(d: &Value) -> Matrix {
    let rows = d["sources_to_targets"].as_array().map_or(&[][..], Vec::as_slice);
    let pick = |k: &str| rows.iter().map(|r| r.as_array().into_iter().flatten().map(|c| c[k].as_f64()).collect()).collect();
    Matrix { sec: pick("time"), miles: pick("distance") }
}

/// Valhalla's 6-digit encoded polyline as longitude, latitude pairs (`decodePolyline6`).
pub fn decode_polyline6(s: &str) -> Vec<[f64; 2]> {
    let b = s.as_bytes();
    let next = |i: &mut usize| -> Option<i64> {
        let (mut shift, mut result) = (0u32, 0i64);
        loop {
            let c = i64::from(*b.get(*i)?) - 63;
            *i += 1;
            result |= (c & 0x1f) << shift;
            shift += 5;
            if c < 0x20 {
                break;
            }
        }
        Some(if result & 1 != 0 { !(result >> 1) } else { result >> 1 })
    };
    let (mut i, mut lat, mut lon) = (0usize, 0i64, 0i64);
    let mut out = Vec::new();
    while i < b.len() {
        let (Some(dlat), Some(dlon)) = (next(&mut i), next(&mut i)) else { break };
        lat += dlat;
        lon += dlon;
        out.push([lon as f64 / 1e6, lat as f64 / 1e6]);
    }
    out
}

/// With no routing server at all (the phone offline): a circle as far as about 30 mph gets in that time, a rough
/// stand-in for the road network (today's phone app does the same).
pub fn offline_isochrone(from: LatLon, minutes: f64) -> Value {
    let r = (minutes / 60.0) * 30.0 * 1609.344;
    let ring: Vec<[f64; 2]> = (0..33)
        .map(|i| {
            let a = (f64::from(i) / 32.0) * 2.0 * std::f64::consts::PI;
            [from.lon + (r * a.sin()) / (111_320.0 * (from.lat * std::f64::consts::PI / 180.0).cos()), from.lat + (r * a.cos()) / 110_540.0]
        })
        .collect();
    json!({ "type": "Polygon", "coordinates": [ring] })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The encoding `decode_polyline6` reads.
    fn encode(points: &[[f64; 2]]) -> String {
        let mut out = String::new();
        let mut put = |v: i64| {
            let mut v = if v < 0 { !(v << 1) } else { v << 1 };
            while v >= 0x20 {
                out.push((((v & 0x1f) | 0x20) + 63) as u8 as char);
                v >>= 5;
            }
            out.push((v + 63) as u8 as char);
        };
        let (mut plat, mut plon) = (0i64, 0i64);
        for p in points {
            let (lat, lon) = ((p[1] * 1e6).round() as i64, (p[0] * 1e6).round() as i64);
            put(lat - plat);
            put(lon - plon);
            (plat, plon) = (lat, lon);
        }
        out
    }

    #[test]
    fn polyline() {
        let pts = vec![[-95.992775, 36.153982], [-94.877418, 36.874481], [-94.877, 36.8745]];
        assert_eq!(decode_polyline6(&encode(&pts)), pts);
        assert!(decode_polyline6("").is_empty());
    }

    #[test]
    fn matrix_answer() {
        let d = json!({ "sources_to_targets": [[{ "time": 0, "distance": 0 }, { "time": 600, "distance": 7.5 }], [{ "time": null, "distance": null }, { "time": 0, "distance": 0 }]] });
        let m = matrix_of(&d);
        assert_eq!(m.sec, vec![vec![Some(0.0), Some(600.0)], vec![None, Some(0.0)]]);
        assert_eq!(m.miles[0][1], Some(7.5));
    }

    /// The phone's own router goes first, and anything it can't answer goes on to the servers.
    #[test]
    fn local_first() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        // Nothing listens on port 9: had a request reached the servers, it would fail or wait on the public one.
        let r = Router::new(&["http://127.0.0.1:9"]).unwrap();
        let (a, b) = (LatLon { lat: 36.8745, lon: -94.8775 }, LatLon { lat: 36.9334, lon: -94.873 });
        let line = encode(&[[-94.8775, 36.8745], [-94.873, 36.9334]]);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        set_local(Some(Arc::new(move |action: &str, body: &str| {
            seen.lock().unwrap().push(action.to_owned());
            let req: Value = serde_json::from_str(body).unwrap();
            match action {
                "route" => {
                    assert_eq!(req["locations"].as_array().unwrap().len(), 2);
                    Some(json!({ "trip": { "legs": [{ "shape": line, "summary": { "time": 420.0, "length": 4.1 } }] } }).to_string())
                }
                "sources_to_targets" => Some(json!({ "sources_to_targets": [[{ "time": 0, "distance": 0 }, { "time": 420, "distance": 4.1 }], [{ "time": 400, "distance": 4.0 }, { "time": 0, "distance": 0 }]] }).to_string()),
                _ => None,
            }
        })));
        let route = rt.block_on(r.route(&[a, b])).unwrap();
        assert_eq!(route.legs, vec![(420.0, 4.1)]);
        assert_eq!(route.line.len(), 2);
        let m = rt.block_on(r.matrix(&[a, b])).unwrap();
        assert_eq!(m.sec[0][1], Some(420.0));
        assert_eq!(*asked.lock().unwrap(), ["route", "sources_to_targets"]);
        // An error answer from the phone isn't used: the request goes on to the servers.
        set_local(Some(Arc::new(|_: &str, _: &str| Some(json!({ "error": "No suitable edges near location" }).to_string()))));
        assert!(ask_local("/route", &json!({})).is_none());
        set_local(Some(Arc::new(|_: &str, _: &str| None)));
        assert!(ask_local("/sources_to_targets", &json!({})).is_none());
        assert!(ask_local("/isochrone", &json!({})).is_none(), "valhalla-mobile has no isochrone");
        set_local(None);
    }

    #[test]
    fn map_misses() {
        assert!(not_on_map("No suitable edges near location"));
        assert!(!not_on_map("No path could be found for input"));
    }

    /// Asks the public server (set POTHOLE_LIVE=1): Miami, OK to Commerce, OK for drive times (the public server
    /// gives none in a matrix past its own distance limit: Miami to Tulsa comes back null), and to Tulsa for a route.
    #[test]
    fn live() {
        if std::env::var_os("POTHOLE_LIVE").is_none() {
            return;
        }
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        // minime's web app first, as the phone asks (it answers with a web page today, so it's skipped).
        let r = Router::new(&["https://pothole.minijoe.dev/valhalla"]).unwrap();
        let (miami, commerce, tulsa) =
            (LatLon { lat: 36.8745, lon: -94.8775 }, LatLon { lat: 36.9334, lon: -94.873 }, LatLon { lat: 36.154, lon: -95.9928 });
        let m = rt.block_on(r.matrix(&[miami, commerce])).unwrap();
        let min = m.sec[0][1].unwrap() / 60.0;
        assert!((3.0..20.0).contains(&min), "{min} min");
        let mins = rt.block_on(r.minutes_from(miami, &[commerce, tulsa])).unwrap();
        assert!(mins[0].is_some());
        // More targets than the public server takes in one request: sent in batches.
        let many = rt.block_on(r.minutes_from(miami, &[commerce; 150])).unwrap();
        assert!(many.len() == 150 && many.iter().all(Option::is_some));
        let iso = rt.block_on(r.isochrone(miami, 20.0)).unwrap();
        assert!(!iso.is_empty());
        let route = rt.block_on(r.route(&[miami, tulsa])).unwrap();
        assert!(route.line.len() > 10 && route.legs.len() == 1);
        eprintln!("{min:.0} min, {} points, {:.1} mi", route.line.len(), route.legs[0].1);
    }
}
