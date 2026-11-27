//! Weedmaps: the same public JSON endpoints the weedmaps.com pages load (`src/ingest/weedmaps.ts`).

use crate::types::{or_null, NamePartsJson, NormalizedItem, NormalizedPrice, SourceDeal, SourceStore, Terpene};
use crate::{coalesce, first_truthy, Bbox, Error};
use net::Net;
use normalize::deals::{iso, DealInfo};
use normalize::js::{self, js_re, number_of, string_of, string_or_empty, truthy, truthy_at};
use normalize::products::{pack_change, pack_size, product_key, split_name, strain_from_name, BrandFinder};
use normalize::weights::{
    by_dose, pack_thc_mg, parse_quantity, price_per_100mg, price_per_gram, round, weight_from_name, weights_conflict, GRAMS_PER_OUNCE,
};
use normalize::{classify_deal, deals_from_text, forms, hours};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const API: &str = "https://api-g.weedmaps.com/discovery/v1";
/// The API takes more; 100 keeps answers small.
const LISTING_PAGE: u64 = 100;
/// The API's largest menu page: 150 until 2026-11-25 about 21:00 UTC, when Weedmaps began refusing (406, empty body)
/// any page_size of 100 or more on menu_items; 99 is answered (checked 2026-11-27: 1 to 99 are 200, 100 to 150 are 406).
/// The listing and deals pages still take 100.
const MENU_PAGE: u64 = 99;
const DEALS_PAGE: u64 = 100;
/// 1 s until 2026-11-18, then 500 ms (Joseph) after 25 stores at 750/500/250 ms and a 120-store soak at 500 ms
/// (`pothole-cli pace`), none refused; 250 ms (2026-11-19) after 25 each at 250/100/50 ms and a 120-store soak at
/// 250 ms, none refused (only 404s from stores gone from Weedmaps).
const DELAY_MS: u64 = 250;

