//! Dutchie: stores in an area, their specials and their menus, from the GraphQL API Dutchie's own pages call
//! (`src/ingest/dutchie.ts`).

use crate::types::{or_null, NamePartsJson, NormalizedItem, NormalizedPrice, SourceDeal, SourceStore};
use crate::{Bbox, Error};
use net::Net;
use normalize::js::{self, js_re, number_of, string_of, string_or_empty, truthy, truthy_at};
use normalize::products::{pack_change, pack_size, product_key, split_name, strain_from_name, BrandFinder};
use normalize::weights::{by_dose, price_per_100mg, price_per_gram, round, weight_from_name, weights_conflict, GRAMS_PER_OUNCE};
use normalize::{classify_deal, deals::date_utc, forms, hours};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const GRAPHQL: &str = "https://dutchie.com/graphql";
/// Slower than the other sources: a quicker pace started drawing Cloudflare's challenge partway through a run. 4 s
/// until 2026-11-18, then 3 s, then 1 s the same day (Joseph) after 120 Michigan stores read at 1 s with no bot check
/// or refusal (`pothole-cli dutchie-pace`); 500 ms the same evening after 25 stores at 750/500/250 ms and a 120-store
/// soak at 500 ms (`pothole-cli pace`), then 250 ms (2026-11-19) after 25 each at 250/100/50 ms and a 120-store soak
/// at 250 ms; the client's own slowdown and rest on refusals are the guard.
const DELAY_MS: u64 = 250;

