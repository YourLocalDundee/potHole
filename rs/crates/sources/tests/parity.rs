//! PLAN-REWRITE.md milestone 4's offline check: each adapter turns the same raw answers into the same stores, deals
//! and menu items as the TypeScript. Fixtures: `pothole-cli capture <source> BBOX testdata/parity/<source>-raw.json.gz`,
//! then `npx tsx scripts/parity-sources.ts`.

use normalize::products::BrandFinder;
use serde_json::Value;
use std::io::Read;

fn read(file: &str) -> Option<Value> {
    let path = format!("{}/../../../testdata/parity/{file}", env!("CARGO_MANIFEST_DIR"));
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).ok()?).read_to_string(&mut text).unwrap();
    Some(serde_json::from_str(&text).unwrap())
}

/// JSON equality with numbers compared by value and object keys in any order.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

/// The first place two values differ, as a path.
fn diff(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                let (v, w) = (x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null));
                if x.contains_key(k) != y.contains_key(k) {
                    return Some(format!("{at}.{k}: got {}, want {}", x.contains_key(k).then_some(v).map_or("(missing)".into(), Value::to_string), y.contains_key(k).then_some(w).map_or("(missing)".into(), Value::to_string)));
                }
                if let Some(d) = diff(v, w, &format!("{at}.{k}")) {
                    return Some(d);
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (v, w))| diff(v, w, &format!("{at}[{i}]")))
        }
        _ if same(a, b) => None,
        _ => Some(format!("{at}: got {a}, want {b}")),
    }
}

#[test]
fn dutchie_matches_the_typescript() {
    let (Some(raw), Some(want)) = (read("dutchie-raw.json.gz"), read("sources.json.gz")) else {
        eprintln!("no Dutchie fixtures; see the top of this file");
        return;
    };
    let now = want["now"].as_i64().unwrap();
    let year = normalize::deals::iso(now)[..4].parse().unwrap();
    let brands = read("inputs.json.gz").unwrap();
    let finder = BrandFinder::new(brands["brands"].as_array().unwrap().iter().filter_map(Value::as_str));
    let mut failed = Vec::new();
    let mut cases = 0;
    for (s, w) in raw["stores"].as_array().unwrap().iter().zip(want["dutchie"].as_array().unwrap()) {
        let id = normalize::js::string_of(s.get("id"));
        assert_eq!(w["id"].as_str(), Some(id.as_str()));
        let specials = raw["specials"][&id].as_array().cloned().unwrap_or_default();
        let deals = sources::dutchie::specials_to_deals(&specials, s, now, year);
        let store = serde_json::to_value(sources::dutchie::to_source_store(s, deals)).unwrap();
        cases += 1;
        if let Some(d) = diff(&store, &w["store"], &format!("store {id}")) {
            failed.push(d);
        }
        let menu = raw["menus"][&id].as_array().cloned().unwrap_or_default();
        for (p, want_items) in menu.iter().zip(w["items"].as_array().unwrap()) {
            let got = serde_json::to_value(sources::dutchie::normalize_item(p, s, Some(&finder))).unwrap();
            cases += 1;
            if let Some(d) = diff(&got, want_items, &format!("store {id} product {}", normalize::js::string_of(p.get("id")))) {
                failed.push(d);
            }
        }
    }
    for f in failed.iter().take(30) {
        eprintln!("{f}");
    }
    eprintln!("dutchie: {cases} cases, {} differ", failed.len());
    assert!(failed.is_empty(), "{} of {cases} Dutchie cases differ from the TypeScript", failed.len());
}

#[test]
fn weedmaps_matches_the_typescript() {
    let (Some(raw), Some(want)) = (read("weedmaps-raw.json.gz"), read("sources.json.gz")) else {
        eprintln!("no Weedmaps fixtures; see the top of this file");
        return;
    };
    let Some(want_stores) = want["weedmaps"].as_array() else {
        eprintln!("sources.json.gz has no Weedmaps; re-run scripts/parity-sources.ts");
        return;
    };
    let now = want["now"].as_i64().unwrap();
    let year = normalize::deals::iso(now)[..4].parse().unwrap();
    let brands = read("inputs.json.gz").unwrap();
    let finder = BrandFinder::new(brands["brands"].as_array().unwrap().iter().filter_map(Value::as_str));
    // As run.ts builds them: the feed's deals by store.
    let mut feed: std::collections::HashMap<String, Vec<sources::SourceDeal>> = Default::default();
    for d in raw["deals"].as_array().unwrap() {
        if let Some(id) = d.pointer("/listing/id").filter(|v| !v.is_null()) {
            feed.entry(normalize::js::string_of(Some(id))).or_default().extend(sources::weedmaps::feed_deals(d, now, year));
        }
    }
    let mut failed = Vec::new();
    let mut cases = 0;
    for (l, w) in raw["listings"].as_array().unwrap().iter().zip(want_stores) {
        let id = normalize::js::string_of(l.get("id"));
        assert_eq!(w["id"].as_str(), Some(id.as_str()));
        let detail = raw["details"].get(&id).filter(|d| !d.is_null());
        let menu = raw["menus"].get(&id);
        let extra = sources::weedmaps::Extra {
            taxes_included_flag: menu.map_or(Value::Null, |m| sources::coalesce(&[m.pointer("/meta/has_taxes_included")])),
            says_out_the_door: detail.map(sources::weedmaps::says_out_the_door),
            detail,
            feed_deals: Some(feed.get(&id).cloned().unwrap_or_default()),
        };
        let store = serde_json::to_value(sources::weedmaps::to_source_store(l, extra, now, year)).unwrap();
        cases += 1;
        if let Some(d) = diff(&store, &w["store"], &format!("store {id}")) {
            failed.push(d);
        }
        let slug = normalize::js::string_of(l.get("slug"));
        let items = menu.and_then(|m| m["items"].as_array()).cloned().unwrap_or_default();
        for (i, want_item) in items.iter().zip(w["items"].as_array().unwrap()) {
            let got = serde_json::to_value(sources::weedmaps::normalize_item(i, &slug, Some(&finder))).unwrap();
            cases += 1;
            if let Some(d) = diff(&got, want_item, &format!("store {id} item {}", normalize::js::string_of(i.get("id")))) {
                failed.push(d);
            }
        }
    }
    for f in failed.iter().take(30) {
        eprintln!("{f}");
    }
    eprintln!("weedmaps: {cases} cases, {} differ", failed.len());
    assert!(failed.is_empty(), "{} of {cases} Weedmaps cases differ from the TypeScript", failed.len());
}