static PACE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The pause between requests: `DELAY_MS`, or `POTHOLE_WEEDMAPS_DELAY_MS`, or what `set_pace_ms` set (the pace test).
fn delay() -> Duration {
    let mut ms = PACE_MS.load(std::sync::atomic::Ordering::Relaxed);
    if ms == 0 {
        ms = std::env::var("POTHOLE_WEEDMAPS_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(DELAY_MS);
        PACE_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
    }
    Duration::from_millis(ms)
}

/// Sets the pause between requests (`pothole-cli pace`).
pub fn set_pace_ms(ms: u64) {
    PACE_MS.store(ms.max(1), std::sync::atomic::Ordering::Relaxed);
}

async fn get_json(net: &Net, url: &str) -> Result<Value, Error> {
    let res = net.get(url, delay()).await?;
    if !res.ok() {
        // The start of the answer says why (a block page, or a message from the API).
        let why: String = res.text().chars().filter(|c| !c.is_control()).take(160).collect();
        return Err(Error(format!("{} from {url}{}", res.status, if why.trim().is_empty() { String::new() } else { format!(": {}", why.trim()) })));
    }
    res.json().map_err(|e| Error(format!("Weedmaps: {e}")))
}

fn count(v: Option<&Value>) -> f64 {
    v.filter(|v| !v.is_null()).map_or(0.0, |v| number_of(Some(v)))
}

pub async fn list_stores(net: &Net, b: &Bbox) -> Result<Vec<Value>, Error> {
    let mut out = Vec::new();
    for page in 1u64.. {
        let url = format!(
            "{API}/listings?filter%5Bplural_types%5D%5B%5D=dispensaries&filter%5Bbounding_box%5D={},{},{},{}&page_size={LISTING_PAGE}&page={page}",
            js::num_text(b.min_lat), js::num_text(b.min_lon), js::num_text(b.max_lat), js::num_text(b.max_lon),
        );
        let d = get_json(net, &url).await?;
        let listings = d.pointer("/data/listings").and_then(Value::as_array).cloned().unwrap_or_default();
        let empty = listings.is_empty();
        out.extend(listings);
        if empty || (page * LISTING_PAGE) as f64 >= count(d.pointer("/meta/total_listings")) {
            break;
        }
    }
    Ok(out)
}

pub async fn fetch_detail(net: &Net, slug: &str) -> Result<Value, Error> {
    get_json(net, &format!("{API}/listings/dispensaries/{slug}")).await
}

/// How many items the menu has and when its newest change was (ms), from one item sorted newest change first: a menu
/// with the same count and nothing changed since potHole's copy isn't read again (`save::menu_unchanged`).
pub async fn menu_changes(net: &Net, slug: &str) -> Result<(usize, Option<i64>), Error> {
    let d = get_json(net, &format!("{API}/listings/dispensaries/{slug}/menu_items?page_size=1&page=1&sort_by=updated_at&sort_order=desc")).await?;
    let total = d.pointer("/meta/total_menu_items").and_then(Value::as_f64).ok_or_else(|| Error(format!("{slug}: no item count")))?;
    let newest = d.pointer("/data/menu_items/0/updated_at").and_then(Value::as_str).and_then(|t| t.parse::<jiff::Timestamp>().ok()).map(|t| t.as_millisecond());
    Ok((total as usize, newest))
}

/// The store's whole menu and the first page's `meta`.
pub async fn fetch_menu(net: &Net, slug: &str) -> Result<(Vec<Value>, Value), Error> {
    let mut items = Vec::new();
    let mut meta = json!({});
    for page in 1u64.. {
        let d = get_json(net, &format!("{API}/listings/dispensaries/{slug}/menu_items?page_size={MENU_PAGE}&page={page}")).await?;
        if page == 1 {
            meta = d.get("meta").filter(|m| !m.is_null()).cloned().unwrap_or(json!({}));
        }
        let batch = d.pointer("/data/menu_items").and_then(Value::as_array).cloned().unwrap_or_default();
        let empty = batch.is_empty();
        items.extend(batch);
        if empty || (page * MENU_PAGE) as f64 >= count(d.pointer("/meta/total_menu_items")) {
            break;
        }
    }
    if let Some(total) = meta.get("total_menu_items")
        && items.len() as f64 != number_of(Some(total))
    {
        return Err(Error(format!("{slug}: got {} menu items, Weedmaps says {}", items.len(), string_of(Some(total)))));
    }
    Ok((items, meta))
}

/// Weedmaps' deals feed for the circle around a box (center to corner), every page. The feed ignores a bounding box
/// on its own, so it's asked by center and radius; callers keep the deals of the stores they want.
pub async fn fetch_deals(net: &Net, b: &Bbox) -> Result<Vec<Value>, Error> {
    let lat = (b.min_lat + b.max_lat) / 2.0;
    let lon = (b.min_lon + b.max_lon) / 2.0;
    let d_lat = (b.max_lat - b.min_lat) / 2.0;
    let d_lon = (b.max_lon - b.min_lon) / 2.0 * (lat * std::f64::consts::PI / 180.0).cos();
    let miles = (d_lat.hypot(d_lon) * 69.1).ceil() + 1.0;
    let mut out = Vec::new();
    for page in 1u64.. {
        let url = format!(
            "{API}/deals?latlng={lat:.4},{lon:.4}&filter%5Bbounding_radius%5D={}mi&page_size={DEALS_PAGE}&page={page}",
            js::num_text(miles),
        );
        let d = get_json(net, &url).await?;
        let batch = d.pointer("/data/deals").and_then(Value::as_array).cloned().unwrap_or_default();
        let empty = batch.is_empty();
        out.extend(batch);
        if empty || (page * DEALS_PAGE) as f64 >= count(d.pointer("/meta/total_deals")) {
            break;
        }
    }
    Ok(out)
}

/// Prefix of the deal ids that come from the deals feed (not from the store's own text).
pub const FEED_DEAL_PREFIX: &str = "deal:";

/// A short stable id for a deal line (FNV-1a over UTF-16 units, in base 36), so the same text keeps the same row.
pub fn hash_id(text: &str) -> String {
    let mut h: u32 = 2_166_136_261;
    for c in text.encode_utf16() {
        h = (h ^ u32::from(c)).wrapping_mul(16_777_619);
    }
    let mut digits = Vec::new();
    loop {
        digits.push(std::char::from_digit(h % 36, 36).unwrap());
        h /= 36;
        if h == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

/// `s.slice(0, n)` in UTF-16 units (a character cut in half is dropped).
fn slice16(s: &str, n: usize) -> String {
    let mut units = 0;
    s.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= n
        })
        .collect()
}

/// One feed deal as deal rows: the deal itself, plus the separate deal lines its text lists ("$10 SHAKE IS BACK! ...
/// FLOWER OZ DOWN TO $45!").
pub fn feed_deals(deal: &Value, now_ms: i64, year: i64) -> Vec<SourceDeal> {
    let title = js::trim(&string_or_empty(deal.get("title"))).to_owned();
    if title.is_empty() {
        return vec![];
    }
    let code = coalesce(&[deal.pointer("/discount/code"), deal.pointer("/price_rule/codes/0")]);
    let discount_label = truthy(&code).then(|| format!("Code {}", string_of(Some(&code))));
    // expires_in counts down to the end of the deal's day; each refresh renews it.
    let ends_at = match deal.get("expires_in") {
        Some(Value::Number(n)) if n.as_f64().is_some_and(|x| x > 0.0) => Some((now_ms as f64 + n.as_f64().unwrap() * 1000.0) as i64),
        _ => None,
    };
    let first_time = deal.get("first_time_customer") == Some(&Value::Bool(true));
    let with_feed = |mut x: DealInfo, id: String| {
        if first_time && !x.eligibility.contains(&model::Eligibility::FirstTime) {
            x.eligibility.push(model::Eligibility::FirstTime);
        }
        x.ends_at = x.ends_at.or(ends_at);
        SourceDeal::from_info(x, id, discount_label.clone())
    };
    let base = format!("{FEED_DEAL_PREFIX}{}", string_of(deal.get("id")));
    let body = string_or_empty(deal.get("body"));
    // The deal's own text, kept whole for the Store deals list (a title alone can say little: "Spooky Deals!!!").
    let plain = js_re!(r"<[^>]+>").replace_all(&body, " ");
    let plain = plain.replace("&nbsp;", " ").replace("&amp;", "&");
    let plain = js_re!(r"\s+").replace_all(&plain, " ");
    let plain = js::trim(&plain);
    let detail = (!plain.is_empty() && plain.to_lowercase() != title.to_lowercase()).then(|| slice16(plain, 600));
    let mut first = with_feed(classify_deal(&title, discount_label.as_deref(), None, now_ms, year), base.clone());
    first.detail = Some(detail.clone());
    let mut rows = vec![first];
    // Deal texts list their deals between emoji or "!!!" rather than on separate lines.
    static EMOJI: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"[\p{Extended_Pictographic}\x{FE0F}\x{200D}]+").unwrap());
    let split = EMOJI.replace_all(&body, "\n");
    let split = js_re!(r"!{2,}\s*").replace_all(&split, "!\n");
    let mut seen = vec![title.to_lowercase()];
    // A text that is one deal is already the first row's detail; listing it again showed the deal twice.
    let words = |t: &str| js_re!(r"[^a-z0-9$%]+").replace_all(&t.to_lowercase(), "").into_owned();
    for line in deals_from_text(&split, now_ms, year) {
        let key = line.title.to_lowercase();
        if seen.contains(&key) || detail.as_deref().is_some_and(|d| words(&line.title) == words(d)) {
            continue;
        }
        let id = format!("{base}:{}", hash_id(&key));
        seen.push(key);
        rows.push(with_feed(line, id));
    }
    rows
}

