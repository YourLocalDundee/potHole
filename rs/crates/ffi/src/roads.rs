//! Drive times for the search and the cart's route plan (`route`), from the public routing server: the phone keeps no
//! roads of its own (app 0.6.13), and minime's Valhalla is stopped (HANDOFF.md 2026-11-20), so the phone asks the
//! public server straight away rather than first spending a request on minime's address each minute. With no
//! connection, a drive-time area falls back to a circle.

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

/// `search::Roads` through `route`.
pub struct PhoneRoads;

impl search::Roads for PhoneRoads {
    fn isochrone(&self, (lon, lat): (f64, f64), minutes: f64) -> Result<Vec<Geometry>, String> {
        let from = LatLon { lat, lon };
        let geoms = match block_on(router()?.isochrone(from, minutes))? {
            Ok(g) => g,
            Err(route::Error::Unreachable(_)) => vec![route::offline_isochrone(from, minutes)],
            Err(e) => return Err(e.to_string()),
        };
        geoms.into_iter().map(|g| serde_json::from_value(g).map_err(|e| e.to_string())).collect()
    }

    fn minutes_from(&self, (lon, lat): (f64, f64), targets: &[(f64, f64)]) -> Result<Vec<Option<f64>>, String> {
        let to: Vec<LatLon> = targets.iter().map(|&(lon, lat)| LatLon { lat, lon }).collect();
        block_on(router()?.minutes_from(LatLon { lat, lon }, &to))?.map_err(plain)
    }
}

/// A routing error in words for the screen: with no connection, just that (the phone has no roads of its own).
pub fn plain(e: route::Error) -> String {
    match e {
        route::Error::Unreachable(_) => "they need a connection, and the routing server can't be reached".into(),
        e => e.to_string(),
    }
}