#[test]
fn jane_matches_the_typescript() {
    let (Some(raw), Some(want)) = (read("jane-raw.json.gz"), read("sources.json.gz")) else {
        eprintln!("no Jane fixtures; see the top of this file");
        return;
    };
    let Some(want_stores) = want["jane"].as_array() else {
        eprintln!("sources.json.gz has no Jane; re-run scripts/parity-sources.ts");
        return;
    };
    let now = want["now"].as_i64().unwrap();
    let year = normalize::deals::iso(now)[..4].parse().unwrap();
    let brands = read("inputs.json.gz").unwrap();
    let finder = BrandFinder::new(brands["brands"].as_array().unwrap().iter().filter_map(Value::as_str));
    let mut failed = Vec::new();
    let mut cases = 0;
    for (s, w) in raw["stores"].as_array().unwrap().iter().zip(want_stores) {
        let id = normalize::js::string_of(s.get("objectID"));
        assert_eq!(w["id"].as_str(), Some(id.as_str()));
        let menu = raw["menus"][&id].as_array().cloned().unwrap_or_default();
        let store = serde_json::to_value(sources::jane::to_source_store(s, sources::jane::specials_from(&menu, now, year))).unwrap();
        cases += 1;
        if let Some(d) = diff(&store, &w["store"], &format!("store {id}")) {
            failed.push(d);
        }
        for (p, want_item) in menu.iter().zip(w["items"].as_array().unwrap()) {
            let got = serde_json::to_value(sources::jane::normalize_item(p, s, Some(&finder))).unwrap();
            cases += 1;
            if let Some(d) = diff(&got, want_item, &format!("store {id} product {}", normalize::js::string_of(p.get("objectID")))) {
                failed.push(d);
            }
        }
    }
    for f in failed.iter().take(30) {
        eprintln!("{f}");
    }
    eprintln!("jane: {cases} cases, {} differ", failed.len());
    assert!(failed.is_empty(), "{} of {cases} Jane cases differ from the TypeScript", failed.len());
}

#[test]
fn leafly_matches_the_typescript() {
    let (Some(raw), Some(want)) = (read("leafly-raw.json.gz"), read("sources.json.gz")) else {
        eprintln!("no Leafly fixtures; see the top of this file");
        return;
    };
    let Some(want_stores) = want["leafly"].as_array() else {
        eprintln!("sources.json.gz has no Leafly; re-run scripts/parity-sources.ts");
        return;
    };
    let now = want["now"].as_i64().unwrap();
    let year = normalize::deals::iso(now)[..4].parse().unwrap();
    let brands = read("inputs.json.gz").unwrap();
    let finder = BrandFinder::new(brands["brands"].as_array().unwrap().iter().filter_map(Value::as_str));
    let mut failed = Vec::new();
    let mut cases = 0;
    for (p, w) in raw["pages"].as_array().unwrap().iter().zip(want["leaflyPages"].as_array().unwrap()) {
        let got = sources::leafly::stores_on_page(p);
        let got = serde_json::json!({ "stores": got.stores, "maxMiles": got.max_miles, "total": got.total });
        cases += 1;
        if let Some(d) = diff(&got, w, "city page") {
            failed.push(d);
        }
    }
    for (s, w) in raw["stores"].as_array().unwrap().iter().zip(want_stores) {
        let id = normalize::js::string_of(s.get("id"));
        assert_eq!(w["id"].as_str(), Some(id.as_str()));
        let mut src = sources::leafly::to_source_store(s, now, year);
        let slug = normalize::js::string_of(s.get("slug"));
        if let Some(page) = raw["menuPages"].get(&slug) {
            let deals = page["deals"].as_array().cloned().unwrap_or_default();
            src = sources::leafly::with_menu_page(src, &page["dispensary"], &deals, now, year);
        }
        cases += 1;
        if let Some(d) = diff(&serde_json::to_value(src).unwrap(), &w["store"], &format!("store {id}")) {
            failed.push(d);
        }
        let menu = raw["menus"].get(&slug).and_then(Value::as_array).cloned().unwrap_or_default();
        for (i, want_item) in menu.iter().zip(w["items"].as_array().unwrap()) {
            let got = serde_json::to_value(sources::leafly::normalize_item(i, &slug, Some(&finder))).unwrap();
            cases += 1;
            if let Some(d) = diff(&got, want_item, &format!("store {id} item {}", normalize::js::string_of(i.get("id")))) {
                failed.push(d);
            }
        }
    }
    for f in failed.iter().take(30) {
        eprintln!("{f}");
    }
    eprintln!("leafly: {cases} cases, {} differ", failed.len());
    assert!(failed.is_empty(), "{} of {cases} Leafly cases differ from the TypeScript", failed.len());
}