static PACE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The pause between requests: `DELAY_MS`, or `POTHOLE_DUTCHIE_DELAY_MS`, or what `set_pace_ms` set (the pace test).
fn delay() -> Duration {
    let mut ms = PACE_MS.load(std::sync::atomic::Ordering::Relaxed);
    if ms == 0 {
        ms = std::env::var("POTHOLE_DUTCHIE_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(DELAY_MS);
        PACE_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
    }
    Duration::from_millis(ms)
}

/// Sets the pause between requests (`pothole-cli dutchie-pace`).
pub fn set_pace_ms(ms: u64) {
    PACE_MS.store(ms.max(1), std::sync::atomic::Ordering::Relaxed);
}
const CHALLENGE_PAUSE: Duration = Duration::from_secs(60);
/// The API's largest page.
const PAGE: u32 = 100;

/// Dutchie's answer to a query. Since 2026-11-23 (about 17:40 UTC) a menu or specials query sent bare is refused:
/// 403, "Anonymous catalog queries must be sent as persisted queries". So each goes as Apollo's persisted-query form,
/// the query with its SHA-256 beside it, which Dutchie answers as before.
async fn gql(net: &Net, query: &str, variables: Value) -> Result<Value, Error> {
    use sha2::Digest;
    let hash: String = sha2::Sha256::digest(query.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let body = json!({ "query": query, "variables": variables, "extensions": { "persistedQuery": { "version": 1, "sha256Hash": hash } } });
    let mut res = net.post_json(GRAPHQL, &body, &[], delay()).await?;
    if res.status == 403 {
        // A challenge page: pause, then try once more.
        tokio::time::sleep(CHALLENGE_PAUSE).await;
        res = net.post_json(GRAPHQL, &body, &[], delay()).await?;
    }
    if !res.ok() {
        return Err(Error(format!("{} from Dutchie", res.status)));
    }
    let mut r = res.json().map_err(|e| Error(format!("Dutchie: {e}")))?;
    if let Some(errors) = r["errors"].as_array().filter(|e| !e.is_empty()) {
        let text: Vec<String> = errors.iter().map(|e| string_of(e.get("message"))).collect();
        return Err(Error(format!("Dutchie: {}", text.join("; ").chars().take(300).collect::<String>())));
    }
    match r.get_mut("data").map(Value::take) {
        Some(d) if !d.is_null() => Ok(d),
        _ => Err(Error("Dutchie: empty answer".into())),
    }
}

const STORE_FIELDS: &str = "id cName name status chain timezone phone address medicalDispensary recDispensary
  offerPickup offerDelivery offerCurbsidePickup menuUrl embeddedMenuUrl
  location { ln1 ln2 city state zipcode geometry { coordinates } }
  hoursSettings { inStorePickup { hours {
    Sunday { active start end } Monday { active start end } Tuesday { active start end } Wednesday { active start end }
    Thursday { active start end } Friday { active start end } Saturday { active start end } } } }";

fn stores_query() -> String {
    format!("query FilteredDispensaries($f: dispensariesFilterInput!) {{ filteredDispensaries(filter: $f) {{ {STORE_FIELDS} }} }}")
}

/// Open Dutchie stores within `miles` of a point, nearest first.
pub async fn stores_near(net: &Net, lat: f64, lon: f64, miles: f64) -> Result<Vec<Value>, Error> {
    let f = json!({ "nearLat": lat, "nearLng": lon, "distance": miles.ceil(), "activeOnly": true, "sortBy": "distance", "type": "Dispensary" });
    let d = gql(net, &stores_query(), json!({ "f": f })).await?;
    let list = d["filteredDispensaries"].as_array().cloned().unwrap_or_default();
    Ok(list.into_iter().filter(|s| s.get("status").and_then(Value::as_str) != Some("closed")).collect())
}

/// One store by its Dutchie id or slug.
pub async fn store_by_id(net: &Net, id_or_slug: &str) -> Result<Option<Value>, Error> {
    let d = gql(net, &stores_query(), json!({ "f": { "cNameOrID": id_or_slug } })).await?;
    Ok(d["filteredDispensaries"].get(0).cloned())
}

fn lon_lat(s: &Value) -> Option<(f64, f64)> {
    let c = s.pointer("/location/geometry/coordinates")?.as_array()?;
    (c.len() == 2).then(|| (number_of(c.first()), number_of(c.get(1))))
}

/// Dutchie's store search comes back short over long distances (Michigan in one search: 130 stores; in 4 pieces:
/// 589), so a box is searched in pieces no more than this far across.
const MAX_SEARCH_MILES: f64 = 75.0;


/// Stores inside a box: a search from its center out to its corners, in a grid of smaller searches for a big box.
pub async fn list_stores(net: &Net, b: &Bbox) -> Result<Vec<Value>, Error> {
    let lat = (b.min_lat + b.max_lat) / 2.0;
    let d_lat = (b.max_lat - b.min_lat) / 2.0 * 69.0;
    let d_lon = (b.max_lon - b.min_lon) / 2.0 * 69.0 * (lat * std::f64::consts::PI / 180.0).cos();
    let n = (d_lat.hypot(d_lon) / MAX_SEARCH_MILES).ceil() as u32;
    let mut by_id: Vec<(String, Value)> = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let c_lat = b.min_lat + (b.max_lat - b.min_lat) * (f64::from(i) + 0.5) / f64::from(n);
            let c_lon = b.min_lon + (b.max_lon - b.min_lon) * (f64::from(j) + 0.5) / f64::from(n);
            for s in stores_near(net, c_lat, c_lon, d_lat.hypot(d_lon) / f64::from(n)).await? {
                let id = string_of(s.get("id"));
                // A Map keeps the first place a key was set and the last value.
                match by_id.iter_mut().find(|(k, _)| *k == id) {
                    Some(slot) => slot.1 = s,
                    None => by_id.push((id, s)),
                }
            }
        }
    }
    Ok(by_id
        .into_iter()
        .map(|(_, s)| s)
        .filter(|s| lon_lat(s).is_some_and(|(lon, lat)| lat >= b.min_lat && lat <= b.max_lat && lon >= b.min_lon && lon <= b.max_lon))
        .collect())
}

fn store_license(s: &Value) -> Option<&'static str> {
    match (truthy_at(s.get("medicalDispensary")), truthy_at(s.get("recDispensary"))) {
        (true, true) => Some("hybrid"),
        (true, false) => Some("medical"),
        (false, true) => Some("recreational"),
        _ => None,
    }
}

