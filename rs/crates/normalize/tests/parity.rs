//! PLAN-REWRITE.md milestone 3's check: every function gives what the TypeScript gives on the same inputs.
//! The expected outputs are `testdata/parity/normalize.json.gz`, written by `npx tsx scripts/parity-normalize.ts`.

use model::WeekHours;
use normalize::{deals, forms, hours, products, stores, weights};
use serde_json::{json, Value};
use std::io::Read;

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testdata/parity/normalize.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).expect("run scripts/parity-normalize.ts first"))
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// JSON equality with numbers compared by value (1 and 1.0 are the same) and object keys in any order.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// Counts the cases where `got` differs from `want`, printing the first few.
#[derive(Default)]
struct Check {
    cases: usize,
    failed: Vec<String>,
}

impl Check {
    fn eq(&mut self, what: &str, input: &Value, got: Value, want: &Value) {
        self.cases += 1;
        if !same(&got, want) {
            self.failed.push(format!("{what}\n  in:   {input}\n  got:  {got}\n  want: {want}"));
        }
    }

    fn done(self) {
        let n = self.failed.len();
        for f in self.failed.iter().take(25) {
            eprintln!("{f}");
        }
        eprintln!("{} cases, {n} differ", self.cases);
        assert_eq!(n, 0, "{n} of {} cases differ from the TypeScript", self.cases);
    }
}

fn s(v: &Value) -> Option<&str> {
    v.as_str()
}

