//! The trip check: `cheapestSets`, `planRoute` and `billFor` against the TypeScript on the same cases. The expected
//! outputs are `testdata/parity/trip-plan.json.gz`, written by `npx tsx scripts/parity-trip-plan.ts`.

use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use trip::bill::{bill_for, BillItem, TaxRate};
use trip::plan::{plan_route, TripStore};
use trip::sets::{cheapest_sets, Offer};

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testdata/parity/trip-plan.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).expect("run scripts/parity-trip-plan.ts first")).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn report(failed: &[String], of: usize, what: &str) {
    for x in failed.iter().take(5) {
        eprintln!("{x}");
    }
    assert!(failed.is_empty(), "{} of {of} {what} differ", failed.len());
}

/// JSON values the same, numbers compared as numbers (the TypeScript writes 384 where Rust writes 384.0).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn opt(v: &Value) -> Option<f64> {
    v.as_f64()
}

#[test]
fn store_sets() {
    let f = fixture();
    let cases = f["sets"].as_array().unwrap();
    let mut failed = Vec::new();
    for c in cases {
        let lines: Vec<Vec<Offer>> = c["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_array().unwrap().iter().map(|o| Offer { store_id: o[0].as_u64().unwrap() as u32, price: o[1].as_f64().unwrap(), key: o[2].as_u64().unwrap() as usize }).collect())
            .collect();
        let n = |k: &str| c[k].as_u64().unwrap() as usize;
        let got = cheapest_sets(&lines, n("maxStops"), n("keep"), n("perLine"));
        let got: Vec<Value> = got
            .iter()
            .map(|s| {
                serde_json::json!({
                    "storeIds": s.store_ids, "cost": s.cost, "missing": s.missing,
                    "picks": s.picks.iter().map(|p| p.map(|p| p.key)).collect::<Vec<_>>(),
                })
            })
            .collect();
        if !same(&Value::from(got.clone()), &c["out"]) {
            failed.push(format!("maxStops {} keep {}\n  rust {}\n  ts   {}", n("maxStops"), n("keep"), Value::from(got), c["out"]));
        }
    }
    report(&failed, cases.len(), "store set lists");
}

fn matrix(v: &Value) -> Vec<Vec<Option<f64>>> {
    v.as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(opt).collect()).collect()
}

#[test]
fn plans() {
    let f = fixture();
    let cases = f["plans"].as_array().unwrap();
    let mut failed = Vec::new();
    for c in cases {
        let ids: Vec<u32> = c["ids"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect();
        let stores: HashMap<u32, TripStore> = c["stores"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                let st = TripStore {
                    name: s["name"].as_str().unwrap().to_owned(),
                    hours: normalize::hours::from_stored(&s["hours"]),
                    timezone: s["timezone"].as_str().map(str::to_owned),
                };
                (s["id"].as_u64().unwrap() as u32, st)
            })
            .collect();
        let index_of: HashMap<u32, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i + 1)).collect();
        let p = plan_route(&ids, &stores, &matrix(&c["sec"]), &matrix(&c["miles"]), &index_of, c["dwell"].as_f64().unwrap(), c["notBefore"].as_f64().unwrap());
        let got = serde_json::json!({
            "order": p.order, "driveSec": p.drive_sec, "driveMiles": p.drive_miles,
            "leaveWindow": p.leave_window.map(|(a, b)| serde_json::json!({ "from": a, "to": b.is_finite().then_some(b) })),
            "leaveAt": p.leave_at,
            "stops": p.stops.iter().map(|s| serde_json::json!({
                "storeId": s.store_id, "driveSec": s.drive_sec, "driveMiles": s.drive_miles, "arriveAt": s.arrive_at,
                "doneAt": s.done_at, "closesAt": s.closes_at, "hoursKnown": s.hours_known,
            })).collect::<Vec<_>>(),
            "problems": p.problems,
        });
        if !same(&got, &c["out"]) {
            failed.push(format!("{}\n  rust {got}\n  ts   {}", c["ids"], c["out"]));
        }
    }
    report(&failed, cases.len(), "plans");
}

#[test]
fn bills() {
    let f = fixture();
    let cases = f["bills"].as_array().unwrap();
    let mut failed = Vec::new();
    for c in cases {
        let cart: Vec<BillItem> = c["cart"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| BillItem {
                store_id: i["storeId"].as_u64().unwrap() as u32,
                store_name: i["storeName"].as_str().unwrap().to_owned(),
                city: i["city"].as_str().map(str::to_owned),
                price: i["price"].as_f64().unwrap(),
                license: i["licenseType"].as_str().map(str::to_owned),
                original_price: opt(&i["originalPrice"]),
                tax_rate: opt(&i["taxRate"]),
                tax_included: i["taxIncluded"].as_bool().unwrap_or(false),
                typical_price: opt(&i["typicalPrice"]),
            })
            .collect();
        let rates: HashMap<u32, TaxRate> = c["rates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let t = &r[1];
                (r[0].as_u64().unwrap() as u32, TaxRate {
                    all: t["all"].as_f64().unwrap(), medical: t["medical"].as_f64().unwrap(), recreational: t["recreational"].as_f64().unwrap(),
                    included: t["included"].as_bool().unwrap(), known: t["known"].as_bool().unwrap(),
                })
            })
            .collect();
        let paid: HashMap<u32, f64> = c["paid"].as_object().unwrap().iter().map(|(k, v)| (k.parse().unwrap(), v.as_f64().unwrap())).collect();
        let b = bill_for(&cart, &rates, &paid);
        let got = serde_json::json!({
            "stores": b.stores.iter().map(|s| serde_json::json!({
                "storeId": s.store_id, "storeName": s.store_name, "city": s.city, "items": s.items, "subtotal": s.subtotal,
                "tax": s.tax, "taxRate": s.tax_rate, "taxIncluded": s.tax_included, "taxUnknown": s.tax_unknown,
                "total": s.total, "paid": s.paid, "saleSavings": s.sale_savings, "typicalSavings": s.typical_savings,
            })).collect::<Vec<_>>(),
            "subtotal": b.subtotal, "tax": b.tax, "total": b.total, "paid": b.paid, "difference": b.difference,
            "saleSavings": b.sale_savings, "typicalSavings": b.typical_savings, "taxUnknown": b.tax_unknown,
        });
        if !same(&got, &c["out"]) {
            failed.push(format!("rust {got}\n  ts   {}", c["out"]));
        }
    }
    report(&failed, cases.len(), "bills");
}