fn store_text(l: &Value) -> String {
    ["intro_body", "description", "announcement", "first_time_announcement"]
        .iter()
        .filter_map(|k| l.get(*k).filter(|v| truthy(v)))
        .map(|v| string_of(Some(v)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// True when the store's own description says its prices include tax.
pub fn says_out_the_door(detail: &Value) -> bool {
    let l = detail.pointer("/data/listing").filter(|v| !v.is_null()).cloned().unwrap_or(json!({}));
    let text = js_re!(r"<[^>]+>").replace_all(&store_text(&l), " ").into_owned();
    js_re!(r"\b(otd|out[- ]the[- ]door|tax[- ]included|taxes included|includes? tax)", "i").is_match(&text)
}

/// Weedmaps' paid listing levels; "free" is the unpaid one.
fn paid(level: &Value) -> bool {
    matches!(level.as_str(), Some("basic" | "listing_plus" | "premium" | "featured"))
}

#[derive(Default)]
pub struct Extra<'a> {
    pub taxes_included_flag: Value,
    pub says_out_the_door: Option<bool>,
    pub detail: Option<&'a Value>,
    /// This store's deals from the feed; None when the feed couldn't be read (keep the old ones).
    pub feed_deals: Option<Vec<SourceDeal>>,
}

pub fn to_source_store(l: &Value, extra: Extra, now_ms: i64, year: i64) -> SourceStore {
    let empty = json!({});
    let d = extra.detail.and_then(|x| x.pointer("/data/listing")).filter(|v| !v.is_null()).unwrap_or(&empty);
    let id = string_of(l.get("id"));
    let level = coalesce(&[d.get("package_level"), l.get("package_level")]);
    let mut deals: Vec<SourceDeal> = deals_from_text(&store_text(d), now_ms, year)
        .into_iter()
        .map(|x| {
            let deal_id = format!("{id}:{}", hash_id(&x.title.to_lowercase()));
            SourceDeal::from_info(x, deal_id, None)
        })
        .collect();
    let keep = extra.feed_deals.is_none().then(|| FEED_DEAL_PREFIX.to_owned());
    deals.extend(extra.feed_deals.unwrap_or_default());
    SourceStore {
        source: "weedmaps",
        source_store_id: id,
        slug: or_null(l.get("slug")),
        name: or_null(l.get("name")),
        address: coalesce(&[l.get("address")]),
        city: coalesce(&[l.get("city")]),
        state: l.get("state").and_then(Value::as_str).and_then(model::State::parse).map(|s| s.usps().to_owned()),
        zip: coalesce(&[l.get("zip_code")]),
        phone: coalesce(&[l.get("phone_number")]),
        lat: or_null(l.get("latitude")),
        lon: or_null(l.get("longitude")),
        menu_url: match coalesce(&[l.get("web_url")]) {
            Value::Null => Value::String(format!("https://weedmaps.com/dispensaries/{}", string_of(l.get("slug")))),
            v => v,
        },
        has_menu: Some(count(l.get("menu_items_count")) > 0.0),
        taxes_included_flag: extra.taxes_included_flag,
        says_out_the_door: extra.says_out_the_door,
        hours: d.get("business_hours").and_then(hours::from_weedmaps),
        timezone: coalesce(&[d.get("timezone"), l.get("timezone")]),
        license_type: coalesce(&[d.get("license_type"), l.get("license_type")]),
        license_number: first_truthy(&[d.get("license_number"), d.pointer("/licenses/0/number")]),
        services: coalesce(&[d.get("retailer_services"), l.get("retailer_services")]),
        paid_placement: paid(&level).then(|| format!("Weedmaps {}", string_of(Some(&level)))),
        website: first_truthy(&[d.get("website")]),
        deals,
        keep_deals_prefix: Some(keep),
        raw: l.clone(),
    }
}

fn opt_f64(v: &Value) -> Option<f64> {
    v.as_f64()
}

struct Tier {
    price: f64,
    original_price: Option<f64>,
    on_sale: Option<bool>,
    label: Value,
    weight_g: Option<f64>,
    weight_source: String,
}

pub fn normalize_item(i: &Value, store_slug: &str, brands: Option<&BrandFinder>) -> NormalizedItem {
    let empty = json!({});
    let ec = i.get("edge_category").filter(|v| !v.is_null()).unwrap_or(&empty);
    let product_type = match coalesce(&[ec.pointer("/ancestors/0/name"), ec.get("name")]) {
        Value::Null => "Other".to_owned(),
        v => string_of(Some(&v)),
    };
    let product_type = product_type.as_str();
    let agg = i.pointer("/metrics/aggregates").filter(|v| !v.is_null()).unwrap_or(&empty);
    let thc = agg.get("thc").filter(|v| truthy(v)).and_then(opt_f64);
    let thc_unit = thc.and_then(|_| agg.get("thc_unit")).and_then(Value::as_str).map(str::to_owned);
    let thc_mg = if thc_unit.as_deref() == Some("mg") { thc } else { None };
    let cbd = agg.get("cbd").filter(|v| truthy(v)).and_then(opt_f64);
    let cbd_unit = cbd.and_then(|_| agg.get("cbd_unit")).and_then(Value::as_str).map(str::to_owned);
    let subtype = ec.get("name").and_then(Value::as_str).map(str::to_owned);
    let name = string_or_empty(i.get("name"));
    // Weedmaps' "category" mixes product kinds with strain types and defaults to Indica, so it's never used. The strain
    // type is what the name says, then the genetics tag.
    let genetics = i.pointer("/genetics_tag/name").and_then(Value::as_str);
    let from_name = strain_from_name(&name).map(|s| s.text());
    let from_tag = genetics.filter(|g| ["Indica", "Sativa", "Hybrid"].contains(g)).map(|g| match g {
        "Indica" => "Indica",
        "Sativa" => "Sativa",
        _ => "Hybrid",
    });
    let name_weight = weight_from_name(&name);
    let pack = pack_size(&name);
    let dose = by_dose(product_type);
    let pack_mg = if dose {
        let compliance = i.pointer("/price/compliance_net_mg").filter(|v| truthy(v)).map(|v| number_of(Some(v)));
        pack_thc_mg(compliance.filter(|v| !v.is_nan()), thc_mg, &name)
    } else {
        thc_mg
    };

    let mut tiers: Vec<Tier> = Vec::new();
    for key in ["gram", "ounce"] {
        for t in i.pointer(&format!("/prices/{key}")).and_then(Value::as_array).into_iter().flatten() {
            let unit = t.pointer("/weight/unit").and_then(Value::as_str);
            let value = t.pointer("/weight/value").and_then(Value::as_f64);
            let grams = match unit {
                // A vape or concentrate is never 100 g: the store typed its milligrams ("850" for an 850 mg pod, Ethos
                // in Ohio, 2026-11-17), so it's read as mg.
                Some("g") if matches!(product_type, "Vape Pens" | "Concentrates") && value.is_some_and(|v| v >= 100.0) => value.map(|v| v / 1000.0),
                Some("g") => value,
                Some("oz") => value.map(|v| v * GRAMS_PER_OUNCE),
                _ => None,
            };
            tiers.push(Tier {
                price: t.get("price").and_then(Value::as_f64).unwrap_or(f64::NAN),
                original_price: t.get("original_price").and_then(Value::as_f64),
                on_sale: t.get("on_sale").and_then(Value::as_bool),
                label: coalesce(&[t.get("label")]),
                weight_g: grams,
                weight_source: format!("price tier ({key})"),
            });
        }
    }
    if tiers.is_empty() {
        let pr = i.get("price").filter(|v| !v.is_null()).unwrap_or(&empty);
        // A quantity of 0 ("0/5") counts as none, as `&& qty` does.
        let qty = pr.get("quantity").filter(|v| !v.is_null()).and_then(|q| parse_quantity(&string_of(Some(q)))).filter(|q| *q != 0.0);
        let unit = pr.get("unit").and_then(Value::as_str);
        let (grams, source) = if let (Some("gram"), Some(q)) = (unit, qty) {
            (Some(q), "price unit (gram)")
        } else if let (Some("ounce"), Some(q)) = (unit, qty) {
            (Some(q * GRAMS_PER_OUNCE), "price unit (ounce)")
        // On edibles and drinks the compliance amount is the package's THC, not its weight, and grams mean nothing.
        } else if truthy_at(pr.get("compliance_net_mg")) && !dose {
            (Some(number_of(pr.get("compliance_net_mg")) / 1000.0), "compliance net weight")
        } else if name_weight.is_some_and(|w| w != 0.0) && !dose {
            (name_weight, "parsed from name")
        } else {
            (None, "")
        };
        if let Some(price) = pr.get("price").filter(|v| !v.is_null()) {
            tiers.push(Tier {
                price: price.as_f64().unwrap_or(f64::NAN),
                original_price: pr.get("original_price").and_then(Value::as_f64),
                on_sale: pr.get("on_sale").and_then(Value::as_bool),
                label: coalesce(&[pr.get("label")]),
                weight_g: grams,
                weight_source: source.to_owned(),
            });
        }
    }

    // A multipack listed at the size of one piece ("5pk 0.5g" sold as 0.5 g) is priced for the pack.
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
                && !dose
                && t.weight_source != "parsed from name"
                && weights_conflict(w, nw)
            {
                flags.push(format!("name says {} g but price is for {} g", js::num_text(nw), js::num_text(round(Some(w), 3).unwrap())));
            }
            NormalizedPrice {
                tier: idx as u32 + 1,
                price: t.price,
                original_price: t.original_price,
                on_sale: t.on_sale,
                label: t.label,
                weight_g: round(t.weight_g, 3),
                weight_source: t.weight_source,
                price_per_g: price_per_gram(Some(t.price), t.weight_g, product_type),
                price_per100mg_thc: price_per_100mg(Some(t.price), pack_mg, product_type),
                flags,
                stock: None,
            }
        })
        .collect();

    let brand = i.pointer("/brand_endorsement/brand_name").and_then(Value::as_str).map(str::to_owned);
    // With no brand from Weedmaps, a known brand in the name still groups the product with the same one elsewhere.
    let key_brand = brand.clone().or_else(|| brands.and_then(|b| b.find(&name)).map(str::to_owned));
    let thca = i
        .pointer("/metrics/cannabinoids")
        .and_then(Value::as_array)
        .and_then(|c| c.iter().find(|c| c.get("code").and_then(Value::as_str) == Some("thca") && c.get("unit").and_then(Value::as_str) == Some("%")))
        .and_then(|c| c.get("value"))
        .and_then(Value::as_f64);
    let terpenes: Vec<Terpene> = i
        .pointer("/metrics/terpenes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|t| Terpene {
            name: match coalesce(&[t.get("name"), t.get("code")]) {
                Value::Null => String::new(),
                v => string_of(Some(&v)),
            },
            value: coalesce(&[t.get("value")]),
            unit: coalesce(&[t.get("unit")]),
        })
        .collect();
    let image = i.pointer("/avatar_image/original_url").and_then(Value::as_str);
    let deal_text = coalesce(&[i.get("current_deal_title"), i.pointer("/price/discount_label")]);
    let license = i.get("license_type").and_then(Value::as_str).filter(|l| *l == "medical" || *l == "recreational");
    let catalog = i.pointer("/brand_endorsement/product_id").filter(|v| truthy(v));
    NormalizedItem {
        source_item_id: string_of(i.get("id")),
        name: name.clone(),
        brand,
        product_type: product_type.to_owned(),
        subtype: subtype.clone(),
        strain_type: from_name.or(from_tag),
        form: forms::product_form(product_type, subtype.as_deref(), &name).map(|f| f.text()),
        infused: forms::is_infused(product_type, subtype.as_deref(), &name),
        thc,
        thc_unit,
        thc_mg,
        cbd,
        cbd_unit,
        item_url: Some(format!("https://weedmaps.com/dispensaries/{store_slug}/menu/{}", string_of(i.get("slug")))),
        source_updated_at: coalesce(&[i.get("updated_at")]),
        license_type: license.map(str::to_owned),
        product_key: product_key(&name, key_brand.as_deref(), product_type, thc_mg),
        // Weedmaps' brand catalog id: the same id at two stores is the same product.
        catalog_id: catalog.map(|c| format!("wm:{}", string_of(Some(c)))),
        image_url: image.filter(|i| !js_re!("placeholder", "i").is_match(i)).map(str::to_owned),
        name_parts: NamePartsJson::from(split_name(&name, key_brand.as_deref(), Some(product_type))),
        strain_source: if from_name.is_some() { Some("name") } else if from_tag.is_some() { Some("genetics tag") } else { None },
        thca,
        terpenes: (!terpenes.is_empty()).then_some(terpenes),
        deal_title: truthy(&deal_text).then(|| js::trim(&string_of(Some(&deal_text))).to_owned()),
        pack_count: pack.map(|p| p.count),
        prices,
    }
}

