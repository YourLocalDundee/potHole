//! Jane (iheartjane.com): stores in an area and their menus, from the Algolia search Jane's own pages call
//! (search.iheartjane.com). The search key is the public one Jane's store pages give every visitor; it's read from a
//! store page each run and never saved (`src/ingest/jane.ts`).

use crate::types::{or_null, NamePartsJson, NormalizedItem, NormalizedPrice, SourceDeal, SourceStore};
use crate::{coalesce, form_encode, Bbox, Error};
use net::{Body, Net};
use normalize::deals::iso;
use normalize::js::{self, js_re, number_of, string_of, string_or_empty, truthy, truthy_at};
use normalize::products::{pack_change, pack_size, product_key, split_name, strain_from_name, BrandFinder};
use normalize::weights::{by_dose, price_per_100mg, price_per_gram, round, weight_from_name, weights_conflict};
use normalize::{classify_deal, forms, hours};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const DELAY: Duration = Duration::from_millis(2000);
/// Any Jane store page carries the search settings; this one is Terrabis, Springfield, MO.
const SETTINGS_PAGE: &str = "https://www.iheartjane.com/stores/6908/terrabis-springfield-mo-rec-med/menu";

/// Jane's search settings for one run. The key stays in memory only.
pub struct Search {
    app_id: String,
    key: String,
    host: String,
}

