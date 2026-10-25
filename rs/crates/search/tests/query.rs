//! The free-text check: `search::query::parse` gives what `parseQuery` gives on the same typed searches. The expected
//! outputs are `testdata/parity/query.json.gz`, written by `npx tsx scripts/parity-query.ts`.

use serde_json::Value;
use std::io::Read;

/// JSON equality with numbers compared by value (1 and 1.0 are the same) and object keys in any order.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

#[test]
fn parse_query() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testdata/parity/query.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).expect("run scripts/parity-query.ts first")).read_to_string(&mut text).unwrap();
    let cases: Vec<(String, Value)> = serde_json::from_str(&text).unwrap();
    let mut failed = Vec::new();
    for (q, want) in &cases {
        let got = serde_json::to_value(search::query::parse(q)).unwrap();
        if !same(&got, want) {
            failed.push(format!("{q:?}\n  rust {got}\n  ts   {want}"));
        }
    }
    for f in failed.iter().take(15) {
        eprintln!("{f}");
    }
    assert!(failed.is_empty(), "{} of {} searches differ", failed.len(), cases.len());
    eprintln!("{} searches, all the same", cases.len());
}