/// The raw answers for an area: listings, the deals feed, and each store's detail and menu.
pub async fn capture(net: &Net, b: &Bbox) -> Result<Value, Error> {
    let listings = list_stores(net, b).await?;
    let deals = fetch_deals(net, b).await?;
    let mut details = HashMap::new();
    let mut menus = HashMap::new();
    let mut failures = HashMap::new();
    for l in &listings {
        let id = string_of(l.get("id"));
        let slug = string_of(l.get("slug"));
        match fetch_detail(net, &slug).await {
            Ok(d) => {
                details.insert(id.clone(), d);
            }
            Err(e) => {
                failures.insert(format!("{id} detail"), Value::String(e.to_string()));
            }
        }
        if count(l.get("menu_items_count")) > 0.0 {
            match fetch_menu(net, &slug).await {
                Ok((items, meta)) => {
                    menus.insert(id, json!({ "items": items, "meta": meta }));
                }
                Err(e) => {
                    failures.insert(format!("{id} menu"), Value::String(e.to_string()));
                }
            }
        }
    }
    Ok(json!({ "listings": listings, "deals": deals, "details": details, "menus": menus, "failures": failures }))
}

/// A feed deal's end as the TypeScript prints it, for tests.
pub fn ends_text(ms: Option<i64>) -> Option<String> {
    ms.map(iso)
}
