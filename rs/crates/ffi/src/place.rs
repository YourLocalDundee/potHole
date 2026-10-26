//! Finding a city, address or ZIP code to jump the map to (`src/lib/place.ts`). Places come from Photon (photon.komoot.io,
//! OpenStreetMap data); 5-digit ZIP codes from zippopotam.us. Both are free and need no key. The phone asks them through
//! Rust's own client (`net`), as the plan has every download go.

use crate::wire::{In, Out};
use serde_json::Value;
use std::sync::OnceLock;
use std::time::Duration;

/// One place: its label, point, and (for an area such as a city) its box as west, south, east, north (NaN when none).
pub struct Place {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    pub bbox: [f64; 4],
}

pub(crate) fn net() -> Result<&'static net::Net, String> {
    static NET: OnceLock<Result<net::Net, String>> = OnceLock::new();
    NET.get_or_init(|| net::Net::new().map_err(|e| e.to_string())).as_ref().map_err(Clone::clone)
}

fn runtime() -> Result<&'static tokio::runtime::Runtime, String> {
    static RT: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)
}

/// `encodeURIComponent`-style query text (what `URLSearchParams` writes, with spaces as +).
fn query_part(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The URL to ask, for typed text near an optional point: zippopotam.us for a 5-digit ZIP, Photon otherwise; none
/// for under two characters (`findPlaces`).
pub fn url_for(q: &str, near: Option<(f64, f64)>) -> Option<(bool, String)> {
    let text = normalize::js::trim(q);
    if normalize::js::len16(text) < 2 {
        return None;
    }
    if text.len() == 5 && text.bytes().all(|b| b.is_ascii_digit()) {
        return Some((true, format!("https://api.zippopotam.us/us/{text}")));
    }
    let mut params = vec![("q", text.to_owned()), ("limit", "6".into()), ("lang", "en".into())];
    if let Some((lat, lon)) = near {
        params.push(("lat", normalize::js::num_text(lat)));
        params.push(("lon", normalize::js::num_text(lon)));
    }
    // Keep results in the US (and nearby) so "Miami" doesn't jump to Florida first when you're in Oklahoma.
    params.push(("bbox", "-170,15,-60,72".into()));
    let qs: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", query_part(v))).collect();
    Some((false, format!("https://photon.komoot.io/api/?{}", qs.join("&"))))
}

/// The places in an answer from zippopotam.us (`zip`) or Photon.
pub fn places_in(zip: bool, text: &str, body: &Value) -> Vec<Place> {
    let num = |v: &Value| v.as_f64().or_else(|| v.as_str().map(normalize::js::number)).unwrap_or(f64::NAN);
    if zip {
        return body["places"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| Place {
                label: format!("{text} · {}, {}", p["place name"].as_str().unwrap_or(""), p["state"].as_str().unwrap_or("")),
                lat: num(&p["latitude"]),
                lon: num(&p["longitude"]),
                bbox: [f64::NAN; 4],
            })
            .collect();
    }
    body["features"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            let p = &f["properties"];
            let s = |k: &str| p[k].as_str().filter(|x| !x.is_empty());
            let street = [s("housenumber"), s("street")].into_iter().flatten().collect::<Vec<_>>().join(" ");
            let street = (!street.is_empty()).then_some(street);
            let name = s("name").filter(|n| Some(*n) != street.as_deref());
            let city = s("city").filter(|c| Some(*c) != s("name"));
            let mut parts: Vec<String> = Vec::new();
            for x in [name.map(str::to_owned), street, city.map(str::to_owned), s("state").map(str::to_owned), s("postcode").map(str::to_owned)]
                .into_iter()
                .flatten()
            {
                if !parts.contains(&x) {
                    parts.push(x);
                }
            }
            let c = &f["geometry"]["coordinates"];
            let e = p["extent"].as_array();
            // Photon's extent is west, north, east, south.
            let bbox = e.filter(|e| e.len() == 4).map_or([f64::NAN; 4], |e| [num(&e[0]), num(&e[3]), num(&e[2]), num(&e[1])]);
            Place { label: parts.join(", "), lat: num(&c[1]), lon: num(&c[0]), bbox }
        })
        .collect()
}

