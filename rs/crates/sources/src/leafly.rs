//! Leafly: store lists from the public city pages, and store details, deals and menus from the JSON API
//! (consumer-api.leafly.com) Leafly's own pages call (`src/ingest/leafly.ts`).

use crate::types::{or_null, NamePartsJson, NormalizedItem, NormalizedPrice, SourceDeal, SourceStore};
use crate::{coalesce, first_truthy, Bbox, Error};
use net::Net;
use normalize::js::{self, js_re, number_of, string_of, string_or_empty, truthy, truthy_at};
use normalize::products::{pack_change, pack_size, product_key, split_name, strain_from_name, BrandFinder};
use normalize::weights::{by_dose, price_per_100mg, price_per_gram, round, weight_from_name, weights_conflict, GRAMS_PER_OUNCE};
use normalize::{classify_deal, forms, hours};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const PAGE_DELAY: Duration = Duration::from_millis(1000);
const CONSUMER_API: &str = "https://consumer-api.leafly.com/api/dispensaries/v1";
/// The API's largest page: 60 is answered, 61 and up are refused (2026-11-22; 50 until then).
const MENU_PAGE: u64 = 60;
/// 3 s until 2026-11-18, then 1 s (Joseph) after 25 stores each at 3/2/1 s and a 120-store soak at 1 s
/// (`pothole-cli pace`); 500 ms and 250 ms drew 429s on about a third of stores. 700 ms (2026-11-19) after 25 each at
/// 900/800/700 ms and a 120-store soak at 700 ms (0.48 s an answer), none refused.
const MENU_DELAY_MS: u64 = 700;