pub async fn settings(net: &Net) -> Result<Search, Error> {
    let res = net.get(SETTINGS_PAGE, DELAY).await?;
    if !res.ok() {
        return Err(Error(format!("{} from Jane's store page", res.status)));
    }
    let html = res.text();
    let block = |id: &str| -> Option<Value> {
        let re = regex::Regex::new(&format!(r#"<script[^>]*id="{id}"[^>]*>([\s\S]*?)</script>"#)).ok()?;
        serde_json::from_str(&re.captures(&html)?[1]).ok()
    };
    let (st, sec) = (block("jane-app-settings"), block("jane-app-secrets"));
    let (Some(st), Some(sec)) = (st, sec) else { return Err(Error("Jane's store page changed: no search settings in it".into())) };
    let (Some(app_id), Some(key)) = (st["algoliaAppId"].as_str(), sec["algoliaApiKey"].as_str()) else {
        return Err(Error("Jane's store page changed: no search settings in it".into()));
    };
    let url = if truthy_at(st.get("algoliaUrl")) { string_of(st.get("algoliaUrl")) } else { "search.iheartjane.com".into() };
    let host = js_re!(r"^https?:\/\/").replace(&url, "").into_owned();
    Ok(Search { app_id: app_id.to_owned(), key: key.to_owned(), host })
}

async fn query(net: &Net, s: &Search, index: &str, params: &[(&str, String)]) -> Result<Value, Error> {
    let body = json!({ "params": form_encode(params) });
    let headers = [("x-algolia-api-key", s.key.as_str()), ("x-algolia-application-id", s.app_id.as_str())];
    let res = net.request(&format!("https://{}/1/indexes/{index}/query", s.host), Body::Json(&body), &headers, DELAY).await?;
    if !res.ok() {
        return Err(Error(format!("{} from Jane's search", res.status)));
    }
    res.json().map_err(|e| Error(format!("Jane: {e}")))
}

/// Jane stores inside a box: one search from its center out to its corners.
pub async fn list_stores(net: &Net, s: &Search, b: &Bbox) -> Result<Vec<Value>, Error> {
    let lat = (b.min_lat + b.max_lat) / 2.0;
    let lon = (b.min_lon + b.max_lon) / 2.0;
    let d_lat = (b.max_lat - b.min_lat) / 2.0 * 111_000.0;
    let d_lon = (b.max_lon - b.min_lon) / 2.0 * 111_000.0 * (lat * std::f64::consts::PI / 180.0).cos();
    let mut out = Vec::new();
    for page in 0u64.. {
        let params = [
            ("aroundLatLng", format!("{},{}", js::num_text(lat), js::num_text(lon))),
            ("aroundRadius", js::num_text(d_lat.hypot(d_lon).ceil())),
            ("hitsPerPage", "500".into()),
            ("page", page.to_string()),
        ];
        let r = query(net, s, "stores-production", &params).await?;
        out.extend(r["hits"].as_array().cloned().unwrap_or_default());
        if (page + 1) as f64 >= r.get("nbPages").filter(|v| !v.is_null()).map_or(0.0, |v| number_of(Some(v))) {
            break;
        }
    }
    Ok(out
        .into_iter()
        .filter(|s| {
            let g = s.get("_geoloc").filter(|g| truthy(g));
            let lat = g.map(|g| number_of(g.get("lat")));
            let lng = g.map(|g| number_of(g.get("lng")));
            g.is_some()
                && s.get("marketplace_visible") != Some(&Value::Bool(false))
                && lat.is_some_and(|v| v >= b.min_lat && v <= b.max_lat)
                && lng.is_some_and(|v| v >= b.min_lon && v <= b.max_lon)
        })
        .collect())
}

/// Every product on the store's menu: one search per kind, so no kind runs past the search's page limit.
pub async fn fetch_menu(net: &Net, s: &Search, store: &Value) -> Result<Vec<Value>, Error> {
    let filter = format!("store_id = {}", string_of(store.get("objectID")));
    let facets = query(net, s, "menu-products-production", &[
        ("filters", filter.clone()), ("hitsPerPage", "0".into()), ("facets", r#"["kind"]"#.into()),
    ])
    .await?;
    let total = facets.get("nbHits").filter(|v| !v.is_null()).map_or(0.0, |v| number_of(Some(v)));
    let kinds: Vec<String> = facets.pointer("/facets/kind").and_then(Value::as_object).map_or(vec![], |k| k.keys().cloned().collect());
    let groups: Vec<String> = if kinds.is_empty() { vec![filter.clone()] } else { kinds.iter().map(|k| format!("{filter} AND kind:\"{k}\"")).collect() };
    let mut items: Vec<(String, Value)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for f in groups {
        for page in 0u64.. {
            let r = query(net, s, "menu-products-production", &[("filters", f.clone()), ("hitsPerPage", "1000".into()), ("page", page.to_string())]).await?;
            for h in r["hits"].as_array().into_iter().flatten() {
                let id = string_of(h.get("objectID"));
                match at.get(&id) {
                    Some(&i) => items[i].1 = h.clone(),
                    None => {
                        at.insert(id.clone(), items.len());
                        items.push((id, h.clone()));
                    }
                }
            }
            if (page + 1) as f64 >= r.get("nbPages").filter(|v| !v.is_null()).map_or(0.0, |v| number_of(Some(v))) {
                break;
            }
        }
    }
    if (items.len() as f64) < total * 0.98 {
        return Err(Error(format!("{}: got {} menu items, Jane says {}", string_of(store.get("url_slug")), items.len(), js::num_text(total))));
    }
    Ok(items.into_iter().map(|(_, v)| v).collect())
}

/// Jane gives Rails time zone names.
fn zone(name: &str) -> Option<&'static str> {
    Some(match name {
        "Eastern Time (US & Canada)" => "America/New_York",
        "Central Time (US & Canada)" => "America/Chicago",
        "Mountain Time (US & Canada)" => "America/Denver",
        "Arizona" => "America/Phoenix",
        "Pacific Time (US & Canada)" => "America/Los_Angeles",
        "Alaska" => "America/Anchorage",
        "Hawaii" => "Pacific/Honolulu",
        _ => return None,
    })
}

fn store_license(s: &Value) -> Option<&'static str> {
    match (truthy_at(s.get("medical")), truthy_at(s.get("recreational"))) {
        (true, true) => Some("hybrid"),
        (true, false) => Some("medical"),
        (false, true) => Some("recreational"),
        _ => None,
    }
}

/// The store's deals: one per special its menu items carry (Jane has no deal list in the search).
pub fn specials_from(items: &[Value], now_ms: i64, year: i64) -> Vec<SourceDeal> {
    let mut seen: Vec<(String, SourceDeal)> = Vec::new();
    for p in items {
        for (k, v) in p.as_object().into_iter().flatten() {
            let id = v.get("special_id");
            if !k.starts_with("special_price_") || !truthy_at(id) {
                continue;
            }
            let id = string_of(id);
            if seen.iter().any(|(s, _)| *s == id) {
                continue;
            }
            let pct_of = number_of(v.get("discount_percent"));
            let title = if truthy_at(p.get("special_title")) {
                string_of(p.get("special_title"))
            } else if truthy_at(v.get("discount_percent")) {
                format!("{}% off", js::num_text(pct_of))
            } else {
                "Special".into()
            };
            let mut info = classify_deal(js::trim(&title), None, None, now_ms, year);
            if info.pct.is_none() && v.get("discount_type").and_then(Value::as_str) == Some("percent") && pct_of > 0.0 {
                info.pct = Some(pct_of);
            }
            seen.push((id.clone(), SourceDeal::from_info(info, id, None)));
        }
    }
    seen.into_iter().map(|(_, d)| d).collect()
}

pub fn to_source_store(s: &Value, deals: Vec<SourceDeal>) -> SourceStore {
    let full = string_or_empty(s.get("full_address"));
    let parts: Vec<&str> = full.split(',').map(js::trim).collect();
    let zip = parts.last().and_then(|p| js_re!(r"^\d{5}").find(p)).map(|m| m.as_str().to_owned());
    let mut services = vec!["storefront"];
    if truthy_at(s.get("pickup")) {
        services.push("pickup");
    }
    if truthy_at(s.get("delivery")) {
        services.push("delivery");
    }
    let id = coalesce(&[s.get("objectID"), s.get("id")]);
    SourceStore {
        source: "jane",
        source_store_id: string_of(Some(&id)),
        slug: or_null(s.get("url_slug")),
        name: Value::String(js::trim(&string_or_empty(s.get("name"))).to_owned()),
        address: parts.first().filter(|p| !p.is_empty()).map_or(Value::Null, |p| Value::String((*p).to_owned())),
        city: coalesce(&[s.get("city")]),
        state: s.get("state").and_then(Value::as_str).and_then(model::State::parse).map(|st| st.usps().to_owned()),
        zip: zip.map_or(Value::Null, Value::String),
        phone: coalesce(&[s.get("phone")]),
        lat: or_null(s.pointer("/_geoloc/lat")),
        lon: or_null(s.pointer("/_geoloc/lng")),
        menu_url: Value::String(format!(
            "https://www.iheartjane.com/stores/{}/{}/menu",
            string_of(s.get("objectID")),
            string_of(s.get("url_slug"))
        )),
        has_menu: Some(s.get("product_count").filter(|v| !v.is_null()).map_or(0.0, |v| number_of(Some(v))) > 0.0),
        taxes_included_flag: Value::Null,
        says_out_the_door: None,
        hours: s.get("working_hours").and_then(hours::from_jane),
        timezone: s.get("time_zone_identifier").and_then(Value::as_str).and_then(zone).map_or(Value::Null, |z| json!(z)),
        license_type: store_license(s).map_or(Value::Null, |l| json!(l)),
        license_number: Value::Null,
        services: json!(services),
        paid_placement: None,
        website: Value::Null,
        deals,
        keep_deals_prefix: None,
        raw: s.clone(),
    }
}

/// Jane's kinds as potHole's product types (Weedmaps' names).
fn kind(k: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match k {
        "flower" => ("Flower", None),
        "pre-roll" => ("Pre-rolls", None),
        "vape" => ("Vape Pens", None),
        "extract" => ("Concentrates", None),
        "edible" => ("Edibles", None),
        "tincture" => ("Wellness", Some("Tinctures")),
        "topical" => ("Wellness", Some("Topicals")),
        "gear" => ("Gear", None),
        "merch" => ("Gear", Some("Shirts")),
        _ => return None,
    })
}