pub fn to_source_store(s: &Value, specials: Vec<SourceDeal>) -> SourceStore {
    let empty = json!({});
    let loc = s.get("location").filter(|l| !l.is_null()).unwrap_or(&empty);
    let (lon, lat) = lon_lat(s).unwrap_or((0.0, 0.0));
    let mut services = vec!["storefront"];
    if truthy_at(s.get("offerPickup")) {
        services.push("pickup");
    }
    if truthy_at(s.get("offerCurbsidePickup")) {
        services.push("curbside");
    }
    if truthy_at(s.get("offerDelivery")) {
        services.push("delivery");
    }
    // menuUrl and embeddedMenuUrl are the store's own site when it runs Dutchie there.
    let own = [s.get("menuUrl"), s.get("embeddedMenuUrl")]
        .into_iter()
        .flatten()
        .find(|u| truthy(u) && !js_re!(r"dutchie\.com", "i").is_match(&string_of(Some(u))))
        .map(|u| string_of(Some(u)));
    let address: Vec<String> = [loc.get("ln1"), loc.get("ln2")].into_iter().filter(|v| truthy_at(*v)).map(string_of).collect();
    let state = loc.get("state").filter(|v| truthy(v)).map(|v| string_of(Some(v))).filter(|v| js::len16(v) == 2);
    SourceStore {
        source: "dutchie",
        source_store_id: string_of(s.get("id")),
        slug: or_null(s.get("cName")),
        name: Value::String(js::trim(&string_or_empty(s.get("name"))).to_owned()),
        address: Some(address.join(" ")).filter(|a| !a.is_empty()).map_or(Value::Null, Value::String),
        city: or_null(loc.get("city")),
        state: state.map(|v| v.to_uppercase()),
        zip: or_null(loc.get("zipcode")),
        phone: or_null(s.get("phone")),
        lat: json!(lat),
        lon: json!(lon),
        menu_url: Value::String(format!("https://dutchie.com/dispensary/{}", string_of(s.get("cName")))),
        has_menu: Some(true),
        taxes_included_flag: Value::Null,
        says_out_the_door: None,
        hours: s.pointer("/hoursSettings/inStorePickup/hours").and_then(hours::from_dutchie),
        timezone: or_null(s.get("timezone")),
        license_type: store_license(s).map_or(Value::Null, |l| json!(l)),
        license_number: Value::Null,
        services: json!(services),
        paid_placement: None,
        website: own.map_or(Value::Null, Value::String),
        deals: specials,
        keep_deals_prefix: None,
        raw: s.clone(),
    }
}

const SPECIALS_QUERY: &str = "query FilteredSpecials($specialsFilter: filteredSpecialsInput!) {
  filteredSpecials(filter: $specialsFilter) { specials { _id active name menuDisplayName menuDisplayDescription
    specialType menuType isRecurring recurring { days } startStamp endStamp } } }";

/// The store's current specials, as Dutchie gives them.
pub async fn fetch_specials(net: &Net, store: &Value) -> Result<Vec<Value>, Error> {
    let d = gql(net, SPECIALS_QUERY, json!({ "specialsFilter": { "dispensaryId": or_null(store.get("id")), "current": true } })).await?;
    Ok(d.pointer("/filteredSpecials/specials").and_then(Value::as_array).cloned().unwrap_or_default())
}