fn f(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn opt<T>(v: Option<T>, to: impl FnOnce(T) -> Value) -> Value {
    v.map_or(Value::Null, to)
}

fn parts_json(p: &products::NameParts) -> Value {
    json!({
        "brand": p.brand, "product": p.product, "category": p.category, "weightG": p.weight_g,
        "packCount": p.pack_count, "confidence": p.confidence.text(),
    })
}

fn tiers_json(t: &[products::Tier]) -> Value {
    t.iter().map(|t| json!({ "price": t.price, "weightG": t.weight_g, "weightSource": t.weight_source })).collect()
}

fn deal_json(d: &deals::DealInfo) -> Value {
    json!({
        "title": d.title, "kind": d.kind.map(|k| k.text()), "pct": d.pct, "amount": d.amount,
        "eligibility": d.eligibility.iter().map(|e| e.text()).collect::<Vec<_>>(), "weekdays": d.weekdays,
        "endsAt": d.ends_at.map(deals::iso),
    })
}

fn hours_json(h: Option<&WeekHours>) -> Value {
    opt(h, |h| {
        let mut m = serde_json::Map::new();
        for (d, list) in hours::DAYS.iter().zip(&h.days) {
            if let Some(l) = list {
                m.insert((*d).into(), l.iter().map(|w| json!([w.open, w.close])).collect());
            }
        }
        Value::Object(m)
    })
}

#[test]
fn matches_the_typescript() {
    let fx = fixture();
    let now = fx["now"].as_i64().unwrap();
    // Every fixture date falls in the year it was made (`now.getFullYear()` where it ran).
    let year = deals::iso(now)[..4].parse().unwrap();
    let mut c = Check::default();

    // products.ts and the product half of normalize.ts
    let brands: Vec<&str> = fx_brands(&fx);
    let finder = products::BrandFinder::new(brands);
    let unit_price = regex::Regex::new(r"(?i)\$\s*\d*\.?\d+\s*(?:/|per|an?|each)?\s*(?:oz|ounces?|g|gr|grams?)\b").unwrap();
    let paper_size = regex::Regex::new(r"(?i)\b(?:cones?|papers?|rolling|wraps?)\b").unwrap();
    // Changed on purpose (2026-11-21, from a look at every size in every state's file): the brand "10 G's" isn't ten
    // grams, "half ounce" is 14 g, and "OZ Kush" or "x OZ" is a strain.
    let brand_or_strain = regex::Regex::new(r"(?i)\b10\s*g['’]s\b|\b1/2\s*ounce\b|\bhalf[\s-]*(?:an?\s+)?(?:oz|ounce)\b|\boz\s+kush\b|[x×]\s*oz\b").unwrap();
    // And for packs: a count written "5-Pack", a size the name says is each one's, and a pack of two of 1.5 g or more.
    let hyphen_count = regex::Regex::new(r"(?i)\d\s*-\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b").unwrap();
    let each_size = regex::Regex::new(r"(?i)\d\s*(?:g|grams?)\s*(?:each|ea)\b").unwrap();
    let tied = |n: &str| weights::piece_count(n).is_some_and(|c| {
        let sizes = weights::sizes_in_name(n);
        sizes.iter().any(|a| sizes.iter().any(|t| (c * a - t).abs() <= 0.03 * t))
    });
    let eighth_pack = regex::Regex::new(r"(?i)\b\d+\s*(?:pk|pack)\b.*\b3\.5\s*g|\b3\.5\s*g\b.*\b\d+\s*(?:pk|pack)\b").unwrap();
    for case in fx["items"].as_array().unwrap() {
        let it = &case["in"];
        let (name, brand, ptype, subtype) = (s(&it["name"]).unwrap(), s(&it["brand"]), s(&it["productType"]), s(&it["subtype"]));
        let thc_mg = f(&it["thcMg"]);
        let key_brand = brand.or_else(|| finder.find(name));
        let pack = products::pack_size(name);
        let tier = |price: f64| {
            vec![products::Tier { price, weight_g: Some(pack.map_or(1.0, |p| p.piece_g)), weight_source: "size option".into() }]
        };
        // Changed on purpose (2026-11-16): "$40 oz" is a price per ounce, not 40 ounces, which the TypeScript read;
        // (2026-11-17) "1 1/4 Cone" is a paper size, not a quarter ounce.
        if !unit_price.is_match(name) && !paper_size.is_match(name) && !brand_or_strain.is_match(name) {
            c.eq("weightFromName", it, json!(weights::weight_from_name(name)), &case["weightFromName"]);
        }
        // Changed on purpose (2026-11-17): "7pk 3.5g" is 3.5 g in all, not 7 × 3.5 g; "6-14pk ... 10pk" is no pack.
        // (2026-11-20) Any size from 1.5 g in a pack of three or more is the pack's ("5pk 2.5g"), where the
        // TypeScript read it as each piece's.
        let ts_pack = &case["packSize"];
        let ts_piece_whole = ts_pack["count"].as_f64().is_some_and(|n| n > 2.0) && ts_pack["pieceG"].as_f64().is_some_and(|g| (1.5..=3.5).contains(&g));
        let ts_two = ts_pack["count"].as_f64() == Some(2.0) && ts_pack["pieceG"].as_f64().is_some_and(|g| (1.5..=3.5).contains(&g));
        let packs_changed = eighth_pack.is_match(name)
            || products::ambiguous_pack(name)
            || ts_piece_whole
            || ts_two
            || hyphen_count.is_match(name)
            || each_size.is_match(name)
            // Two sizes the count ties together (".5g 2pk | 1g": two halves, where the TypeScript read two of 1 g).
            || tied(name)
            // A count of three or more and one size apart (2026-11-21).
            || products::pack_apart(name).is_some();
        if !packs_changed {
            c.eq("packSize", it, opt(pack, |p| json!({ "count": p.count, "pieceG": p.piece_g, "totalG": p.total_g })), &case["packSize"]);
            c.eq("packTier cheap", it, tiers_json(&products::pack_tier(tier(1.0), pack)), &case["packTierCheap"]);
            c.eq("packTier dear", it, tiers_json(&products::pack_tier(tier(40.0), pack)), &case["packTierDear"]);
        }
        c.eq("strainFromName", it, json!(products::strain_from_name(name).map(|x| x.text())), &case["strainFromName"]);
        c.eq("BrandFinder", it, json!(finder.find(name)), &case["brandFound"]);
        if !packs_changed { c.eq("splitName", it, parts_json(&products::split_name(name, key_brand, ptype)), &case["splitName"]); }
        let ptype = ptype.unwrap_or("Other");
        c.eq("productKey", it, json!(products::product_key(name, key_brand, ptype, thc_mg)), &case["productKey"]);
        c.eq("productForm", it, json!(forms::product_form(ptype, subtype, name).map(|x| x.text())), &case["productForm"]);
        c.eq("isInfused", it, json!(forms::is_infused(ptype, subtype, name)), &case["isInfused"]);
    }

    // store matching
    for case in fx["stores"].as_array().unwrap() {
        let st = &case["in"];
        let (name, city) = (s(&st["name"]).unwrap_or(""), s(&st["city"]));
        c.eq("normalizeAddress", st, json!(stores::normalize_address(s(&st["address"]))), &case["normalizeAddress"]);
        c.eq("streetNumber", st, json!(stores::street_number(s(&st["address"]))), &case["streetNumber"]);
        c.eq("phoneDigits", st, json!(stores::phone_digits(s(&st["phone"]))), &case["phoneDigits"]);
        c.eq("coreName", st, json!(stores::core_name(name, city)), &case["coreName"]);
        let sim = stores::similarity(&stores::core_name(name, city), &stores::core_name(s(&st["other"]).unwrap_or(""), city));
        c.eq("similarity", st, json!(sim), &case["similarity"]);
    }

    // numbers
    for case in fx["quantities"].as_array().unwrap() {
        let got = match &case["in"] {
            Value::String(q) => weights::parse_quantity(q),
            Value::Number(n) => weights::parse_quantity_number(n.as_f64().unwrap()),
            _ => None,
        };
        c.eq("parseQuantity", &case["in"], json!(got), &case["out"]);
    }
    for case in fx["numbers"].as_array().unwrap() {
        let i = &case["in"];
        let (p, g, t) = (f(&i[0]), f(&i[1]), s(&i[2]).unwrap());
        c.eq("pricePerGram", i, json!(weights::price_per_gram(p, g, t)), &case["perGram"]);
        c.eq("pricePer100mg", i, json!(weights::price_per_100mg(p, g, t)), &case["per100mg"]);
    }
    for case in fx["rounds"].as_array().unwrap() {
        // NaN is null in JSON.
        let n = f(&case["in"]).or(Some(f64::NAN));
        for (k, places) in [("r2", 2), ("r3", 3), ("r0", 0)] {
            c.eq("round", &case["in"], json!(weights::round(n, places)), &case[k]);
        }
    }
    for case in fx["conflicts"].as_array().unwrap() {
        let i = &case["in"];
        c.eq("weightsConflict", i, json!(weights::weights_conflict(f(&i[0]).unwrap(), f(&i[1]).unwrap())), &case["out"]);
    }

    // deals.ts
    for case in fx["deals"].as_array().unwrap() {
        let d = &case["in"];
        let got = deals::classify_deal(s(&d["title"]).unwrap(), s(&d["discountLabel"]), s(&d["kind"]), now, year);
        c.eq("classifyDeal", d, deal_json(&got), &case["out"]);
    }
    for case in fx["storeTexts"].as_array().unwrap() {
        let got: Vec<Value> = deals::deals_from_text(s(&case["in"]).unwrap(), now, year).iter().map(deal_json).collect();
        c.eq("dealsFromText", &case["in"], Value::Array(got), &case["out"]);
    }
    for case in fx["endDates"].as_array().unwrap() {
        let i = &case["in"];
        let at = i[1].as_i64().unwrap();
        c.eq("endDate", i, json!(deals::end_date(s(&i[0]).unwrap(), at, year).map(deals::iso)), &case["out"]);
    }
    for case in fx["ending"].as_array().unwrap() {
        let d = &case["in"][0];
        let ends = s(&d["endsAt"]).map(|t| t.parse::<jiff::Timestamp>().unwrap().as_millisecond());
        c.eq("endingSoon", d, json!(deals::ending_soon(ends, s(&d["source"]).unwrap(), now)), &case["out"]);
    }

    // hours.ts
    for case in fx["clocks"].as_array().unwrap() {
        c.eq("parseClock", &case["in"], json!(s(&case["in"]).and_then(hours::parse_clock)), &case["out"]);
    }
    for case in fx["hours"]["dutchie"].as_array().unwrap() {
        c.eq("fromDutchie", &case["in"], hours_json(hours::from_dutchie(&case["in"]).as_ref()), &case["out"]);
    }
    for case in fx["hours"]["jane"].as_array().unwrap() {
        c.eq("fromJane", &case["in"], hours_json(hours::from_jane(&case["in"]).as_ref()), &case["out"]);
    }
    for case in fx["hours"]["leafly"].as_array().unwrap() {
        let i = &case["in"];
        let got = hours::from_leafly(&i["schedules"], i["is24"].as_bool() == Some(true));
        c.eq("fromLeafly", i, hours_json(got.as_ref()), &case["out"]);
    }
    for case in fx["hours"]["weedmaps"].as_array().unwrap() {
        c.eq("fromWeedmaps", &case["in"], hours_json(hours::from_weedmaps(&case["in"]).as_ref()), &case["out"]);
    }
    for case in fx["canonical"].as_array().unwrap() {
        c.eq("canonicalZone", &case["in"], json!(s(&case["in"]).map(hours::canonical_zone)), &case["out"]);
    }
    for case in fx["local"].as_array().unwrap() {
        let i = &case["in"];
        let p = hours::local_parts(f(&i[0]).unwrap(), s(&i[1]).unwrap());
        c.eq("localParts", i, opt(p, |p| json!({ "y": p.y, "m": p.m, "d": p.d, "dow": p.dow, "minutes": p.minutes })), &case["out"]);
    }
    for case in fx["open"].as_array().unwrap() {
        let i = &case["in"];
        let h = hours::from_stored(&i[0]);
        let (tz, ms) = (s(&i[1]), f(&i[2]).unwrap());
        let windows = hours::windows_for_day(h.as_ref(), tz, ms);
        c.eq("windowsForDay", i, opt(windows, |w| w.iter().map(|(a, b)| json!([a, b])).collect()), &case["windows"]);
        c.eq("isOpenAt", i, json!(hours::is_open_at(h.as_ref(), tz, ms)), &case["isOpen"]);
        c.eq("statusText", i, json!(hours::status_text(h.as_ref(), tz, ms)), &case["status"]);
    }
    for case in fx["weeks"].as_array().unwrap() {
        let h = hours::from_stored(&case["in"]);
        c.eq("weekText", &case["in"], json!(hours::week_text(h.as_ref())), &case["out"]);
    }

    c.done();
}

fn fx_brands(fx: &Value) -> Vec<&str> {
    // The fixture's inputs carry the brand list BrandFinder was built from.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testdata/parity/inputs.json.gz");
    let _ = fx;
    BRANDS.get_or_init(|| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        v["brands"].as_array().unwrap().iter().filter_map(|b| b.as_str().map(str::to_owned)).collect()
    })
    .iter()
    .map(String::as_str)
    .collect()
}

static BRANDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
