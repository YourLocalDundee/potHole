//! Store websites: what each one runs its menu on, the Dutchie store behind it when there is one, and the menu itself
//! when the site shows Dutchie storefront products, Sweed or Shopify (`src/ingest/websites.ts`). Each menu goes through
//! the Dutchie reader, built the way Dutchie's API gives products.

use crate::types::NormalizedItem;
use crate::{coalesce, dutchie, types::or_null, Error};
use net::Net;
use normalize::js::{js_re, number_of, string_of, truthy, truthy_at};
use normalize::products::BrandFinder;
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

const DELAY: Duration = Duration::from_millis(2000);
const MAX_PAGES: u32 = 80;

#[derive(Clone, Debug, PartialEq)]
pub struct SiteCheck {
    pub url: String,
    pub platform: String,
    /// The Dutchie store id the site names, when it names one.
    pub dutchie_id: Option<String>,
    /// The site's page that lists products itself (Dutchie storefront objects), when it has one.
    pub storefront_url: Option<String>,
    pub note: Option<String>,
}

/// Checked in order; the first that matches names the platform.
fn platform_of(text: &str) -> Option<&'static str> {
    let rules: [(&str, &regex::Regex); 19] = [
        ("Dutchie embed", js_re!(r"dutchie\.com\/(?:api\/v2\/)?embedded-menu\/", "i")),
        ("Dutchie-built site", js_re!(r#"assets\d*\.dutchie\.com\/_next|"dispensaryId":"[0-9a-f]{24}""#, "i")),
        ("Buddy (Dutchie)", js_re!(r#"providerSettingsCms"?:\{[^}]*"dutchie":true"#, "i")),
        ("Buddy (Treez)", js_re!(r#"providerSettingsCms"?:\{[^}]*"treez":true"#, "i")),
        ("Jane", js_re!(r"iheartjane\.com|jane-frame|api\.iheartjane", "i")),
        ("Weedmaps store", js_re!(r"\.wm\.store|weedmaps\.com\/embed", "i")),
        ("Sweed", js_re!("sweedpos", "i")),
        ("Treez", js_re!(r"treez\.io", "i")),
        ("Joint Commerce", js_re!("jointcommerce|joint-commerce", "i")),
        ("Dispense", js_re!(r"dispenseapp|dispense\.io", "i")),
        ("Tymber", js_re!("tymber", "i")),
        ("Meadow", js_re!("getmeadow", "i")),
        ("Leafly embed", js_re!(r#"web-embedded-menu|leafly\.com\/[^"']*embed"#, "i")),
        ("Mentions Dutchie", js_re!("dutchie", "i")),
        ("Shopify", js_re!(r"cdn\.shopify\.com", "i")),
        ("WooCommerce", js_re!("woocommerce", "i")),
        ("Wix", js_re!(r"static\.wixstatic\.com", "i")),
        ("Squarespace", js_re!("squarespace", "i")),
        ("WordPress", js_re!("wp-content", "i")),
    ];
    rules.iter().find(|(_, re)| re.is_match(text)).map(|(p, _)| *p)
}

/// Next.js's streamed chunks (`self.__next_f.push([1,"..."])`), each one's JSON string read.
fn next_chunks(html: &str) -> Vec<String> {
    js_re!(r#"self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)"#)
        .captures_iter(html)
        .map(|m| serde_json::from_str::<String>(&format!("\"{}\"", &m[1])).unwrap_or_default())
        .collect()
}

/// The text of a Next.js page: the HTML plus its streamed data, unescaped.
pub fn page_text(html: &str) -> String {
    let mut out = html.to_owned();
    for chunk in next_chunks(html) {
        out.push_str(&chunk);
    }
    out.replace("\\\"", "\"")
}

fn has_storefront(t: &str) -> bool {
    js_re!(r#""variants":\[\{[^\]]{0,400}"priceRec""#).is_match(t)
}

fn dutchie_id_in(t: &str) -> Option<String> {
    js_re!(r"dutchie\.com\/(?:api\/v2\/)?embedded-menu\/([0-9a-f]{24})", "i")
        .captures(t)
        .or_else(|| js_re!(r#""dispensaryId":"([0-9a-f]{24})""#).captures(t))
        .map(|m| m[1].to_owned())
}

/// `url.host`: the host and, when it isn't the default, the port.
fn host(u: &Url) -> String {
    u[url::Position::BeforeHost..url::Position::AfterPort].to_owned()
}

/// A same-site link to the shop or menu page, for a home page that doesn't show the menu itself.
fn menu_link(html: &str, base: &Url) -> Option<Url> {
    let links: Vec<Url> = js_re!(r##"href="([^"#]+)""##)
        .captures_iter(html)
        .filter_map(|m| base.join(&m[1].replace("&amp;", "&")).ok())
        .filter(|u| host(u) == host(base) && js_re!(r"\/(shop|menu|order)", "i").is_match(u.path()))
        .collect();
    links
        .iter()
        .find(|u| js_re!(r"^\/shop\/?$", "i").is_match(u.path()))
        .or_else(|| links.iter().find(|u| js_re!(r"^\/menu\/?$", "i").is_match(u.path())))
        .or(links.first())
        .cloned()
}

async fn get_text(net: &Net, url: &str) -> Result<String, Error> {
    let res = net.get(url, DELAY).await?;
    if !res.ok() {
        return Err(Error(format!("{} from {url}", res.status)));
    }
    Ok(res.text())
}

/// One look at a store's website (and its shop page, when the home page doesn't say).
pub async fn check_site(net: &Net, url: &str) -> Result<SiteCheck, Error> {
    let base = Url::parse(url).map_err(|e| Error(format!("{url}: {e}")))?;
    let res = net.get(base.as_str(), DELAY).await?;
    let html = res.text();
    if !res.ok() {
        return Ok(SiteCheck { url: base.to_string(), platform: "unreachable".into(), dutchie_id: None, storefront_url: None, note: Some(format!("HTTP {}", res.status)) });
    }
    let mut text = page_text(&html);
    let mut storefront = has_storefront(&text).then(|| base.to_string());
    let mut platform = platform_of(&text);
    let landed = Url::parse(&res.url).unwrap_or_else(|_| base.clone());
    if let Some(link) = menu_link(&html, &landed)
        && (platform.is_none() || matches!(platform, Some("WordPress" | "Mentions Dutchie")) || storefront.is_some())
        && let Ok(shop_html) = get_text(net, link.as_str()).await
    {
        // A shop page that fails leaves the home page to go on.
        let shop = page_text(&shop_html);
        if has_storefront(&shop) {
            storefront = Some(link.to_string());
        }
        text.push_str(&shop);
        platform = platform_of(&text).or(platform);
    }
    if storefront.is_some() && matches!(platform, None | Some("Mentions Dutchie")) {
        platform = Some("Dutchie storefront");
    }
    Ok(SiteCheck {
        url: base.to_string(),
        platform: platform.unwrap_or("none found").into(),
        dutchie_id: dutchie_id_in(&text),
        storefront_url: storefront,
        note: (res.client != "chrome").then(|| format!("read with {}", res.client)),
    })
}

/// Storefront categories as Dutchie's API names them, so the Dutchie reader reads them.
fn storefront_category(c: &str) -> Option<&'static str> {
    Some(match c {
        "FLOWER" => "Flower",
        "PRE_ROLLS" => "Pre-Rolls",
        "VAPORIZERS" => "Vaporizers",
        "CONCENTRATES" => "Concentrate",
        "EDIBLES" => "Edible",
        "TINCTURES" => "Tincture",
        "TOPICALS" => "Topicals",
        "CBD" => "CBD",
        "ACCESSORIES" => "Accessories",
        "APPAREL" => "Apparel",
        "SEEDS" => "Seeds",
        "CLONES" => "Clones",
        _ => return None,
    })
}

/// The first character as it is and the rest in lower case ("INDICA" -> "Indica"); None for an empty value.
fn first_then_lower(v: Option<&Value>) -> Value {
    if !v.is_some_and(truthy) {
        return Value::Null;
    }
    let s = string_of(v);
    let mut chars = s.chars();
    let first: String = chars.next().into_iter().collect();
    Value::String(first + &chars.as_str().to_lowercase())
}

/// The object whose braces start at `start`, read by matching braces outside strings.
fn object_from(t: &str, start: usize) -> Option<Value> {
    let b = t.as_bytes();
    let (mut depth, mut in_str) = (0i32, false);
    let mut k = start;
    while k < b.len() {
        let c = b[k];
        if in_str {
            if c == b'\\' {
                k += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return serde_json::from_str(t.get(start..=k)?).ok();
            }
        }
        k += 1;
    }
    None
}

/// Every `"product":{...}` object (or `initialProducts` entry) in the page text.
pub fn storefront_products(t: &str) -> Vec<Value> {
    let re = js_re!(r#"(?:"product":|"initialProducts":\[|\},)"#);
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(m) = re.find_at(t, at) {
        // The TypeScript's look-ahead: the object must start with an id.
        let rest = &t[m.end()..];
        if !(rest.starts_with("{\"_id\":\"") || rest.starts_with("{\"id\":\"")) {
            at = m.start() + 1;
            continue;
        }
        at = m.end();
        if let Some(p) = object_from(t, m.end())
            && truthy_at(p.get("id"))
            && p.get("variants").is_some_and(Value::is_array)
            && truthy_at(p.get("name"))
        {
            out.push(p);
        }
    }
    out
}

/// `u.searchParams.set("page", n)`.
fn with_page(url: &str, page: u32) -> Result<String, Error> {
    let mut u = Url::parse(url).map_err(|e| Error(e.to_string()))?;
    let mut pairs: Vec<(String, String)> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    match pairs.iter().position(|(k, _)| k == "page") {
        Some(i) => {
            pairs[i].1 = page.to_string();
            let mut j = i + 1;
            while j < pairs.len() {
                if pairs[j].0 == "page" { pairs.remove(j); } else { j += 1; }
            }
        }
        None => pairs.push(("page".into(), page.to_string())),
    }
    u.set_query(Some(&crate::form_encode(&pairs)));
    Ok(u.to_string())
}

/// Walks the storefront page (`?page=1`, `?page=2`, ...) until a page adds no new products.
pub async fn read_storefront(net: &Net, url: &str) -> Result<Vec<Value>, Error> {
    let mut seen: Vec<(String, Value)> = Vec::new();
    for page in 1..=MAX_PAGES {
        let found = storefront_products(&page_text(&get_text(net, &with_page(url, page)?).await?));
        let before = seen.len();
        for p in found {
            let id = string_of(p.get("id"));
            if !seen.iter().any(|(k, _)| *k == id) {
                seen.push((id, p));
            }
        }
        if seen.len() == before {
            break;
        }
    }
    Ok(seen.into_iter().map(|(_, p)| p).collect())
}

/// `v.map((x) => x.field)` as the Dutchie reader's `String()` will see it: a missing field is "undefined".
fn options(v: &[Value], field: &str) -> Value {
    Value::Array(v.iter().map(|x| x.get(field).cloned().unwrap_or(json!("undefined"))).collect())
}

/// `x?.length` is truthy: a non-empty array or text.
fn has_length(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::String(s)) => !s.is_empty(),
        _ => false,
    }
}

fn potency(p: Option<&Value>) -> Value {
    match p.filter(|t| has_length(t.get("range"))) {
        Some(t) => json!({
            "unit": if t.get("unit").and_then(Value::as_str) == Some("%") { "PERCENTAGE" } else { "MILLIGRAMS" },
            "range": t["range"],
        }),
        None => Value::Null,
    }
}

/// A storefront product as potHole menu items (read the same way as Dutchie's API products).
pub fn normalize_storefront(p: &Value, site: &Url, license_type: Option<&str>, brands: Option<&BrandFinder>) -> Vec<NormalizedItem> {
    let v: Vec<Value> = p.get("variants").and_then(Value::as_array).cloned().unwrap_or_default();
    let category = p.get("category");
    let kind = category.and_then(Value::as_str).and_then(storefront_category).map_or(or_null(category), |c| json!(c));
    let as_api = json!({
        "id": or_null(p.get("id")), "cName": or_null(p.get("slug")), "Name": or_null(p.get("name")),
        "brandName": coalesce(&[p.pointer("/brand/name")]), "type": kind,
        "subcategory": p.get("subcategory").filter(|s| truthy(s)).map_or(Value::Null, |s| json!(string_of(Some(s)).to_lowercase())),
        "strainType": first_then_lower(p.get("strainType")),
        "Options": options(&v, "option"),
        "medicalPrices": options(&v, "priceMed"), "recPrices": options(&v, "priceRec"),
        "medicalSpecialPrices": options(&v, "specialPriceMed"), "recSpecialPrices": options(&v, "specialPriceRec"),
        "THCContent": potency(p.get("potencyThc")), "CBDContent": potency(p.get("potencyCbd")),
        "Image": coalesce(&[p.pointer("/images/0/url"), p.get("image")]),
    });
    let store = json!({ "cName": "", "medicalDispensary": license_type != Some("recreational"), "recDispensary": license_type != Some("medical") });
    let url = match p.get("slug").filter(|s| truthy(s)) {
        Some(slug) => site.join(&format!("/product/{}", string_of(Some(slug)))).map_or(site.to_string(), |u| u.to_string()),
        None => site.to_string(),
    };
    dutchie::normalize_item(&as_api, &store, brands).into_iter().map(|mut i| {
        i.item_url = Some(url.clone());
        i
    }).collect()
}

// ---- Sweed (Zen Leaf and others): the menu is in the page itself, Next.js's streamed data, 24 products a page ----

/// A Sweed menu page's `initialData` ({products, totalPages, ...}), or None when the page has none.
pub fn sweed_page(html: &str) -> Option<Value> {
    let s = next_chunks(html).concat();
    let at = s.find("\"initialData\":")?;
    let start = at + s[at..].find('{')?;
    object_from(&s, start).filter(|d| d.get("products").is_some_and(Value::is_array))
}

/// Every product on a Sweed menu (the menu page, else a "/menu" link on it), page by page.
pub async fn read_sweed(net: &Net, url: &str) -> Result<(Vec<Value>, String), Error> {
    let mut menu_url = url.to_owned();
    let mut first = sweed_page(&get_text(net, url).await?);
    if first.is_none() {
        let html = get_text(net, url).await?;
        let base = Url::parse(url).map_err(|e| Error(e.to_string()))?;
        let link = js_re!(r#"href="([^"]*\/menu[^"]*)""#)
            .captures_iter(&html)
            .filter_map(|m| base.join(&m[1]).ok())
            .find(|u| host(u) == host(&base))
            .ok_or_else(|| Error("no Sweed menu found on the site".into()))?;
        menu_url = link.to_string();
        first = sweed_page(&get_text(net, &menu_url).await?);
        if first.is_none() {
            return Err(Error("the site's menu page has no Sweed products".into()));
        }
    }
    let first = first.unwrap();
    let mut products: Vec<Value> = first["products"].as_array().cloned().unwrap_or_default();
    let total = number_of(first.get("totalPages"));
    let pages = if total.is_finite() && total != 0.0 { total } else { 1.0 }.min(f64::from(MAX_PAGES));
    let mut page = 2;
    while f64::from(page) <= pages {
        let d = sweed_page(&get_text(net, &with_page(&menu_url, page)?).await?);
        let Some(batch) = d.as_ref().and_then(|d| d["products"].as_array()).filter(|b| !b.is_empty()) else { break };
        products.extend(batch.iter().cloned());
        page += 1;
    }
    Ok((products, menu_url))
}

fn sweed_type(c: &str) -> Option<&'static str> {
    Some(match c {
        "flower" => "Flower",
        "pre-rolls" | "prerolls" => "Pre-Rolls",
        "vapes" | "vaporizers" => "Vaporizers",
        "concentrates" | "extracts" => "Concentrate",
        "edibles" | "capsules" => "Edible",
        "tinctures" => "Tincture",
        "topicals" => "Topicals",
        "beverages" | "drinks" => "Beverage",
        "accessories" => "Accessories",
        // Zen Leaf's flower weighed out at the counter.
        "deli-style" => "Flower",
        _ => return None,
    })
}

/// A Sweed product as potHole menu items, through the Dutchie reader.
pub fn normalize_sweed(p: &Value, site: &Url, brands: Option<&BrandFinder>) -> Vec<NormalizedItem> {
    let v: Vec<Value> = p.get("variants").and_then(Value::as_array).cloned().unwrap_or_default();
    let option = |x: &Value| -> Value {
        if truthy_at(x.pointer("/unitSize/value")) {
            let abbr = match x.pointer("/unitSize/unitAbbr") {
                None | Some(Value::Null) => "g".to_owned(),
                a => string_of(a),
            };
            json!(format!("{}{}", string_of(x.pointer("/unitSize/value")), abbr.to_lowercase()))
        } else {
            x.get("name").cloned().unwrap_or(json!("undefined"))
        }
    };
    let rec = |x: &Value| !js_re!("medical", "i").is_match(&match x.get("saleType") {
        None | Some(Value::Null) => String::new(),
        s => string_of(s),
    });
    let thc = v.iter().find(|x| has_length(x.pointer("/labTests/thc/value"))).and_then(|x| x.pointer("/labTests/thc"));
    let cat = match coalesce(&[p.pointer("/category/canonicalName"), p.pointer("/category/name")]) {
        Value::Null => String::new(),
        c => string_of(Some(&c)),
    };
    let kind = sweed_type(&cat.to_lowercase()).map_or(or_null(p.pointer("/category/name")), |t| json!(t));
    let price = |x: &Value, want_rec: bool| if rec(x) == want_rec { or_null(x.get("price")) } else { Value::Null };
    let promo = |x: &Value, want_rec: bool| if rec(x) == want_rec && truthy_at(x.get("promoPrice")) { x["promoPrice"].clone() } else { Value::Null };
    let as_api = json!({
        "id": or_null(p.get("id")), "cName": string_of(p.get("id")), "Name": or_null(p.get("name")),
        "brandName": coalesce(&[p.pointer("/brand/name")]), "type": kind,
        "subcategory": p.pointer("/subcategory/name").filter(|s| truthy(s)).map_or(Value::Null, |s| json!(string_of(Some(s)).to_lowercase())),
        "strainType": coalesce(&[p.pointer("/strain/prevalence/name")]),
        "Options": v.iter().map(option).collect::<Vec<_>>(),
        "recPrices": v.iter().map(|x| price(x, true)).collect::<Vec<_>>(),
        "medicalPrices": v.iter().map(|x| price(x, false)).collect::<Vec<_>>(),
        "recSpecialPrices": v.iter().map(|x| promo(x, true)).collect::<Vec<_>>(),
        "medicalSpecialPrices": v.iter().map(|x| promo(x, false)).collect::<Vec<_>>(),
        "THCContent": thc.map_or(Value::Null, |t| json!({
            "unit": if t.get("unitAbbr").and_then(Value::as_str) == Some("%") { "PERCENTAGE" } else { "MILLIGRAMS" },
            "range": t["value"],
        })),
        "Image": coalesce(&[p.pointer("/images/0")]),
        // The option as it is (not String()-ed), so one that's missing matches no size, as in the TypeScript.
        "POSMetaData": { "children": v.iter().map(|x| {
            let o = option(x);
            json!({ "option": if o == json!("undefined") && x.get("name").is_none() { Value::Null } else { o }, "quantityAvailable": or_null(x.get("availableQty")) })
        }).collect::<Vec<_>>() },
    });
    let store = json!({ "cName": "", "medicalDispensary": v.iter().any(|x| !rec(x)), "recDispensary": v.iter().any(rec) });
    dutchie::normalize_item(&as_api, &store, brands).into_iter().map(|mut i| {
        i.item_url = Some(site.to_string());
        i
    }).collect()
}

// ---- Shopify: the store's public product list (/products.json), when it sells cannabis there ----

pub async fn read_shopify(net: &Net, url: &str) -> Result<Vec<Value>, Error> {
    let u = Url::parse(url).map_err(|e| Error(e.to_string()))?;
    let origin = u.origin().ascii_serialization();
    let mut out = Vec::new();
    for page in 1..=MAX_PAGES {
        let text = get_text(net, &format!("{origin}/products.json?limit=250&page={page}")).await?;
        let r: Value = serde_json::from_str(&text).map_err(|e| Error(format!("Shopify: {e}")))?;
        let Some(products) = r.get("products").and_then(Value::as_array).filter(|p| !p.is_empty()) else { break };
        out.extend(products.iter().cloned());
    }
    Ok(out)
}

fn shopify_type(text: &str) -> Option<&'static str> {
    let rules: [(&regex::Regex, &str); 7] = [
        (js_re!(r"pre[\s-]*roll", "i"), "Pre-Rolls"), (js_re!("flower|bud", "i"), "Flower"), (js_re!("vape|cart", "i"), "Vaporizers"),
        (js_re!("concentrate|extract|wax|rosin|resin|shatter", "i"), "Concentrate"),
        (js_re!("edible|gumm|chocolate|beverage|drink", "i"), "Edible"), (js_re!("tincture", "i"), "Tincture"),
        (js_re!("topical", "i"), "Topicals"),
    ];
    rules.iter().find(|(re, _)| re.is_match(text)).map(|(_, t)| *t)
}

/// A Shopify product as potHole menu items; merchandise and accessories are left out.
pub fn normalize_shopify(p: &Value, site: &Url, brands: Option<&BrandFinder>) -> Vec<NormalizedItem> {
    let product_type = match p.get("product_type") {
        None | Some(Value::Null) => String::new(),
        t => string_of(t),
    };
    let tags = p.get("tags").and_then(Value::as_array).map_or(String::new(), |t| t.iter().map(|x| if x.is_null() { String::new() } else { string_of(Some(x)) }).collect::<Vec<_>>().join(" "));
    let Some(kind) = shopify_type(&format!("{product_type} {tags}")) else { return vec![] };
    let v: Vec<&Value> = p.get("variants").and_then(Value::as_array).map_or(vec![], |v| v.iter().filter(|x| x.get("available") != Some(&Value::Bool(false))).collect());
    let compare = |x: &Value| {
        let (c, pr) = (number_of(x.get("compare_at_price")), number_of(x.get("price")));
        (c > pr).then_some(c)
    };
    let as_api = json!({
        "id": or_null(p.get("id")), "cName": or_null(p.get("handle")), "Name": or_null(p.get("title")),
        "brandName": coalesce(&[p.get("vendor")]), "type": kind, "subcategory": null, "strainType": null,
        "Options": v.iter().map(|x| if x.get("title").and_then(Value::as_str) == Some("Default Title") { Value::Null } else { x.get("title").cloned().unwrap_or(json!("undefined")) }).collect::<Vec<_>>(),
        "recPrices": v.iter().map(|x| json!(compare(x).unwrap_or(number_of(x.get("price"))))).collect::<Vec<_>>(),
        "medicalPrices": v.iter().map(|_| Value::Null).collect::<Vec<_>>(),
        "recSpecialPrices": v.iter().map(|x| compare(x).map_or(Value::Null, |_| json!(number_of(x.get("price"))))).collect::<Vec<_>>(),
        "medicalSpecialPrices": v.iter().map(|_| Value::Null).collect::<Vec<_>>(),
        "THCContent": null, "Image": coalesce(&[p.pointer("/images/0/src")]),
    });
    let url = match p.get("handle").filter(|h| truthy(h)) {
        Some(h) => site.join(&format!("/products/{}", string_of(Some(h)))).map_or(site.to_string(), |u| u.to_string()),
        None => site.to_string(),
    };
    dutchie::normalize_item(&as_api, &json!({ "cName": "", "medicalDispensary": false, "recDispensary": true }), brands)
        .into_iter()
        .map(|mut i| {
            i.item_url = Some(url.clone());
            i
        })
        .collect()
}

/// The site's menu, by platform: Dutchie storefront products, Sweed, or Shopify. None when there's no reader for it.
pub async fn read_menu(net: &Net, check: &SiteCheck, license_type: Option<&str>, brands: Option<&BrandFinder>) -> Result<Option<(Vec<NormalizedItem>, String)>, Error> {
    let parse = |u: &str| Url::parse(u).map_err(|e| Error(e.to_string()));
    if let Some(sf) = &check.storefront_url {
        let site = parse(sf)?;
        let raw = read_storefront(net, sf).await?;
        return Ok(Some((raw.iter().flat_map(|p| normalize_storefront(p, &site, license_type, brands)).collect(), sf.clone())));
    }
    match check.platform.as_str() {
        "Sweed" => {
            let (products, menu_url) = read_sweed(net, &check.url).await?;
            let site = parse(&menu_url)?;
            Ok(Some((products.iter().flat_map(|p| normalize_sweed(p, &site, brands)).collect(), menu_url)))
        }
        "Shopify" => {
            let site = parse(&check.url)?;
            let items: Vec<NormalizedItem> = read_shopify(net, &check.url).await?.iter().flat_map(|p| normalize_shopify(p, &site, brands)).collect();
            Ok((!items.is_empty()).then(|| (items, format!("{}/products.json", site.origin().ascii_serialization()))))
        }
        _ => Ok(None),
    }
}
