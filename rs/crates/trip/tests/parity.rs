//! The purchase limits check: the tables and what `overLimit` and `cartWarnings` say, the same as the TypeScript on the
//! same inputs. The expected outputs are `testdata/parity/trip.json.gz`, written by `npx tsx scripts/parity-trip.ts`.

use model::{License, ProductType};
use serde_json::Value;
use std::io::Read;
use trip::limits::{self, LimitItem, LIMITS};
use trip::programs;

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testdata/parity/trip.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).expect("run scripts/parity-trip.ts first")).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn text(v: &Value) -> Option<&str> {
    v.as_str()
}

#[test]
fn tables() {
    let f = fixture();
    let want = f["limits"].as_array().unwrap();
    assert_eq!(LIMITS.len(), want.len());
    for (l, w) in LIMITS.iter().zip(want) {
        let equiv = (!w["equiv"].is_null()).then(|| (num(&w["equiv"]["concentrateG"]).unwrap(), num(&w["equiv"]["edible100mg"]).unwrap()));
        let got = (
            l.state.as_ref(), l.license.text(), l.period.as_ref(), l.flower_g, l.concentrate_g, l.edible_net_g, l.edible_mg,
            l.equiv, l.also.as_deref(), l.carry, l.text.as_ref(), l.source.as_ref(),
        );
        let expected = (
            text(&w["state"]).unwrap(), text(&w["license"]).unwrap(), text(&w["period"]).unwrap(), num(&w["flowerG"]),
            num(&w["concentrateG"]), num(&w["edibleNetG"]), num(&w["edibleMg"]), equiv, text(&w["also"]),
            w["carry"].as_bool().unwrap_or(false), text(&w["text"]).unwrap(), text(&w["source"]).unwrap(),
        );
        assert_eq!(got, expected);
    }
    for (state, note) in f["medicalOnly"].as_object().unwrap() {
        assert_eq!(limits::medical_only_note(Some(state)), text(note), "{state}");
    }
    let progs = f["programs"].as_object().unwrap();
    assert_eq!(programs::PROGRAMS.len(), progs.len());
    for (state, p) in progs {
        assert_eq!(programs::program_of(state), (text(&p["program"]).unwrap(), text(&p["note"])), "{state}");
    }
    assert_eq!(programs::program_of("ID"), ("none", None));
    assert_eq!(f["programsAsOf"], programs::PROGRAMS_AS_OF);
}

fn product_type(v: &Value) -> Option<ProductType> {
    v.as_str().and_then(ProductType::from_text)
}

#[test]
fn over_limit() {
    let f = fixture();
    let cases = f["over"].as_array().unwrap();
    let mut failed = Vec::new();
    for c in cases {
        let l = &LIMITS[c[0].as_u64().unwrap() as usize];
        let got = limits::over_limit(l, product_type(&c[1]), num(&c[2]), num(&c[3]));
        if got.as_deref() != text(&c[4]) {
            failed.push(format!("{c}: {got:?}"));
        }
    }
    for x in failed.iter().take(10) {
        eprintln!("{x}");
    }
    assert!(failed.is_empty(), "{} of {} differ", failed.len(), cases.len());
}

#[test]
fn cart_warnings() {
    let f = fixture();
    let carts = f["carts"].as_array().unwrap();
    let mut failed = Vec::new();
    for c in carts {
        let items: Vec<LimitItem> = c[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| LimitItem {
                store_id: i["storeId"].as_u64().unwrap() as u32,
                store_name: i["storeName"].as_str().unwrap().to_owned(),
                state: i["state"].as_str().map(str::to_owned),
                product_type: product_type(&i["productType"]),
                weight_g: num(&i["weightG"]),
                thc_mg: num(&i["thcMg"]),
                license: i["licenseType"].as_str().and_then(License::from_text),
            })
            .collect();
        let got = limits::cart_warnings(&LIMITS, &items);
        let want: Vec<&str> = c[1].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        if got != want {
            failed.push(format!("{}\n  rust {got:?}\n  ts   {want:?}", c[0]));
        }
    }
    for x in failed.iter().take(5) {
        eprintln!("{x}");
    }
    assert!(failed.is_empty(), "{} of {} carts differ", failed.len(), carts.len());
}