static PACE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The pause between menu requests: `MENU_DELAY_MS`, or `POTHOLE_LEAFLY_DELAY_MS`, or what `set_pace_ms` set (the
/// pace test).
fn menu_delay() -> Duration {
    let mut ms = PACE_MS.load(std::sync::atomic::Ordering::Relaxed);
    if ms == 0 {
        ms = std::env::var("POTHOLE_LEAFLY_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(MENU_DELAY_MS);
        PACE_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
    }
    Duration::from_millis(ms)
}

/// Sets the pause between menu requests (`pothole-cli pace`).
pub fn set_pace_ms(ms: u64) {
    PACE_MS.store(ms.max(1), std::sync::atomic::Ordering::Relaxed);
}
/// Menus Leafly hasn't seen updated in this many days are skipped (Joseph, 2026-10-16).
pub const STALE_MENU_DAYS: f64 = 30.0;
/// Prefix of the ids of deals read from a store's menu page (not the city page).
pub const MENU_DEAL_PREFIX: &str = "menu:";
/// Leafly's listings stop at 300 stores (10 pages of 30; page 11 is a 404), seen 2026-10-19.
pub const LISTING_CAP: f64 = 300.0;
const PER_PAGE: usize = 30;

async fn get(net: &Net, url: &str, delay: Duration) -> Result<net::Response, Error> {
    let res = net.get(url, delay).await?;
    if !res.ok() {
        return Err(Error(format!("{} from {url}", res.status)));
    }
    Ok(res)
}

/// One city page's `storeLocatorResults` (from its `__NEXT_DATA__`), e.g. ("oklahoma", "miami", 1).
pub async fn city_page(net: &Net, state_slug: &str, town: &str, page: u32) -> Result<Value, Error> {
    let town = if town.is_empty() { String::new() } else { format!("/{town}") };
    let page_q = if page > 1 { format!("?page={page}") } else { String::new() };
    let html = get(net, &format!("https://www.leafly.com/dispensaries/{state_slug}{town}{page_q}"), PAGE_DELAY).await?.text();
    let data = js_re!(r#"<script id="__NEXT_DATA__" type="application\/json">([\s\S]*?)<\/script>"#)
        .captures(&html)
        .and_then(|m| serde_json::from_str::<Value>(&m[1]).ok());
    Ok(data.and_then(|d| d.pointer("/props/pageProps/storeLocatorResults").filter(|v| !v.is_null()).cloned()).unwrap_or(json!({})))
}

pub struct PageStores {
    pub stores: Vec<Value>,
    pub max_miles: f64,
    pub total: Option<f64>,
}

/// A city page's stores, how far they reach, and the total Leafly gives. Sponsored and spotlight results are paid
/// placements; they're tagged, never ranked higher.
pub fn stores_on_page(results: &Value) -> PageStores {
    let empty = json!({});
    let data = results.get("data").filter(|v| !v.is_null()).unwrap_or(&empty);
    let mut stores: Vec<Value> = data.get("organicStores").and_then(Value::as_array).cloned().unwrap_or_default();
    for (key, tag) in [("sponsoredStores", "sponsored"), ("spotlightStores", "spotlight")] {
        for s in data.get(key).and_then(Value::as_array).into_iter().flatten() {
            let mut s = s.clone();
            if let Some(o) = s.as_object_mut() {
                o.insert("_placement".into(), json!(tag));
            }
            stores.push(s);
        }
    }
    let max_miles = stores
        .iter()
        .map(|s| s.get("distanceMi").filter(|v| !v.is_null()).map_or(0.0, |v| number_of(Some(v))))
        .fold(0.0, |a: f64, b| if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) });
    let total = coalesce(&[results.pointer("/metadata/pagination/totalCount"), results.pointer("/metadata/totalCount")]);
    PageStores { stores, max_miles, total: total.as_f64() }
}

/// A town's pages until results get farther than `radius_miles`, each page's results kept as they came.
pub async fn town_pages(net: &Net, state_slug: &str, town: &str, radius_miles: f64, max_pages: u32) -> Result<Vec<Value>, Error> {
    let mut out = Vec::new();
    for page in 1..=max_pages {
        let r = match city_page(net, state_slug, town, page).await {
            Ok(r) => r,
            // Past the last page Leafly answers 404.
            Err(e) if page > 1 && e.0.starts_with("404 ") => break,
            Err(e) => return Err(e),
        };
        let p = stores_on_page(&r);
        out.push(r);
        if p.stores.len() < PER_PAGE || p.total.is_some_and(|t| (page as usize * PER_PAGE) as f64 >= t) {
            break;
        }
        if p.max_miles > radius_miles {
            break;
        }
    }
    Ok(out)
}

/// Leafly's paid listing tiers; "info" is the free one.
fn paid_tier(t: Option<&Value>) -> bool {
    matches!(t.and_then(Value::as_str), Some("basic" | "standard" | "pro" | "premium"))
}

pub fn to_source_store(s: &Value, now_ms: i64, year: i64) -> SourceStore {
    let empty = json!({});
    let a = s.get("address").filter(|v| !v.is_null()).unwrap_or(&empty);
    let placement = if truthy_at(s.get("_placement")) {
        Some(format!("Leafly {}", string_of(s.get("_placement"))))
    } else if truthy_at(s.get("merchandisingCampaignId")) {
        Some("Leafly sponsored".into())
    } else if paid_tier(s.get("featureTier")) {
        Some(format!("Leafly {}", string_of(s.get("featureTier"))))
    } else {
        None
    };
    let deal = s.get("mostRecentActiveDeal").filter(|d| !d.is_null());
    let deals = match deal.filter(|d| truthy_at(d.get("title"))) {
        Some(d) => {
            let label = d.get("discountLabel").filter(|v| !v.is_null()).map(|v| string_of(Some(v)));
            let kind = d.get("externalKind").and_then(Value::as_str);
            let info = classify_deal(&string_of(d.get("title")), label.as_deref(), kind, now_ms, year);
            vec![SourceDeal::from_info(info, string_of(d.get("id")), label)]
        }
        None => vec![],
    };
    let address: Vec<String> = [a.get("address1"), a.get("address2")].into_iter().filter(|v| truthy_at(*v)).map(string_of).collect();
    let path = match coalesce(&[s.get("path")]) {
        Value::Null => format!("/dispensary-info/{}", string_of(s.get("slug"))),
        p => string_of(Some(&p)),
    };
    let main_tag = s.get("mainTag").and_then(Value::as_str);
    SourceStore {
        source: "leafly",
        source_store_id: string_of(s.get("id")),
        slug: or_null(s.get("slug")),
        name: or_null(s.get("name")),
        address: Some(address.join(" ")).filter(|a| !a.is_empty()).map_or(Value::Null, Value::String),
        city: coalesce(&[a.get("city")]),
        state: a.get("state").and_then(Value::as_str).and_then(model::State::parse).map(|st| st.usps().to_owned()),
        zip: coalesce(&[a.get("zip")]),
        phone: coalesce(&[s.get("phone")]),
        lat: or_null(a.get("lat")),
        lon: or_null(a.get("lon")),
        menu_url: Value::String(format!("https://www.leafly.com{path}")),
        has_menu: s.get("hasMenuItems").and_then(Value::as_bool),
        taxes_included_flag: Value::Null,
        says_out_the_door: None,
        hours: hours::from_leafly(s.get("schedules").unwrap_or(&Value::Null), s.pointer("/openStatus/isOpen24Hours") == Some(&Value::Bool(true))),
        timezone: coalesce(&[s.get("timeZone")]),
        license_type: match main_tag {
            Some("MED") => json!("medical"),
            Some("REC") => json!("recreational"),
            _ => Value::Null,
        },
        license_number: Value::Null,
        services: Value::Null,
        paid_placement: placement,
        website: Value::Null,
        deals,
        // The menu page's deals are only replaced when the menu is refreshed.
        keep_deals_prefix: Some(Some(MENU_DEAL_PREFIX.into())),
        raw: s.clone(),
    }
}

/// The store's details: when Leafly last saw its menu updated, its license and website.
pub async fn fetch_details(net: &Net, slug: &str) -> Result<Value, Error> {
    let d = get(net, &format!("{CONSUMER_API}/{slug}"), menu_delay()).await?.json().map_err(|e| Error(e.to_string()))?;
    let dispensary = match d.get("data").filter(|v| !v.is_null()) {
        Some(x) => x.clone(),
        None => d,
    };
    if !dispensary.as_object().is_some_and(|o| o.contains_key("hasMenuItems")) {
        return Err(Error(format!("{slug}: no store details from Leafly")));
    }
    Ok(dispensary)
}

/// The store's deals, as its menu page lists them.
pub async fn fetch_deals(net: &Net, slug: &str) -> Result<Vec<Value>, Error> {
    let deals = get(net, &format!("{CONSUMER_API}/{slug}/deals"), menu_delay()).await?.json().map_err(|e| Error(e.to_string()))?;
    Ok(deals.get("data").and_then(Value::as_array).cloned().unwrap_or_default())
}

/// Whether the listing (a city page's store) says the store has no deals on its menu page: `activeMenuDealsCount` is
/// 0. Then the deals aren't asked for: of 28 stores in Tulsa, Denver and Detroit, every one listed with 0 had none
/// (2026-11-23). A listing without the count says nothing.
pub fn lists_no_deals(listing: &Value) -> bool {
    listing.get("activeMenuDealsCount").and_then(Value::as_f64) == Some(0.0)
}

/// What the store's menu page shows: store details (last menu update, license, website) and its deals.
pub async fn fetch_menu_page(net: &Net, slug: &str) -> Result<(Value, Vec<Value>), Error> {
    let dispensary = fetch_details(net, slug).await?;
    Ok((dispensary, fetch_deals(net, slug).await?))
}

/// Days since Leafly last saw the menu updated; None when it doesn't say.
pub fn menu_age_days(dispensary: &Value, now_ms: i64) -> Option<f64> {
    let t = dispensary.get("lastMenuUpdate").and_then(Value::as_str)?.parse::<jiff::Timestamp>().ok()?;
    Some((now_ms - t.as_millisecond()) as f64 / 86_400_000.0)
}

fn item_id(i: &Value) -> String {
    string_of(Some(&match coalesce(&[i.get("menuItemId")]) {
        Value::Null => or_null(i.get("id")),
        v => v,
    }))
}

/// Every item on the menu, 60 at a time.
pub async fn fetch_menu_items(net: &Net, slug: &str, expected: f64) -> Result<Vec<Value>, Error> {
    let mut items = Vec::new();
    let mut total = expected;
    let mut skip = 0;
    loop {
        // Sorted by name: the default (relevance) order shifts between pages, so about 3% of items got skipped while
        // others came twice.
        let url = format!("{CONSUMER_API}/{slug}/menu_items?skip={skip}&take={MENU_PAGE}&sort%5B0%5D%5Bmenu_item_name%5D=asc");
        let d = get(net, &url, menu_delay()).await?.json().map_err(|e| Error(e.to_string()))?;
        let batch = d.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
        let empty = batch.is_empty();
        items.extend(batch);
        if let Some(t) = d.pointer("/metadata/totalCount").filter(|v| !v.is_null()) {
            total = number_of(Some(t));
        }
        if empty || (skip + MENU_PAGE) as f64 >= total {
            break;
        }
        skip += MENU_PAGE;
    }
    // The menu can change while it's paged; a couple of items either way is fine, a short menu isn't.
    let unique: std::collections::HashSet<String> = items.iter().map(item_id).collect();
    if (unique.len() as f64) < total * 0.98 {
        return Err(Error(format!("{slug}: got {} menu items, Leafly says {}", unique.len(), js::num_text(total))));
    }
    Ok(items)
}

/// The store's deals from its menu page, with the days and end date Leafly gives.
pub fn menu_deals(deals: &[Value], now_ms: i64, year: i64) -> Vec<SourceDeal> {
    deals
        .iter()
        .filter(|d| truthy_at(d.get("title")) && d.get("active") != Some(&Value::Bool(false)))
        .map(|d| {
            let label = d.get("discountLabel").filter(|v| !v.is_null()).map(|v| string_of(Some(v)));
            let kind = d.get("kind").and_then(Value::as_str);
            let mut info = classify_deal(&string_of(d.get("title")), label.as_deref(), kind, now_ms, year);
            let mut days: Vec<u8> = Vec::new();
            for n in d.get("daysOfWeek").and_then(Value::as_array).into_iter().flatten() {
                let name = string_of(Some(n)).to_lowercase();
                let day = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"].iter().position(|x| *x == name);
                if let Some(day) = day.map(|d| d as u8).filter(|d| !days.contains(d)) {
                    days.push(day);
                }
            }
            days.sort_unstable();
            if truthy_at(d.get("isMedical")) && !truthy_at(d.get("isRecreational")) && !info.eligibility.contains(&model::Eligibility::Medical) {
                info.eligibility.push(model::Eligibility::Medical);
            }
            if info.kind.is_none() && kind == Some("bogo") {
                info.kind = Some(model::DealKind::Bogo);
            }
            if info.pct.is_none() && d.get("discountType").and_then(Value::as_str) == Some("percent") && truthy_at(d.get("discountAmount")) {
                info.pct = Some(number_of(d.get("discountAmount")));
            }
            // Every day of the week means no particular day.
            if !days.is_empty() {
                info.weekdays = if days.len() >= 7 { vec![] } else { days };
            }
            let ends = d.get("endsAt").filter(|v| !v.is_null()).map(|v| string_of(Some(v)));
            let mut deal = SourceDeal::from_info(info, format!("{MENU_DEAL_PREFIX}{}", string_of(d.get("id"))), label);
            if ends.is_some() {
                deal.ends_at = ends;
            }
            deal
        })
        .collect()
}

/// The city-page store with what its menu page adds: license, website and every deal.
pub fn with_menu_page(mut src: SourceStore, dispensary: &Value, deals: &[Value], now_ms: i64, year: i64) -> SourceStore {
    let deals = menu_deals(deals, now_ms, year);
    let ids: Vec<&str> = deals.iter().map(|d| d.source_deal_id.as_str()).collect();
    src.license_number = match first_truthy(&[dispensary.get("licenseNumber")]) {
        Value::Null => src.license_number,
        v => v,
    };
    src.website = match first_truthy(&[dispensary.get("website")]) {
        Value::Null => src.website,
        v => v,
    };
    src.deals.retain(|d| !ids.contains(&format!("{MENU_DEAL_PREFIX}{}", d.source_deal_id).as_str()));
    src.deals.extend(deals);
    src.keep_deals_prefix = Some(None);
    src
}

/// Leafly's categories as potHole's product types (Weedmaps' names).
fn category(c: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match c {
        "Flower" => ("Flower", None),
        "PreRoll" => ("Pre-rolls", None),
        "Cartridge" => ("Vape Pens", None),
        "Concentrate" => ("Concentrates", None),
        "Edible" => ("Edibles", None),
        "Topical" => ("Wellness", Some("Topicals")),
        "Tincture" => ("Wellness", Some("Tinctures")),
        "Accessory" => ("Gear", None),
        "Other" => ("Other", None),
        _ => return None,
    })
}