/// `Core.places`: the request is typed text, then 1 and a latitude and longitude to search near, or 0. The answer: a
/// count, then each place's label, latitude, longitude and box (west, south, east, north; NaN when none).
pub fn places(request: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = In::new(request);
    let text = r.text()?.to_owned();
    let near = if r.u8()? == 1 { Some((r.f64()?, r.f64()?)) } else { None };
    let mut found = Vec::new();
    if let Some((zip, url)) = url_for(&text, near) {
        let res = runtime()?.block_on(net()?.get(&url, Duration::from_millis(0))).map_err(|e| e.to_string())?;
        if res.ok() {
            found = places_in(zip, normalize::js::trim(&text), &res.json().map_err(|e| e.to_string())?);
        }
    }
    let mut o = Out::ok();
    o.u32(found.len() as u32);
    for p in &found {
        o.text(&p.label).f64(p.lat).f64(p.lon);
        for x in p.bbox {
            o.f64(x);
        }
    }
    Ok(o.finish())
}

/// The state a Photon reverse lookup names (its `state`, by full name or code); None when it's outside the US.
pub fn state_in(body: &Value) -> Option<model::State> {
    let name = body["features"][0]["properties"]["state"].as_str()?;
    model::State::all().find(|s| s.name().eq_ignore_ascii_case(name)).or_else(|| model::State::parse(name))
}

/// `Core.stateAt`: the state a point is in (latitude, longitude), by Photon's reverse lookup, so a new phone can offer
/// its own state first. The answer: its code, or "" when none was found.
pub fn state_at(request: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = In::new(request);
    let (lat, lon) = (r.f64()?, r.f64()?);
    let url = format!("https://photon.komoot.io/reverse?lat={lat}&lon={lon}&lang=en");
    let res = runtime()?.block_on(net()?.get(&url, Duration::from_millis(0))).map_err(|e| e.to_string())?;
    let st = if res.ok() { res.json().ok().as_ref().and_then(state_in) } else { None };
    let mut o = Out::ok();
    o.text(st.map_or("", model::State::usps));
    Ok(o.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reverse_state() {
        let body = json!({ "features": [{ "properties": { "state": "Oklahoma", "country": "United States" } }] });
        assert_eq!(state_in(&body).map(model::State::usps), Some("OK"));
        assert_eq!(state_in(&json!({ "features": [] })), None);
        assert_eq!(state_in(&json!({ "features": [{ "properties": { "state": "Ontario" } }] })), None);
    }

    #[test]
    fn urls_and_answers() {
        assert_eq!(url_for("7", None), None);
        assert_eq!(url_for(" 74354 ", None).unwrap(), (true, "https://api.zippopotam.us/us/74354".into()));
        let (_, u) = url_for("Miami OK", Some((36.15, -95.99))).unwrap();
        assert_eq!(u, "https://photon.komoot.io/api/?q=Miami+OK&limit=6&lang=en&lat=36.15&lon=-95.99&bbox=-170%2C15%2C-60%2C72");
        let zip = places_in(true, "74354", &json!({ "places": [{ "place name": "Miami", "state": "Oklahoma", "latitude": "36.88", "longitude": "-94.87" }] }));
        assert_eq!((zip[0].label.as_str(), zip[0].lat), ("74354 · Miami, Oklahoma", 36.88));
        let photon = places_in(false, "", &json!({ "features": [{ "geometry": { "coordinates": [-94.87, 36.87] },
            "properties": { "name": "Miami", "city": "Miami", "state": "Oklahoma", "extent": [-94.9, 36.9, -94.8, 36.8] } }] }));
        assert_eq!(photon[0].label, "Miami, Oklahoma");
        assert_eq!(photon[0].bbox, [-94.9, 36.8, -94.8, 36.9]);
    }
}