/// Dutchie's specials for a store as potHole deals. `now_ms` and `year` date "ends 10/31" lines.
pub fn specials_to_deals(specials: &[Value], store: &Value, now_ms: i64, year: i64) -> Vec<SourceDeal> {
    let hybrid = store_license(store) == Some("hybrid");
    // Dutchie gives a special with no end an end date thousands of years away.
    let no_end_after = date_utc(2100, 0, 1, 0, 0);
    specials
        .iter()
        .filter(|x| x.get("active") != Some(&Value::Bool(false)) && (truthy_at(x.get("menuDisplayName")) || truthy_at(x.get("name"))))
        .map(|x| {
            let shown = if truthy_at(x.get("menuDisplayName")) { x.get("menuDisplayName") } else { x.get("name") };
            let title = js::trim(&string_of(shown)).to_owned();
            let bogo = x.get("specialType").and_then(Value::as_str) == Some("bogo");
            let mut info = classify_deal(&title, None, bogo.then_some("bogo"), now_ms, year);
            let mut days: Vec<u8> = Vec::new();
            if truthy_at(x.get("isRecurring")) {
                for v in x.pointer("/recurring/days").and_then(Value::as_array).into_iter().flatten() {
                    let d = match v {
                        Value::Number(n) => n.as_f64(),
                        _ => ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"]
                            .iter()
                            .position(|d| *d == string_of(Some(v)).to_lowercase())
                            .map(|d| d as f64),
                    };
                    if let Some(d) = d.filter(|d| (0.0..=6.0).contains(d) && d.fract() == 0.0)
                        && !days.contains(&(d as u8))
                    {
                        days.push(d as u8);
                    }
                }
            }
            days.sort_unstable();
            let end = number_of(x.get("endStamp"));
            // A medical-only special matters only at a store that also sells recreational.
            if hybrid && x.get("menuType").and_then(Value::as_str) == Some("medical")
                && !info.eligibility.contains(&model::Eligibility::Medical)
            {
                info.eligibility.push(model::Eligibility::Medical);
            }
            if !days.is_empty() {
                info.weekdays = if days.len() >= 7 { vec![] } else { days };
            }
            if end.is_finite() && end > 0.0 && end < no_end_after as f64 {
                info.ends_at = Some(end as i64);
            }
            let label = x.get("menuDisplayDescription").filter(|v| truthy(v)).map(|v| string_of(Some(v)));
            SourceDeal::from_info(info, string_of(x.get("_id")), label)
        })
        .collect()
}

const PRODUCT_FIELDS: &str = "products { id cName Name brandName type subcategory strainType Options Image medicalPrices recPrices
      medicalSpecialPrices recSpecialPrices medicalOnly recOnly THCContent { unit range } CBDContent { unit range }
      measurements { netWeight { unit values } } POSMetaData { children { option quantity quantityAvailable } } updatedAt }
    queryInfo { totalCount totalPages }";
/// The most menu pages Dutchie answers in one request, each under its own name in the query: 500 items in 0.73 s
/// where one page of 100 takes 0.25 s. A sixth is refused with a 403, whether six pages of one store or one page of
/// six stores (2026-11-22). `POTHOLE_DUTCHIE_PAGES` sets fewer (1 is a page a request, as before).
const PAGES_AT_ONCE: u32 = 5;

fn pages_at_once() -> u32 {
    std::env::var("POTHOLE_DUTCHIE_PAGES").ok().and_then(|v| v.parse().ok()).unwrap_or(PAGES_AT_ONCE).clamp(1, PAGES_AT_ONCE)
}

/// The query for `n` pages of one menu: `p0` to `p{n-1}`, each with its own page number (`$page0`...).
fn products_query(n: u32) -> String {
    use std::fmt::Write;
    let mut q = String::from("query FilteredProducts($productsFilter: productsFilterInput!, $perPage: Int");
    for i in 0..n {
        let _ = write!(q, ", $page{i}: Int");
    }
    q.push_str(") {");
    for i in 0..n {
        let _ = write!(q, "\n  p{i}: filteredProducts(filter: $productsFilter, page: $page{i}, perPage: $perPage) {{\n    {PRODUCT_FIELDS} }}");
    }
    q.push_str(" }");
    q
}