/// Stores file plenty under Leafly's "Other": gummies, capsules, vapes, shirts. The name decides those; the first rule
/// that matches wins, and anything else stays "Other".
fn other_by_name(name: &str) -> Option<&'static str> {
    let rules: [(&regex::Regex, &str); 7] = [
        (js_re!(r"\b(tee|t-shirt|shirt|hoodie|crew\s*neck|long\s*sleeve|hat|beanie|sticker|lighter|grinder|papers?|cones?\s*loader|loader|tray|pipe|bong|rig|torch)\b", "i"), "Gear"),
        (js_re!(r"\b(vape|cart|carts|cartridge|disposable|pod|510)\b", "i"), "Vape Pens"),
        (js_re!(r"\b(pre-?rolls?|joints?|blunts?)\b", "i"), "Pre-rolls"),
        // Before concentrates: "Rosin Gummies" and "Hash Infused Chocolate" are edibles.
        (js_re!(r"\b(gumm(y|ies)|chocolates?|mints?|lozenges?|candy|cookies?|brownies?|chews?|caramels?|edibles?)\b", "i"), "Edibles"),
        (js_re!(r"\b(rosin|resin|badder|budder|sauce|diamonds|shatter|crumble|wax|hash|kief|distillate)\b", "i"), "Concentrates"),
        (js_re!(r"\b(capsules?|tinctures?|topicals?|balm|lotion|salve|rso|feco|patch(es)?|transdermal)\b", "i"), "Wellness"),
        (js_re!(r"\[\d+\s*pk\]|\(\d+\s*mg\b", "i"), "Edibles"),
    ];
    rules.iter().find(|(re, _)| re.is_match(name)).map(|(_, t)| *t)
}

