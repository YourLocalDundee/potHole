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
    // "Boston, MA": ask for "Boston, Massachusetts" and don't lean toward the map's spot, which put Seattle's East
    // Boston Street first.
    let named = named_state(text);
    let q = named.map_or_else(|| text.to_owned(), |(base, st)| format!("{base}, {}", st.name()));
    let near = if named.is_some() { None } else { near };
    let mut params = vec![("q", q), ("limit", "6".into()), ("lang", "en".into())];
    if let Some((lat, lon)) = near {
        params.push(("lat", normalize::js::num_text(lat)));
        params.push(("lon", normalize::js::num_text(lon)));
    }
    // Keep results in the US (and nearby) so "Miami" doesn't jump to Florida first when you're in Oklahoma.
    params.push(("bbox", "-170,15,-60,72".into()));
    let qs: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", query_part(v))).collect();
    Some((false, format!("https://photon.komoot.io/api/?{}", qs.join("&"))))
}

/// A state named at the end of the text: "Boston, MA", "Portland, Maine", "Miami OK" (a code after a space). The text
/// before it and the state.
fn named_state(text: &str) -> Option<(&str, model::State)> {
    if let Some((base, last)) = text.rsplit_once(',') {
        let base = base.trim();
        return model::State::parse(last).filter(|_| !base.is_empty()).map(|st| (base, st));
    }
    let (base, last) = text.rsplit_once(' ')?;
    let base = base.trim();
    (last.len() == 2 && !base.is_empty()).then(|| model::State::parse(last)).flatten().map(|st| (base, st))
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

/// Places already found, by the typed text (and, where the lookup leans toward the map's spot, that spot to a tenth of
/// a degree): the same text again needs no request and works with no signal. Used for 90 days.
static FOUND: crate::remembered::Kept = crate::remembered::Kept::new("places_found", 300, 90);

fn kept_key(zip: bool, text: &str, near: Option<(f64, f64)>) -> String {
    let text = text.to_lowercase();
    match near.filter(|_| !zip && named_state(&text).is_none()) {
        Some((lat, lon)) => format!("{text}|{lat:.1},{lon:.1}"),
        None => text,
    }
}

fn to_kept(found: &[Place]) -> String {
    let num = |x: f64| if x.is_finite() { serde_json::json!(x) } else { Value::Null };
    let one = |p: &Place| serde_json::json!([p.label, num(p.lat), num(p.lon), num(p.bbox[0]), num(p.bbox[1]), num(p.bbox[2]), num(p.bbox[3])]);
    Value::Array(found.iter().map(one).collect()).to_string()
}

fn from_kept(text: &str) -> Option<Vec<Place>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let num = |x: &Value| x.as_f64().unwrap_or(f64::NAN);
    v.as_array()?
        .iter()
        .map(|p| Some(Place { label: p[0].as_str()?.to_owned(), lat: num(&p[1]), lon: num(&p[2]), bbox: [num(&p[3]), num(&p[4]), num(&p[5]), num(&p[6])] }))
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
        let key = kept_key(zip, normalize::js::trim(&text), near);
        if let Some(kept) = FOUND.get(std::slice::from_ref(&key)).pop().flatten().and_then(|t| from_kept(&t)) {
            found = kept;
        } else {
            let res = runtime()?.block_on(net()?.get(&url, Duration::from_millis(0))).map_err(|e| e.to_string())?;
            if res.ok() {
                found = places_in(zip, normalize::js::trim(&text), &res.json().map_err(|e| e.to_string())?);
                // The named state's places first.
                if let Some((_, st)) = named_state(normalize::js::trim(&text)) {
                    found.sort_by_key(|p| !p.label.ends_with(st.name()) && !p.label.contains(&format!("{}, ", st.name())));
                }
                if !found.is_empty() {
                    FOUND.put(vec![(key, to_kept(&found))]);
                }
            }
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

/// How long `state_at` waits for Photon.
const STATE_AT_TIMEOUT: Duration = Duration::from_secs(4);

/// `Core.stateAt`: the state a point is in (latitude, longitude), by Photon's reverse lookup, so a new phone can offer
/// its own state first. The answer: its code, or "" when none was found.
pub fn state_at(request: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = In::new(request);
    let (lat, lon) = (r.f64()?, r.f64()?);
    let url = format!("https://photon.komoot.io/reverse?lat={lat}&lon={lon}&lang=en");
    // A search waits on this when its spot is in no state on the phone: a slow answer counts as none, so the search
    // goes on (the client's own limit is 90 s).
    let net = net()?;
    let asked = runtime()?.block_on(async { tokio::time::timeout(STATE_AT_TIMEOUT, net.get(&url, Duration::from_millis(0))).await });
    let st = asked.ok().and_then(Result::ok).filter(|res| res.ok()).and_then(|res| res.json().ok().as_ref().and_then(state_in));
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
    fn kept_places() {
        assert_eq!(kept_key(true, "74354", Some((36.0, -95.0))), "74354");
        assert_eq!(kept_key(false, "Tulsa", Some((36.154, -95.9928))), "tulsa|36.2,-96.0");
        assert_eq!(kept_key(false, "Boston, MA", Some((47.6, -122.3))), "boston, ma");
        assert_eq!(kept_key(false, "Tulsa", None), "tulsa");
        let places = vec![
            Place { label: "Miami, Oklahoma".into(), lat: 36.87, lon: -94.87, bbox: [-94.9, 36.8, -94.8, 36.9] },
            Place { label: "74354 · Miami, Oklahoma".into(), lat: 36.88, lon: -94.87, bbox: [f64::NAN; 4] },
        ];
        let kept = to_kept(&places);
        assert!(!kept.contains('\t') && !kept.contains('\n'));
        let back = from_kept(&kept).unwrap();
        assert_eq!((back[0].label.as_str(), back[0].lat, back[0].lon, back[0].bbox), ("Miami, Oklahoma", 36.87, -94.87, [-94.9, 36.8, -94.8, 36.9]));
        assert!(back[1].label.starts_with("74354") && back[1].bbox.iter().all(|x| x.is_nan()));
    }

    #[test]
    fn urls_and_answers() {
        assert_eq!(url_for("7", None), None);
        assert_eq!(url_for(" 74354 ", None).unwrap(), (true, "https://api.zippopotam.us/us/74354".into()));
        let (_, u) = url_for("Miami OK", Some((36.15, -95.99))).unwrap();
        assert_eq!(u, "https://photon.komoot.io/api/?q=Miami%2C+Oklahoma&limit=6&lang=en&bbox=-170%2C15%2C-60%2C72");
        let (_, u) = url_for("Boston, MA", Some((47.6, -122.3))).unwrap();
        assert_eq!(u, "https://photon.komoot.io/api/?q=Boston%2C+Massachusetts&limit=6&lang=en&bbox=-170%2C15%2C-60%2C72");
        let (_, u) = url_for("Tulsa", Some((36.15, -95.99))).unwrap();
        assert!(u.contains("&lat=36.15"));
        assert_eq!(named_state("Main St, Springfield"), None);
        assert_eq!(named_state("123 Main St"), None);
        let zip = places_in(true, "74354", &json!({ "places": [{ "place name": "Miami", "state": "Oklahoma", "latitude": "36.88", "longitude": "-94.87" }] }));
        assert_eq!((zip[0].label.as_str(), zip[0].lat), ("74354 · Miami, Oklahoma", 36.88));
        let photon = places_in(false, "", &json!({ "features": [{ "geometry": { "coordinates": [-94.87, 36.87] },
            "properties": { "name": "Miami", "city": "Miami", "state": "Oklahoma", "extent": [-94.9, 36.9, -94.8, 36.8] } }] }));
        assert_eq!(photon[0].label, "Miami, Oklahoma");
        assert_eq!(photon[0].bbox, [-94.9, 36.8, -94.8, 36.9]);
    }
}