/// Every product a shopper sees on the store's menu, 100 to a page and up to five pages a request. `expected` is the
/// item count of the last read: the first request asks for the pages that many items fill, all five when it isn't
/// known.
pub async fn fetch_menu(net: &Net, store: &Value, expected: Option<u32>) -> Result<Vec<Value>, Error> {
    let mut items: Vec<Value> = Vec::new();
    let mut total = 0.0;
    let pricing = if truthy_at(store.get("recDispensary")) { "rec" } else { "med" };
    let most = pages_at_once();
    let mut ask = expected.map_or(most, |n| n.div_ceil(PAGE).clamp(1, most));
    let mut next = 0;
    loop {
        let mut vars = json!({
            "perPage": PAGE,
            "productsFilter": {
                "dispensaryId": or_null(store.get("id")), "pricingType": pricing, "Status": "Active", "types": [],
                "isKioskMenu": false, "removeProductsBelowOptionThresholds": true, "bypassOnlineThresholds": false,
                // Sorted by name: the default order shifts between pages, so a store came back about 2% short.
                "sortBy": "name", "sortDirection": 1,
            },
        });
        for i in 0..ask {
            vars[format!("page{i}")] = json!(next + i);
        }
        let d = gql(net, &products_query(ask), vars).await?;
        let mut pages = 0.0;
        let mut empty = false;
        for i in 0..ask {
            let fp = &d[format!("p{i}")];
            let batch = fp["products"].as_array().cloned().unwrap_or_default();
            empty |= batch.is_empty();
            items.extend(batch);
            if let Some(t) = fp.pointer("/queryInfo/totalCount").filter(|v| !v.is_null()) {
                total = number_of(Some(t));
            }
            if let Some(p) = fp.pointer("/queryInfo/totalPages").filter(|v| !v.is_null()) {
                pages = number_of(Some(p));
            }
        }
        next += ask;
        if empty || f64::from(next) >= pages {
            break;
        }
        ask = ((pages - f64::from(next)) as u32).clamp(1, most);
    }
    let unique: std::collections::HashSet<String> = items.iter().map(|i| string_of(i.get("id"))).collect();
    // Dutchie's count runs a few percent over what it pages out (sold-out items, it seems): 704 of 732, 108 of 119.
    // Under 90% is a broken answer; at 98% a whole state's menus were kept weeks old over a few missing items
    // (Colorado, 2026-11-17).
    if (unique.len() as f64) < total * 0.9 {
        return Err(Error(format!("{}: got {} menu items, Dutchie says {}", string_of(store.get("cName")), unique.len(), js::num_text(total))));
    }
    Ok(items)
}

/// Dutchie's types as potHole's product types (Weedmaps' names).
fn type_of(t: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match t {
        "Flower" => ("Flower", None),
        "Pre-Rolls" => ("Pre-rolls", None),
        "Vaporizers" => ("Vape Pens", None),
        "Concentrate" => ("Concentrates", None),
        "Edible" => ("Edibles", None),
        "Tincture" => ("Wellness", Some("Tinctures")),
        "Topicals" => ("Wellness", Some("Topicals")),
        "CBD" => ("Wellness", Some("CBD")),
        "Accessories" => ("Gear", Some("Accessories")),
        "Apparel" => ("Gear", Some("Shirts")),
        "Seeds" => ("Other", Some("Seeds")),
        "Clones" => ("Other", Some("Clones")),
        _ => return None,
    })
}

/// "pre_rolls" -> "Pre Rolls": underscores and dashes as spaces, each word's first ASCII letter capitalized.
fn title(s: &str) -> String {
    let spaced = js_re!(r"[-_]+").replace_all(s, " ");
    js_re!(r"\b\w").replace_all(&spaced, |c: &regex::Captures| c[0].to_uppercase()).into_owned()
}

/// "3.5g" -> 3.5, "1/8oz" -> 3.5, "1oz" -> 28; None for anything else ("100mg", "N/A").
fn option_grams(o: &str) -> Option<f64> {
    let lower = js::trim(o).to_lowercase();
    let s = js_re!(r"\s+").replace_all(&lower, "");
    if let Some(m) = js_re!(r"^(\d*\.?\d+)g$").captures(&s) {
        return Some(js::number(&m[1]));
    }
    if let Some(m) = js_re!(r"^(\d+)\/(\d+)oz$").captures(&s) {
        return Some(js::number(&m[1]) / js::number(&m[2]) * GRAMS_PER_OUNCE);
    }
    js_re!(r"^(\d*\.?\d+)oz$").captures(&s).map(|m| js::number(&m[1]) * GRAMS_PER_OUNCE)
}

/// The largest positive number in a potency's range.
fn top(c: Option<&Value>) -> Option<f64> {
    let r = c?.get("range").filter(|r| !r.is_null())?;
    let list: Vec<f64> = r.as_array()?.iter().map(|v| number_of(Some(v))).filter(|n| n.is_finite() && *n > 0.0).collect();
    list.into_iter().reduce(f64::max)
}

fn unit_of(u: Option<&Value>) -> Option<&'static str> {
    let s = string_of(u);
    if js_re!(r"^milligrams?$", "i").is_match(&s) {
        Some("mg")
    } else if js_re!(r"^percentage$", "i").is_match(&s) {
        Some("%")
    } else {
        None
    }
}