/// Jane's size price fields, their grams and their labels.
const SIZES: [(&str, Option<f64>, &str); 8] = [
    ("half_gram", Some(0.5), "1/2 g"), ("gram", Some(1.0), "1 g"), ("two_gram", Some(2.0), "2 g"),
    ("eighth_ounce", Some(3.5), "1/8 oz"), ("quarter_ounce", Some(7.0), "1/4 oz"), ("half_ounce", Some(14.0), "1/2 oz"),
    ("ounce", Some(28.0), "1 oz"), ("each", None, "each"),
];

/// "1g" -> 1, ".5g" -> 0.5, "2oz" -> 56; None for "10pk", "L".
fn amount_grams(a: Option<&Value>) -> Option<f64> {
    let s = js::trim(&string_or_empty(a)).to_lowercase();
    if let Some(m) = js_re!(r"^(\d*\.?\d+)\s*g$").captures(&s) {
        return Some(js::number(&m[1]));
    }
    js_re!(r"^(\d*\.?\d+)\s*oz$").captures(&s).map(|m| js::number(&m[1]) * 28.0)
}

/// The largest "100mg" in a text, or 0.
fn mg_in(v: Option<&Value>) -> f64 {
    let s = string_or_empty(v);
    js_re!(r"(\d+(?:,\d{3})*(?:\.\d+)?)\s*mg(?:\s*thc)?\b", "i")
        .captures_iter(&s)
        .map(|m| js::number(&m[1].replace(',', "")))
        .fold(0.0, f64::max)
}