fn slugify(s: &str) -> String {
    let lower = s.to_lowercase();
    let dashed = js_re!(r"[^a-z0-9]+").replace_all(&lower, "-");
    js_re!(r"^-+|-+$").replace_all(&dashed, "").into_owned()
}

fn unit_of(u: Option<&Value>) -> Option<&'static str> {
    let s = string_of(u);
    if js_re!(r"^(?:mg|milligrams?)$", "i").is_match(&s) {
        Some("mg")
    } else if js_re!(r"^(?:percent|%)$", "i").is_match(&s) {
        Some("%")
    } else {
        None
    }
}

struct Tier {
    price: f64,
    original_price: Option<f64>,
    on_sale: bool,
    label: Value,
    weight_g: Option<f64>,
    weight_source: String,
}

pub fn normalize_item(i: &Value, store_slug: &str, brands: Option<&BrandFinder>) -> NormalizedItem {
    let name = string_or_empty(i.get("name"));
    let (mut product_type, mut subtype) = category(&string_of(i.get("productCategory"))).unwrap_or(("Other", None));
    if product_type == "Other" {
        product_type = other_by_name(&name).unwrap_or("Other");
    }
    if product_type == "Pre-rolls" && forms::is_infused("Pre-rolls", None, &name) == Some(true) {
        product_type = "Infused Pre-rolls";
    }
    if product_type == "Vape Pens" {
        subtype = Some(if js_re!(r"disposable|all[\s-]?in[\s-]?one|\baio\b", "i").is_match(&name) { "Disposable" } else { "Cartridge" });
    }
    let thc = (number_of(i.get("thcContent")) > 0.0).then(|| number_of(i.get("thcContent")));
    let thc_unit = thc.and(unit_of(i.get("thcUnit")));
    let thc_mg = if thc_unit == Some("mg") { thc } else { None };
    let cbd = (number_of(i.get("cbdContent")) > 0.0).then(|| number_of(i.get("cbdContent")));
    let cbd_unit = cbd.and(unit_of(i.get("cbdUnit")));
    let strain_tag = i.pointer("/strain/category").and_then(Value::as_str);
    let from_name = strain_from_name(&name).map(|s| s.text());
    let from_tag = strain_tag.and_then(|t| ["Indica", "Sativa", "Hybrid"].into_iter().find(|x| *x == t));
    let name_weight = weight_from_name(&name);
    let pack = pack_size(&name);
    let nonzero = |x: Option<f64>| x.filter(|v| *v != 0.0 && !v.is_nan());

    let variants: Vec<&Value> = i.get("variants").and_then(Value::as_array).map_or(vec![], |v| v.iter().collect());
    let mut tiers = Vec::new();
    for v in &variants {
        let Some(price) = v.get("price").filter(|p| !p.is_null()) else { continue };
        let price = number_of(Some(price));
        let qty = number_of(v.get("quantity"));
        let unit = v.get("unit").and_then(Value::as_str);
        let mut grams = match unit {
            Some("g") if qty > 0.0 => Some(qty),
            Some("oz") if qty > 0.0 => Some(qty * GRAMS_PER_OUNCE),
            _ => None,
        };
        let mut source = if nonzero(grams).is_some() { format!("variant ({})", string_of(v.get("unit"))) } else { String::new() };
        if nonzero(grams).is_none() && nonzero(name_weight).is_some() {
            grams = name_weight;
            source = "parsed from name".into();
        }
        // A sale shows as the size's deal with its discounted price (in cents).
        let sale = v.pointer("/deal/discountedPrice").filter(|d| truthy(d)).map(|d| number_of(Some(d)) / 100.0);
        let on_sale = sale.is_some_and(|s| s < price);
        tiers.push(Tier {
            price: if on_sale { sale.unwrap() } else { price },
            original_price: on_sale.then_some(price),
            on_sale,
            label: coalesce(&[v.get("normalizedQuantityLabel"), v.get("displayQuantity")]),
            weight_g: grams,
            weight_source: source,
        });
    }
    // A multipack listed at the size of one piece is priced for the pack.
    if let Some(t) = tiers.first()
        && let Some((w, source)) = pack_change(tiers.len(), t.price, t.weight_g, pack)
    {
        tiers[0].weight_g = w;
        tiers[0].weight_source = source;
    }
    let n = tiers.len();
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
                price_per100mg_thc: price_per_100mg(Some(t.price), thc_mg, product_type),
                flags,
                stock: None,
            }
        })
        .collect();

    let brand = match first_truthy(&[i.get("brandName"), i.pointer("/brand/name")]) {
        Value::Null => None,
        b => Some(string_of(Some(&b))),
    };
    let key_brand = brand.clone().or_else(|| brands.and_then(|b| b.find(&name)).map(str::to_owned));
    let image = i.get("imageUrl").and_then(Value::as_str);
    let deal_text = match coalesce(&[i.pointer("/deal/title"), i.pointer("/offers/0/title")]) {
        Value::Null => variants.iter().find(|v| truthy_at(v.pointer("/deal/title"))).map_or(Value::Null, |v| or_null(v.pointer("/deal/title"))),
        t => t,
    };
    let menu_item = i.get("menuItemId").filter(|v| truthy(v));
    NormalizedItem {
        source_item_id: item_id(i),
        name: name.clone(),
        brand,
        product_type: product_type.to_owned(),
        subtype: subtype.map(str::to_owned),
        strain_type: from_name.or(from_tag),
        form: forms::product_form(product_type, subtype, &name).map(|f| f.text()),
        infused: forms::is_infused(product_type, subtype, &name),
        thc,
        thc_unit: thc_unit.map(str::to_owned),
        thc_mg,
        cbd,
        cbd_unit: cbd_unit.map(str::to_owned),
        item_url: Some(match menu_item {
            Some(m) => format!("https://www.leafly.com/dispensary-info/{store_slug}/p/{}/{}", string_of(Some(m)), slugify(&name)),
            None => format!("https://www.leafly.com/dispensary-info/{store_slug}/menu"),
        }),
        source_updated_at: Value::Null,
        // Leafly marks medical items; anything else follows the store's type.
        license_type: (i.get("medical") == Some(&Value::Bool(true))).then(|| "medical".into()),
        product_key: product_key(&name, key_brand.as_deref(), product_type, thc_mg),
        catalog_id: None,
        image_url: image.filter(|i| !js_re!("placeholder|default", "i").is_match(i)).map(str::to_owned),
        name_parts: NamePartsJson::from(split_name(&name, key_brand.as_deref(), Some(product_type))),
        strain_source: if from_name.is_some() { Some("name") } else if from_tag.is_some() { Some("Leafly strain") } else { None },
        thca: None,
        terpenes: None,
        deal_title: truthy(&deal_text).then(|| js::trim(&string_of(Some(&deal_text))).to_owned()),
        pack_count: pack.map(|p| p.count),
        prices,
    }
}

