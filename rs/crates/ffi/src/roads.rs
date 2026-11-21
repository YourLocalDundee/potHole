//! Drive times for the search and the cart's route plan (`route`), from the public routing server: the phone keeps no
//! roads of its own (app 0.6.13), and minime's Valhalla is stopped (HANDOFF.md 2026-11-20), so the phone asks the
//! public server straight away rather than first spending a request on minime's address each minute. With no
//! connection, a drive-time area falls back to a circle.

use crate::remembered::Kept;
use route::{LatLon, Router};
use search::Geometry;
use std::sync::OnceLock;

pub fn router() -> Result<&'static Router, String> {
    static R: OnceLock<Result<Router, String>> = OnceLock::new();
    R.get_or_init(|| Router::new(&[])).as_ref().map_err(Clone::clone)
}

pub fn block_on<T>(f: impl std::future::Future<Output = T>) -> Result<T, String> {
    static RT: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
    let rt = RT
        .get_or_init(|| tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)?;
    Ok(rt.block_on(f))
}

/// Drive minutes already asked for, by start and store (the start to about 11 m, so the same pin or the same home
/// asks once): a repeat search adds no request. Roads change slowly, so an answer is used for 30 days.
static MINUTES: Kept = Kept::new("drive_minutes", 20_000, 30);
/// Drive-time areas already asked for, by start and minutes.
static AREAS: Kept = Kept::new("drive_areas", 60, 30);

fn e4(x: f64) -> i64 {
    (x * 1e4).round() as i64
}

fn e5(x: f64) -> i64 {
    (x * 1e5).round() as i64
}

/// `search::Roads` through `route`, asking the server only for what isn't kept.
pub struct PhoneRoads;

impl search::Roads for PhoneRoads {
    fn isochrone(&self, (lon, lat): (f64, f64), minutes: f64) -> Result<Vec<Geometry>, String> {
        let from = LatLon { lat, lon };
        let key = format!("{},{},{}", e4(lat), e4(lon), (minutes * 10.0).round() as i64);
        let parse = |v: Vec<serde_json::Value>| v.into_iter().map(|g| serde_json::from_value(g).map_err(|e| e.to_string())).collect();
        let kept = AREAS.get(std::slice::from_ref(&key)).pop().flatten();
        if let Some(kept) = kept.and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok()) {
            return parse(kept);
        }
        let geoms = match block_on(router()?.isochrone(from, minutes))? {
            Ok(g) => {
                AREAS.put(vec![(key, serde_json::Value::Array(g.clone()).to_string())]);
                g
            }
            // With no connection: a circle, which isn't kept.
            Err(route::Error::Unreachable(_)) => vec![route::offline_isochrone(from, minutes)],
            Err(e) => return Err(e.to_string()),
        };
        parse(geoms)
    }

    fn minutes_from(&self, (lon, lat): (f64, f64), targets: &[(f64, f64)]) -> Result<Vec<Option<f64>>, String> {
        let keys: Vec<String> = targets.iter().map(|&(tlon, tlat)| format!("{},{}>{},{}", e4(lat), e4(lon), e5(tlat), e5(tlon))).collect();
        // A kept "-" is a store no road route reaches.
        let mut out: Vec<Option<Option<f64>>> = MINUTES.get(&keys).into_iter().map(|a| a.map(|t| t.parse::<f64>().ok())).collect();
        let missing: Vec<usize> = (0..targets.len()).filter(|&i| out[i].is_none()).collect();
        if !missing.is_empty() {
            let to: Vec<LatLon> = missing.iter().map(|&i| LatLon { lat: targets[i].1, lon: targets[i].0 }).collect();
            let got = block_on(router()?.minutes_from(LatLon { lat, lon }, &to))?.map_err(plain)?;
            if got.len() != to.len() {
                return Err("the routing server's answer was short".into());
            }
            MINUTES.put(missing.iter().zip(&got).map(|(&i, m)| (keys[i].clone(), m.map_or("-".to_owned(), |m| m.to_string()))).collect());
            for (&i, m) in missing.iter().zip(got) {
                out[i] = Some(m);
            }
        }
        Ok(out.into_iter().map(Option::flatten).collect())
    }
}

/// A routing error in words for the screen: with no connection, just that (the phone has no roads of its own).
pub fn plain(e: route::Error) -> String {
    match e {
        route::Error::Unreachable(_) => "they need a connection, and the routing server can't be reached".into(),
        e => e.to_string(),
    }
}