fn nonzero(n: Option<f64>) -> Option<f64> {
    n.filter(|n| *n != 0.0 && !n.is_nan())
}

#[derive(Clone, Debug, PartialEq)]
struct Tier {
    price: f64,
    original_price: Option<f64>,
    on_sale: bool,
    label: String,
    weight_g: Option<f64>,
    weight_source: String,
    stock: Option<i64>,
}

/// One product as potHole menu items: one item, or two (medical and recreational) when a store that sells both has
/// different prices for them.
pub fn normalize_item(p: &Value, store: &Value, brands: Option<&BrandFinder>) -> Vec<NormalizedItem> {
    let name = js::trim(&string_or_empty(p.get("Name"))).to_owned();
    let (mut product_type, mut subtype) = type_of(&string_of(p.get("type"))).unwrap_or(("Other", None));
    let subcategory = string_or_empty(p.get("subcategory"));
    let sub = truthy_at(p.get("subcategory")).then(|| title(&string_of(p.get("subcategory"))));
    let vape = js_re!(r"\b(vape|cart|carts|cartridge|disposable|pod|510|all[\s-]?in[\s-]?one|aio)\b", "i");
    let preroll = js_re!(r"\b(pre[\s-]?rolls?|joints?|blunts?)\b", "i");
    if product_type == "Concentrates" && vape.is_match(&name) {
        product_type = "Vape Pens";
    } else if product_type == "Concentrates" && preroll.is_match(&name) {
        product_type = "Infused Pre-rolls";
    }
    if product_type == "Pre-rolls"
        && (js_re!("infused", "i").is_match(&subcategory) || forms::is_infused("Pre-rolls", None, &name) == Some(true))
    {
        product_type = "Infused Pre-rolls";
    }
    let subtype: Option<String> = if product_type == "Vape Pens" {
        let both = format!("{subcategory} {name}");
        Some(if js_re!(r"disposable|all[\s-]?in[\s-]?one|\baio\b", "i").is_match(&both) {
            "Disposable"
        } else if js_re!("batter", "i").is_match(&subcategory) {
            "Batteries"
        } else {
            "Cartridge"
        }
        .to_owned())
    } else {
        subtype.take().map(str::to_owned).or(sub)
    };

    let thc = top(p.get("THCContent"));
    let thc_unit = thc.and(unit_of(p.pointer("/THCContent/unit")));
    let options: Vec<String> = p.get("Options").and_then(Value::as_array).map_or(vec![], |o| o.iter().map(|v| string_of(Some(v))).collect());
    let net = p.pointer("/measurements/netWeight").filter(|n| truthy(n));
    let net_values = net.and_then(|n| n.get("values")).and_then(Value::as_array);
    let net_g = |idx: usize| -> Option<f64> {
        let net = net?;
        let v = number_of(net_values.and_then(|a| a.get(idx)));
        if options.len() != net_values.map_or(0, Vec::len) || !(v > 0.0) {
            return None;
        }
        let unit = string_of(net.get("unit"));
        if js_re!(r"^milligrams?$", "i").is_match(&unit) {
            Some(v / 1000.0)
        } else if js_re!(r"^grams?$", "i").is_match(&unit) {
            Some(v)
        } else {
            None
        }
    };
    // Edibles give THC as a percent of the package; the dose is the largest "100mg" in the name, else that percent
    // of the package weight. The TypeScript's (?<![x×]\s?) is the `allowed` check here.
    let after_x = |before: &str| {
        let mut back = before.chars().rev();
        let is_x = |c: Option<char>| matches!(c, Some('x' | 'X' | '×'));
        let c1 = back.next();
        !(is_x(c1) || (c1.is_some_and(js::is_space) && is_x(back.next())))
    };
    let mg_re = js_re!(r"(\d+(?:,\d{3})*(?:\.\d+)?)\s*mg\b", "i");
    let name_mg = js::captures_not_after(mg_re, &name, after_x)
        .iter()
        .map(|m| js::number(&m[1].replace(',', "")))
        .fold(0.0, f64::max);
    // `??` here: a "0g" option stays 0 (and gives no dose) rather than falling back to the net weight.
    let pkg_g = if options.len() == 1 { option_grams(&options[0]).or_else(|| net_g(0)) } else { None };
    let thc_mg = if thc_unit == Some("mg") {
        thc
    } else if by_dose(product_type) {
        if name_mg > 0.0 {
            Some(name_mg)
        } else {
            match (nonzero(thc), nonzero(pkg_g)) {
                (Some(t), Some(g)) => round(Some(t * g * 10.0), 0),
                _ => None,
            }
        }
    } else {
        None
    };
    let cbd = top(p.get("CBDContent"));
    let cbd_unit = cbd.and(unit_of(p.pointer("/CBDContent/unit")));
    let from_name = strain_from_name(&name);
    // "Indica-Hybrid" and "Sativa-Hybrid" count as hybrids; "THC", "CBD" and "N/A" say nothing.
    let strain = string_or_empty(p.get("strainType"));
    let tag = if js_re!("hybrid", "i").is_match(&strain) {
        Some("Hybrid")
    } else if js_re!(r"^(indica|sativa)$", "i").is_match(&strain) {
        Some(if strain.eq_ignore_ascii_case("indica") { "Indica" } else { "Sativa" })
    } else {
        None
    };
    let name_weight = weight_from_name(&name);
    let pack = pack_size(&name);
    let children: Vec<&Value> = p.pointer("/POSMetaData/children").and_then(Value::as_array).map_or(vec![], |c| c.iter().collect());

    let tiers_for = |prices: Option<&Value>, specials: Option<&Value>| -> Vec<Tier> {
        options
            .iter()
            .enumerate()
            .filter_map(|(idx, label)| {
                let price = number_of(prices.and_then(|p| p.get(idx)));
                if !(price > 0.0) {
                    return None;
                }
                let mut grams = nonzero(option_grams(label));
                let mut source = if grams.is_some() { "size option" } else { "" }.to_owned();
                // A store's option that dropped the name's decimal ("1875g" for "3pk 1.875g"): the name's size.
                // (Ten times is a real multipack's size: "10pk 0.5g" as 5 g.)
                if let (Some(g), Some(nw)) = (grams, nonzero(name_weight))
                    && [100.0, 1000.0].iter().any(|k| (g - nw * k).abs() < 0.01 * g && (pack.is_none() || *k == 1000.0))
                {
                    grams = Some(nw);
                    source = "parsed from name".into();
                }
                if grams.is_none() {
                    grams = nonzero(net_g(idx));
                    if grams.is_some() {
                        source = "net weight".into();
                    }
                }
                if grams.is_none() && nonzero(name_weight).is_some() {
                    grams = name_weight;
                    source = "parsed from name".into();
                }
                let special = number_of(specials.and_then(|s| s.get(idx)));
                let on_sale = special > 0.0 && special < price;
                // How many of this size the store has (Dutchie's POS count).
                let child = children.iter().find(|c| c.get("option").and_then(Value::as_str) == Some(label.as_str()));
                let left = child.map_or(f64::NAN, |c| {
                    let q = c.get("quantityAvailable").filter(|v| !v.is_null()).or(c.get("quantity"));
                    number_of(q)
                });
                Some(Tier {
                    price: if on_sale { special } else { price },
                    original_price: on_sale.then_some(price),
                    on_sale,
                    label: label.clone(),
                    weight_g: grams,
                    weight_source: source,
                    stock: left.is_finite().then(|| left.floor().max(0.0) as i64),
                })
            })
            .collect()
    };

    let to_prices = |mut tiers: Vec<Tier>| -> Vec<NormalizedPrice> {
        if let Some(t) = tiers.first()
            && let Some((w, source)) = pack_change(tiers.len(), t.price, t.weight_g, pack)
        {
            tiers[0].weight_g = w;
            tiers[0].weight_source = source;
        }
        let n = tiers.len();
        tiers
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
                    label: Value::String(t.label),
                    weight_g: round(t.weight_g, 3),
                    weight_source: t.weight_source,
                    price_per_g: price_per_gram(Some(t.price), t.weight_g, product_type),
                    price_per100mg_thc: price_per_100mg(Some(t.price), thc_mg, product_type),
                    flags,
                    stock: Some(t.stock),
                }
            })
            .collect()
    };

    let brand = p.get("brandName").filter(|b| truthy(b)).map(|b| string_of(Some(b)));
    let key_brand = brand.clone().or_else(|| brands.and_then(|b| b.find(&name)).map(str::to_owned));
    let image = p.get("Image").filter(|i| truthy(i)).map(|i| string_of(Some(i)))
        .filter(|i| !js_re!(r"-stock-|placeholder", "i").is_match(i));
    let product_id = p.get("cName").filter(|v| !v.is_null()).or(p.get("id"));
    let base = |source_item_id: String, license: Option<&str>, prices: Vec<NormalizedPrice>| NormalizedItem {
        source_item_id,
        name: name.clone(),
        brand: brand.clone(),
        product_type: product_type.to_owned(),
        subtype: subtype.clone(),
        strain_type: from_name.map(|s| s.text()).or(tag),
        form: forms::product_form(product_type, subtype.as_deref(), &name).map(|f| f.text()),
        infused: forms::is_infused(product_type, subtype.as_deref(), &name),
        thc,
        thc_unit: thc_unit.map(str::to_owned),
        thc_mg,
        cbd,
        cbd_unit: cbd_unit.map(str::to_owned),
        item_url: Some(format!("https://dutchie.com/dispensary/{}/product/{}", string_of(store.get("cName")), string_of(product_id))),
        source_updated_at: or_null(p.get("updatedAt")),
        license_type: license.map(str::to_owned),
        product_key: product_key(&name, key_brand.as_deref(), product_type, thc_mg),
        catalog_id: None,
        image_url: image.clone(),
        name_parts: NamePartsJson::from(split_name(&name, key_brand.as_deref(), Some(product_type))),
        strain_source: if from_name.is_some() { Some("name") } else if tag.is_some() { Some("Dutchie strain") } else { None },
        thca: None,
        terpenes: None,
        deal_title: None,
        pack_count: pack.map(|p| p.count),
        prices,
    };
    let med = tiers_for(p.get("medicalPrices"), p.get("medicalSpecialPrices"));
    let rec = tiers_for(p.get("recPrices"), p.get("recSpecialPrices"));
    let sells_med = truthy_at(store.get("medicalDispensary")) && !truthy_at(p.get("recOnly")) && !med.is_empty();
    let sells_rec = truthy_at(store.get("recDispensary")) && !truthy_at(p.get("medicalOnly")) && !rec.is_empty();
    let id = string_of(p.get("id"));
    if sells_med && sells_rec && med != rec {
        return vec![
            base(format!("{id}:med"), Some("medical"), to_prices(med)),
            base(format!("{id}:rec"), Some("recreational"), to_prices(rec)),
        ];
    }
    if !sells_med && !sells_rec {
        return vec![];
    }
    let only = if sells_med && sells_rec { None } else if sells_med { Some("medical") } else { Some("recreational") };
    // A single-license store's items follow the store's type, as on Weedmaps.
    let hybrid = truthy_at(store.get("medicalDispensary")) && truthy_at(store.get("recDispensary"));
    vec![base(id, if hybrid { only } else { None }, to_prices(if sells_rec { rec } else { med }))]
}

/// What a capture of one area holds: the raw answers, so the TypeScript and the Rust can both normalize them.
pub async fn capture(net: &Net, b: &Bbox) -> Result<Value, Error> {
    let stores = list_stores(net, b).await?;
    let mut specials = HashMap::new();
    let mut menus = HashMap::new();
    // A store whose menu fails is left out, as a refresh counts it failed and goes on.
    let mut failures = HashMap::new();
    for s in &stores {
        let id = string_of(s.get("id"));
        specials.insert(id.clone(), Value::Array(fetch_specials(net, s).await?));
        match fetch_menu(net, s, None).await {
            Ok(m) => {
                menus.insert(id, Value::Array(m));
            }
            Err(e) => {
                failures.insert(id, Value::String(e.to_string()));
            }
        }
    }
    Ok(json!({ "stores": stores, "specials": specials, "menus": menus, "failures": failures }))
}