/// The raw answers for one town's pages, kept to a box: the page results, and each kept store's menu page, deals and
/// (unless Leafly's menu is stale) its items.
pub async fn capture(net: &Net, state_slug: &str, town: &str, b: &Bbox, now_ms: i64) -> Result<Value, Error> {
    let pages = town_pages(net, state_slug, town, 40.0, 5).await?;
    let mut seen: Vec<(String, Value)> = Vec::new();
    for p in &pages {
        for s in stores_on_page(p).stores {
            let id = string_of(s.get("id"));
            if !seen.iter().any(|(k, _)| *k == id) {
                seen.push((id, s));
            }
        }
    }
    let inside = |s: &Value| {
        let (lat, lon) = (s.pointer("/address/lat").and_then(Value::as_f64), s.pointer("/address/lon").and_then(Value::as_f64));
        lat.zip(lon).is_some_and(|(lat, lon)| lat >= b.min_lat && lat <= b.max_lat && lon >= b.min_lon && lon <= b.max_lon)
    };
    let mut menu_pages = HashMap::new();
    let mut menus = HashMap::new();
    let mut failures = HashMap::new();
    for (_, s) in seen.iter().filter(|(_, s)| inside(s)) {
        if s.get("hasMenuItems").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let slug = string_of(s.get("slug"));
        match fetch_menu_page(net, &slug).await {
            Ok((dispensary, deals)) => {
                let stale = menu_age_days(&dispensary, now_ms).is_some_and(|a| a > STALE_MENU_DAYS);
                if !stale {
                    match fetch_menu_items(net, &slug, 0.0).await {
                        Ok(items) => {
                            menus.insert(slug.clone(), Value::Array(items));
                        }
                        Err(e) => {
                            failures.insert(format!("{slug} menu"), Value::String(e.to_string()));
                        }
                    }
                }
                menu_pages.insert(slug, json!({ "dispensary": dispensary, "deals": deals }));
            }
            Err(e) => {
                failures.insert(format!("{slug} page"), Value::String(e.to_string()));
            }
        }
    }
    let kept: Vec<Value> = seen.into_iter().map(|(_, s)| s).filter(inside).collect();
    Ok(json!({ "pages": pages, "stores": kept, "menuPages": menu_pages, "menus": menus, "failures": failures }))
}
