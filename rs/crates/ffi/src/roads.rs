//! The roads on the phone (`route`): drive-time areas and drive minutes for the search, and the cart's route plan.
//! Valhalla is asked in the routing plan's order, minime's first and the public server last (PLAN-NO-NODE.md
//! "Routing plan"); with no server reachable, a drive-time area falls back to a circle, as today's phone app does.

use route::{LatLon, Router};
use search::Geometry;
use std::sync::OnceLock;

/// minime's Valhalla as the phone would reach it. Caddy doesn't send this path to Valhalla yet, so today the web app
/// answers it with a page, which `route` skips (and then asks the public server first for a minute).
pub const MINIME: &str = "https://pothole.minijoe.dev/valhalla";

pub fn router() -> Result<&'static Router, String> {
    static R: OnceLock<Result<Router, String>> = OnceLock::new();
    R.get_or_init(|| Router::new(&[MINIME])).as_ref().map_err(Clone::clone)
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
        block_on(router()?.minutes_from(LatLon { lat, lon }, &to))?.map_err(|e| e.to_string())
    }
}
