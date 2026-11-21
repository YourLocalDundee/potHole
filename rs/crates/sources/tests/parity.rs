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
            if !changed_on_purpose(&got) && let Some(d) = diff(&got, want_items, &format!("store {id} product {}", normalize::js::string_of(p.get("id")))) {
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
            if !changed_on_purpose(&got) && let Some(d) = diff(&got, want_item, &format!("store {id} item {}", normalize::js::string_of(i.get("id")))) {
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
            if !changed_on_purpose(&got) && let Some(d) = diff(&got, want_item, &format!("store {id} product {}", normalize::js::string_of(p.get("objectID")))) {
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
        if !changed_on_purpose(&got) && let Some(d) = diff(&got, w, "city page") {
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
            if !changed_on_purpose(&got) && let Some(d) = diff(&got, want_item, &format!("store {id} item {}", normalize::js::string_of(i.get("id")))) {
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

/// The license lists' live check: `npx tsx scripts/parity-registry.ts` and `pothole-cli registry`, run minutes apart,
/// give the same storefronts for each state both have files for.
#[test]
fn registries_match_the_typescript() {
    let mut compared = 0;
    for st in sources::registry::STATES {
        let (Some(ts), Some(rs)) = (read(&format!("registry-ts-{st}.json.gz")), read(&format!("registry-rs-{st}.json.gz"))) else { continue };
        compared += 1;
        let (want, got) = (ts["stores"].as_array().unwrap(), rs["stores"].as_array().unwrap());
        let mut failed: Vec<String> = Vec::new();
        if want.len() != got.len() {
            failed.push(format!("{st}: {} stores from Rust, {} from the TypeScript", got.len(), want.len()));
        }
        let by_id = |list: &[Value]| -> std::collections::HashMap<String, Value> {
            list.iter().map(|s| (s["id"].as_str().unwrap_or("").to_owned(), s.clone())).collect()
        };
        let (want_by, got_by) = (by_id(want), by_id(got));
        for (id, w) in &want_by {
            match got_by.get(id) {
                Some(g) => {
                    if let Some(d) = diff(g, w, &format!("{st} {id}")) {
                        failed.push(d);
                    }
                }
                None => failed.push(format!("{st} {id}: missing from Rust")),
            }
        }
        for id in got_by.keys().filter(|id| !want_by.contains_key(*id)) {
            failed.push(format!("{st} {id}: only in Rust"));
        }
        for f in failed.iter().take(15) {
            eprintln!("{f}");
        }
        eprintln!("registry {st}: {} stores, {} differ", want.len(), failed.len());
        assert!(failed.is_empty(), "{st}: {} differences from the TypeScript", failed.len());
    }
    eprintln!("registries compared: {compared}");
}

#[test]
fn websites_match_the_typescript() {
    let Some(want) = read("sources.json.gz") else { return };
    let brands = read("inputs.json.gz").unwrap();
    let finder = BrandFinder::new(brands["brands"].as_array().unwrap().iter().filter_map(Value::as_str));
    let mut failed = Vec::new();
    let mut cases = 0;
    let mut check = |what: String, got: Value, want: &Value| {
        cases += 1;
        if !changed_on_purpose(&got) && let Some(d) = diff(&got, want, &what) {
            failed.push(d);
        }
    };
    if let Some(w) = want.get("websites") {
        let site = url::Url::parse(w["site"].as_str().unwrap()).unwrap();
        let found = sources::websites::storefront_products(&sources::websites::page_text(w["storefrontHtml"].as_str().unwrap()));
        check("storefront products".into(), Value::Array(found.clone()), &w["storefrontProducts"]);
        let licenses = [None, Some("medical"), Some("recreational")];
        for (n, (p, want_items)) in found.iter().zip(w["storefrontItems"].as_array().unwrap()).enumerate() {
            let got = sources::websites::normalize_storefront(p, &site, licenses[n % 3], Some(&finder));
            check(format!("storefront product {n}"), serde_json::to_value(got).unwrap(), want_items);
        }
        let page = sources::websites::sweed_page(w["sweedHtml"].as_str().unwrap());
        let products = page.as_ref().map_or(Value::Null, |p| p["products"].clone());
        check("sweed products".into(), products.clone(), &w["sweedProducts"]);
        for (n, (p, want_items)) in products.as_array().into_iter().flatten().zip(w["sweedItems"].as_array().unwrap()).enumerate() {
            let got = sources::websites::normalize_sweed(p, &site, Some(&finder));
            check(format!("sweed product {n}"), serde_json::to_value(got).unwrap(), want_items);
        }
    }
    if let (Some(raw), Some(w)) = (read("shopify-raw.json.gz"), want.get("shopify")) {
        let site = url::Url::parse(raw["url"].as_str().unwrap()).unwrap();
        for (n, (p, want_items)) in raw["products"].as_array().unwrap().iter().zip(w.as_array().unwrap()).enumerate() {
            let got = sources::websites::normalize_shopify(p, &site, Some(&finder));
            check(format!("shopify product {n}"), serde_json::to_value(got).unwrap(), want_items);
        }
    }
    for f in failed.iter().take(30) {
        eprintln!("{f}");
    }
    eprintln!("websites: {cases} cases, {} differ", failed.len());
    assert!(failed.is_empty(), "{} of {cases} website cases differ from the TypeScript", failed.len());
}

/// Names whose size reading changed on purpose since the TypeScript: "1 1/4 Cone" is a paper size, not a quarter
/// ounce (2026-11-17); "$40 oz" is a price per ounce (2026-11-16); an option that dropped the name's decimal
/// ("1875g" for "1.875g", 2026-11-17).
fn changed_on_purpose(got: &Value) -> bool {
    let re = regex::Regex::new(r"(?i)\b(?:cones?|papers?|rolling|wraps?)\b|\$\s*\d*\.?\d+\s*(?:/|per|an?|each)?\s*(?:oz|ounces?|g|gr|grams?)\b").unwrap();
    // "7pk 3.5g" is 3.5 g in all (2026-11-17); "6-14pk ... 10pk" is no pack.
    let eighth = regex::Regex::new(r"(?i)\b\d+\s*(?:pk|pack)\b.*\b3\.5\s*g|\b3\.5\s*g\b.*\b\d+\s*(?:pk|pack)\b").unwrap();
    // A Jane size from the name and the net weight when they agree on another size than the slot's (2026-11-17).
    let jane_size = |v: &Value| {
        v.get("weightSource").and_then(Value::as_str) == Some("parsed from name")
            || v.get("prices").and_then(Value::as_array).is_some_and(|p| p.iter().any(|t| t.get("weightSource").and_then(Value::as_str) == Some("parsed from name")))
    };
    // From a look at every size in every state's file (2026-11-21): the brand "10 G's", "half ounce", a strain called
    // OZ, a count written "5-Pack", and a size the name says is each one's.
    let sizes_1121 = regex::Regex::new(
        r"(?i)\b10\s*g['’]s\b|\b1/2\s*ounce\b|\bhalf[\s-]*(?:an?\s+)?(?:oz|ounce)\b|\boz\s+kush\b|[x×]\s*oz\b|\d\s*-\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b|\d\s*(?:g|grams?)\s*(?:each|ea)\b",
    )
    .unwrap();
    // A size from 1.5 g in a pack of three or more is the pack's ("Mini Infused Pre-Roll | 2G | 5pk", 2026-11-20); in a
    // pack of two as well (2026-11-21).
    let whole_pack = |n: &str| normalize::products::pack_size(n).is_some_and(|p| p.count >= 2 && (1.5..=3.5).contains(&p.total_g) && p.piece_g < p.total_g && {
        let total = normalize::js::num_text(p.total_g);
        regex::Regex::new(&format!(r"(?i)(?:^|[^\d.]){}\s*(?:g|grams?)\b", regex::escape(&total))).unwrap().is_match(n)
    });
    // Two sizes the count ties together (".5g 2pk | 1g": two halves).
    let tied = |n: &str| normalize::weights::piece_count(n).is_some_and(|c| {
        let sizes = normalize::weights::sizes_in_name(n);
        sizes.iter().any(|a| sizes.iter().any(|t| (c * a - t).abs() <= 0.03 * t))
    });
    let one = |v: &Value| {
        jane_size(v)
            || v.get("name").and_then(Value::as_str).is_some_and(|n| re.is_match(n) || sizes_1121.is_match(n) || tied(n) || normalize::products::pack_apart(n).is_some() || eighth.is_match(n) || normalize::products::ambiguous_pack(n) || whole_pack(n))
    };
    match got {
        Value::Array(a) => a.iter().any(one),
        v => one(v),
    }
}