fn positive(v: Option<&Value>) -> Option<f64> {
    let n = number_of(v);
    (n > 0.0).then_some(n)
}

struct Tier {
    price: f64,
    original_price: Option<f64>,
    on_sale: bool,
    label: Value,
    weight_g: Option<f64>,
    weight_source: String,
}

pub fn normalize_item(p: &Value, store: &Value, brands: Option<&BrandFinder>) -> NormalizedItem {
    let name = js::trim(&string_or_empty(p.get("name"))).to_owned();
    let (mut product_type, base_subtype) = kind(&string_of(p.get("kind"))).unwrap_or(("Other", None));
    let root = coalesce(&[p.get("root_subtype"), p.get("custom_product_subtype")]);
    let root_text = if root.is_null() { String::new() } else { string_of(Some(&root)) };
    if product_type == "Pre-rolls"
        && (js_re!("infused", "i").is_match(&root_text) || forms::is_infused("Pre-rolls", None, &name) == Some(true))
    {
        product_type = "Infused Pre-rolls";
    }
    let subtype: Option<String> = if product_type == "Vape Pens" {
        let both = format!("{root_text} {name}");
        Some(if js_re!(r"dispos|all[\s-]?in[\s-]?one|\baio\b", "i").is_match(&both) { "Disposable" } else { "Cartridge" }.into())
    } else if product_type == "Edibles" && js_re!("drink|shot|beverage", "i").is_match(&root_text) {
        Some("Drinks".into())
    } else {
        base_subtype.map(str::to_owned).or_else(|| (!root.is_null()).then(|| string_of(Some(&root))))
    };

    let thc = positive(p.get("percent_thc"));
    let cbd = positive(p.get("percent_cbd"));
    let dose_mg = if by_dose(product_type) {
        let d = mg_in(p.get("dosage"));
        let d = if d != 0.0 { d } else { mg_in(Some(&Value::String(name.clone()))) };
        (d != 0.0 && !d.is_nan()).then_some(d)
    } else {
        None
    };
    let from_name = strain_from_name(&name).map(|s| s.text());
    let tag = match p.get("category").and_then(Value::as_str) {
        Some("indica") => Some("Indica"),
        Some("sativa") => Some("Sativa"),
        Some("hybrid") => Some("Hybrid"),
        _ => None,
    };
    let name_weight = weight_from_name(&name);
    let pack = pack_size(&name);

    let mut tiers = Vec::new();
    for (field, grams0, label) in SIZES {
        let price = number_of(p.get(&format!("price_{field}")));
        if !(price > 0.0) {
            continue;
        }
        let some = |g: Option<f64>| g.is_some_and(|g| g != 0.0 && !g.is_nan());
        let mut grams = grams0;
        let mut source = if some(grams) { "size" } else { "" };
        if !some(grams) {
            // `grams = amountGrams(...)` keeps whatever it reads, 0 included.
            grams = amount_grams(p.get("amount"));
            if some(grams) {
                source = "amount";
            }
        }
        if !some(grams) && some(name_weight) {
            grams = name_weight;
            source = "parsed from name";
        }
        let sale = number_of(p.get(&format!("discounted_price_{field}")));
        let on_sale = sale > 0.0 && sale < price;
        let label = if field == "each" {
            p.get("amount").filter(|a| truthy(a)).cloned().unwrap_or(json!(label))
        } else {
            json!(label)
        };
        tiers.push(Tier {
            price: if on_sale { sale } else { price },
            original_price: on_sale.then_some(price),
            on_sale,
            label,
            weight_g: grams,
            weight_source: source.into(),
        });
    }
    // One size, put in the wrong slot: "Cali Kush Haze [3.5g]" priced as a gram at $100, "[7g]" as a half gram (Crop,
    // Arkansas, 2026-11-17). When the name and Jane's own net weight agree on another size, that's the size.
    let net = number_of(p.get("net_weight_grams"));
    if tiers.len() == 1
        && tiers[0].weight_source == "size"
        && net > 0.0
        && name_weight.is_some_and(|w| (w - net).abs() <= 0.01 * net)
        && tiers[0].weight_g.is_some_and(|g| (g - net).abs() > 0.01 * net)
    {
        tiers[0].weight_g = Some(net);
        tiers[0].weight_source = "parsed from name".into();
    }
    if let Some(t) = tiers.first()
        && let Some((w, source)) = pack_change(tiers.len(), t.price, t.weight_g, pack)
    {
        tiers[0].weight_g = w;
        tiers[0].weight_source = source;
    }
    let n = tiers.len();
    let nonzero = |x: Option<f64>| x.filter(|v| *v != 0.0 && !v.is_nan());
    let prices = tiers
        .into_iter()
        .enumerate()
        .map(|(idx, t)| {
            let mut flags = Vec::new();
            if let (1, Some(w), Some(nw), None) = (n, nonzero(t.weight_g), nonzero(name_weight), pack)
                && !by_dose(product_type)
                && t.weight_source != "parsed from name"
                && weights_conflict(w, nw)
            {
                flags.push(format!("name says {} g but price is for {} g", js::num_text(nw), js::num_text(round(Some(w), 3).unwrap())));
            }
            NormalizedPrice {
                tier: idx as u32 + 1,
                price: t.price,
                original_price: t.original_price,
                on_sale: Some(t.on_sale),
                label: t.label,
                weight_g: round(t.weight_g, 3),
                weight_source: t.weight_source,
                price_per_g: price_per_gram(Some(t.price), t.weight_g, product_type),
                price_per100mg_thc: price_per_100mg(Some(t.price), dose_mg, product_type),
                flags,
                stock: None,
            }
        })
        .collect();

    let brand = p.get("brand").filter(|b| truthy(b)).map(|b| js_re!(r"^\((.*)\)$").replace(&string_of(Some(b)), "$1").into_owned());
    let key_brand = brand.clone().or_else(|| brands.and_then(|b| b.find(&name)).map(str::to_owned));
    let types = p.get("store_types").and_then(Value::as_array);
    let hybrid = truthy_at(store.get("medical")) && truthy_at(store.get("recreational"));
    // Only a store that sells both says which license an item is for.
    let license = types.filter(|t| hybrid && t.len() == 1).and_then(|t| t.first()).and_then(Value::as_str).map(str::to_owned);
    let indexed = p.get("indexed_at").filter(|v| truthy(v)).map(|v| (number_of(Some(v)) * 1000.0) as i64);
    let product_id = p.get("product_id").filter(|v| !v.is_null());
    NormalizedItem {
        source_item_id: string_of(p.get("objectID")),
        name: name.clone(),
        brand,
        product_type: product_type.to_owned(),
        subtype: subtype.clone(),
        strain_type: from_name.or(tag),
        form: forms::product_form(product_type, subtype.as_deref(), &name).map(|f| f.text()),
        infused: forms::is_infused(product_type, subtype.as_deref(), &name),
        thc: dose_mg.or(thc),
        thc_unit: if dose_mg.is_some() { Some("mg".into()) } else if thc.is_some() { Some("%".into()) } else { None },
        thc_mg: dose_mg,
        cbd,
        cbd_unit: cbd.map(|_| "%".into()),
        item_url: Some(format!(
            "https://www.iheartjane.com/stores/{}/{}/products/{}/{}",
            string_of(store.get("objectID")),
            string_of(store.get("url_slug")),
            string_of(p.get("product_id")),
            string_of(p.get("url_slug"))
        )),
        source_updated_at: indexed.map_or(Value::Null, |ms| Value::String(iso(ms))),
        license_type: license,
        product_key: product_key(&name, key_brand.as_deref(), product_type, dose_mg),
        catalog_id: product_id.map(|v| string_of(Some(v))),
        image_url: p.pointer("/image_urls/0").filter(|v| !v.is_null()).map(|v| string_of(Some(v))),
        name_parts: NamePartsJson::from(split_name(&name, key_brand.as_deref(), Some(product_type))),
        strain_source: if from_name.is_some() { Some("name") } else if tag.is_some() { Some("Jane strain") } else { None },
        thca: positive(p.get("percent_thca")),
        terpenes: None,
        deal_title: p.get("special_title").filter(|v| truthy(v)).map(|v| js::trim(&string_of(Some(v))).to_owned()),
        pack_count: pack.map(|p| p.count),
        prices,
    }
}

/// The raw answers for an area: the stores and each one's menu. The search key isn't kept.
pub async fn capture(net: &Net, b: &Bbox) -> Result<Value, Error> {
    let s = settings(net).await?;
    let stores = list_stores(net, &s, b).await?;
    let mut menus = HashMap::new();
    let mut failures = HashMap::new();
    for st in &stores {
        let id = string_of(st.get("objectID"));
        match fetch_menu(net, &s, st).await {
            Ok(m) => {
                menus.insert(id, Value::Array(m));
            }
            Err(e) => {
                failures.insert(id, Value::String(e.to_string()));
            }
        }
    }
    Ok(json!({ "stores": stores, "menus": menus, "failures": failures }))
}
