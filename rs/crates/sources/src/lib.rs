//! The menu sources, one module each (`src/ingest/*.ts`): Dutchie, Weedmaps, Jane, Leafly, store websites and the
//! state license lists. Each turns a source's raw answers into `SourceStore` and `NormalizedItem`, the same as the
//! TypeScript (checked by `tests/parity.rs`).

pub mod types;

pub mod dutchie;
pub mod jane;
pub mod leafly;
pub mod registry;
pub mod websites;
pub mod weedmaps;

pub use types::{NormalizedItem, NormalizedPrice, SourceDeal, SourceStore};

use serde_json::Value;

/// An area, as `npm run ingest -- --bbox minLat,minLon,maxLat,maxLon` takes it.
pub struct Bbox {
    pub min_lat: f64,
    pub min_lon: f64,
    pub max_lat: f64,
    pub max_lon: f64,
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<net::Error> for Error {
    fn from(e: net::Error) -> Error {
        Error(e.to_string())
    }
}

/// `a ?? b ?? null`: the first value that's there and not null.
pub fn coalesce(values: &[Option<&Value>]) -> Value {
    values.iter().flatten().find(|v| !v.is_null()).map_or(Value::Null, |v| (*v).clone())
}

/// `a || b || null`: the first truthy value.
pub fn first_truthy(values: &[Option<&Value>]) -> Value {
    values.iter().flatten().find(|v| normalize::js::truthy(v)).map_or(Value::Null, |v| (*v).clone())
}

/// `new URLSearchParams(params).toString()`: application/x-www-form-urlencoded.
pub fn form_encode<K: AsRef<str>, V: AsRef<str>>(params: &[(K, V)]) -> String {
    params.iter().map(|(k, v)| format!("{}={}", form_part(k.as_ref()), form_part(v.as_ref()))).collect::<Vec<_>>().join("&")
}

fn form_part(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `encodeURIComponent`.
pub fn uri_component(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
