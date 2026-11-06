//! State license registries: every dispensary a state licenses, including stores no menu app lists
//! (`src/ingest/registry.ts`, `omma.ts`). One reader per state; each returns the state's open storefronts, one per
//! address (a store with an adult-use and a medical license is one store), with a map position when the state gives one.

use crate::{form_encode, uri_component, Error};
use net::{Body, Net, Part};
use normalize::js::{self, js_re, number_of, string_of};
use normalize::stores::normalize_address;
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Duration;

const DELAY: Duration = Duration::from_millis(2000);

/// The states whose license lists potHole reads (`src/lib/registry-states.ts`).
pub const STATES: [&str; 8] = ["MO", "MI", "OK", "NY", "CT", "MA", "WA", "CA"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct License {
    pub number: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub status: Option<String>,
    pub expires: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RegistryStore {
    /// Stable per storefront: the state and the normalized street address.
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub city: Option<String>,
    pub state: String,
    pub zip: Option<String>,
    pub phone: Option<String>,
    pub website: Option<String>,
    pub licenses: Vec<License>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

/// One license's row before licenses at the same address are folded together.
struct Row {
    name: String,
    address: Option<String>,
    city: Option<String>,
    zip: Option<String>,
    phone: Option<String>,
    website: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    license: License,
}

/// "14470 Livernois AVE Suite D, Detroit MI 48238" -> street, city, state, zip.
pub fn split_address(full: &str) -> (String, Option<String>, Option<String>, Option<String>) {
    let t = js::trim(full);
    match js_re!(r"^(.*?),\s*([^,]+?),?\s+([A-Z]{2})\s+(\d{5})(?:-\d{4})?$", "i").captures(t) {
        Some(m) => (js::trim(&m[1]).into(), Some(js::trim(&m[2]).into()), Some(m[3].to_uppercase()), Some(m[4].into())),
        None => (t.into(), None, None, None),
    }
}

/// Folds licenses at one address into one storefront; the first record's name wins (callers list retail first).
fn by_address(state: &str, rows: Vec<Row>) -> Vec<RegistryStore> {
    let mut out: Vec<RegistryStore> = Vec::new();
    let mut at = std::collections::HashMap::new();
    for r in rows {
        let addr = normalize_address(Some(&format!("{} {}", r.address.as_deref().unwrap_or(""), r.city.as_deref().unwrap_or(""))));
        let key = format!("{state}:{}", if addr.is_empty() { r.name.to_lowercase() } else { addr });
        match at.get(&key) {
            Some(&i) => {
                let have: &mut RegistryStore = &mut out[i];
                have.licenses.push(r.license);
                have.phone = have.phone.take().or(r.phone);
                have.website = have.website.take().or(r.website);
                have.lat = have.lat.or(r.lat);
                have.lon = have.lon.or(r.lon);
            }
            None => {
                at.insert(key.clone(), out.len());
                out.push(RegistryStore {
                    id: key,
                    name: r.name,
                    address: r.address,
                    city: r.city,
                    state: state.into(),
                    zip: r.zip,
                    phone: r.phone,
                    website: r.website,
                    licenses: vec![r.license],
                    lat: r.lat,
                    lon: r.lon,
                });
            }
        }
    }
    out
}

/// `(v == null ? "" : String(v)).trim()`.
fn s(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        x => js::trim(&string_of(x)).to_owned(),
    }
}

fn some(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

/// Upper-case text in title case ("GREEN LEAF" -> "Green Leaf"); other text as it is.
fn title_case(t: &str) -> String {
    if t == t.to_uppercase() {
        js_re!(r"\b\w").replace_all(&t.to_lowercase(), |c: &regex::Captures| c[0].to_uppercase()).into_owned()
    } else {
        t.to_owned()
    }
}

/// `s.slice(0, n)` in UTF-16 units.
fn head(s: &str, n: usize) -> String {
    let mut units = 0;
    s.chars().take_while(|c| {
        units += c.len_utf16();
        units <= n
    }).collect()
}

async fn get_ok(net: &Net, url: &str, what: &str) -> Result<net::Response, Error> {
    let res = net.get(url, DELAY).await?;
    if !res.ok() {
        return Err(Error(format!("{} from {what}", res.status)));
    }
    Ok(res)
}

fn json_of(res: &net::Response) -> Result<Value, Error> {
    // Some lists start with a byte-order mark.
    let text = res.text();
    serde_json::from_str(text.trim_start_matches('\u{FEFF}')).map_err(|e| Error(e.to_string()))
}

// ---- Missouri: DCR's "Verified Dispensary" map (an ArcGIS layer; the state's own map reads it) ----

const MO_LAYER: &str = "https://services6.arcgis.com/Bd4MACzvEukoZ9mR/arcgis/rest/services/DCR_Verified_Dispensary_Map_layer/FeatureServer/0";

async fn missouri(net: &Net) -> Result<Vec<RegistryStore>, Error> {
    let mut rows = Vec::new();
    for offset in (0..).step_by(1000) {
        let url = format!("{MO_LAYER}/query?where=1%3D1&outFields=*&outSR=4326&resultOffset={offset}&resultRecordCount=1000&f=json");
        let j = json_of(&get_ok(net, &url, "Missouri's dispensary map").await?)?;
        if let Some(e) = j.get("error") {
            return Err(Error(format!("Missouri's dispensary map: {}", s(e.get("message")))));
        }
        for f in j["features"].as_array().into_iter().flatten() {
            let a = &f["attributes"];
            if !js::truthy_at(a.get("Dispensary")) || !js::truthy_at(a.get("License")) {
                continue;
            }
            let trimmed = |k: &str| a.get(k).and_then(Value::as_str).map(|v| js::trim(v).to_owned()).filter(|v| !v.is_empty());
            let truthy = |k: &str| a.get(k).filter(|v| js::truthy(v)).map(|v| string_of(Some(v)));
            let number = |k: &str| a.get(k).and_then(Value::as_f64);
            rows.push(Row {
                // "High Profile Cannabis Shop; High Profile", "C Cannabis Dispensary, Codes Cannabis": the names it trades under.
                name: js::trim(js_re!("[;,]").split(&string_of(a.get("Dispensary"))).next().unwrap_or("")).to_owned(),
                address: trimmed("Address"),
                city: trimmed("City"),
                zip: truthy("Zip_code").map(|z| head(&z, 5)),
                phone: truthy("Phone_Number"),
                website: truthy("Website"),
                lat: number("latitude"),
                lon: number("longitude"),
                license: License { number: js::trim(&string_of(a.get("License"))).to_uppercase(), kind: Some("Dispensary".into()), status: Some("Verified".into()), expires: None },
            });
        }
        if !js::truthy_at(j.get("exceededTransferLimit")) {
            break;
        }
    }
    Ok(by_address("MO", rows))
}

// ---- Michigan: CRA's "Verify a License" (Accela). A blank search, then its "Download results" CSV ----

const MI_ACA: &str = "https://aca-prod.accela.com/MIMM/Cap/CapHome.aspx";

/// An ASP.NET page session: keeps its cookies and posts its form back the way a browser would.
struct FormSession<'n> {
    net: &'n Net,
    origin: String,
    cookies: Vec<(String, String)>,
}

impl<'n> FormSession<'n> {
    fn new(net: &'n Net, origin: &str) -> Self {
        FormSession { net, origin: origin.into(), cookies: Vec::new() }
    }

    async fn fetch(&mut self, url: &str, post: Option<(&str, &[(&str, &str)])>) -> Result<net::Response, Error> {
        let mut url = url.to_owned();
        let mut post = post;
        for hops in 0.. {
            let cookie = self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
            let mut headers: Vec<(&str, &str)> = vec![("cookie", &cookie)];
            let body = match post {
                Some((form, extra)) => {
                    headers.extend_from_slice(extra);
                    Body::Raw("application/x-www-form-urlencoded", form.as_bytes())
                }
                None => Body::None,
            };
            let res = self.net.request_no_redirect(&url, body, &headers, DELAY).await?;
            for c in res.header_all("set-cookie") {
                let kv = c.split(';').next().unwrap_or("");
                if let Some(i) = kv.find('=').filter(|i| *i > 0) {
                    let (k, v) = (kv[..i].trim().to_owned(), kv[i + 1..].trim().to_owned());
                    match self.cookies.iter_mut().find(|(n, _)| *n == k) {
                        Some(slot) => slot.1 = v,
                        None => self.cookies.push((k, v)),
                    }
                }
            }
            if (300..400).contains(&res.status) && hops < 5
                && let Some(loc) = res.header("location")
            {
                url = url::Url::parse(&url).and_then(|b| b.join(loc)).map_err(|e| Error(e.to_string()))?.to_string();
                post = None;
                continue;
            }
            return Ok(res);
        }
        unreachable!()
    }

    /// The page's form fields (inputs and selected options), as a browser would send them.
    fn fields(page: &str) -> Vec<(String, String)> {
        let un = |s: &str| s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'");
        let mut f: Vec<(String, String)> = Vec::new();
        let set = |f: &mut Vec<(String, String)>, k: String, v: String| {
            // URLSearchParams.set: the first one with the name takes the value, the rest go.
            match f.iter().position(|(n, _)| *n == k) {
                Some(i) => {
                    f[i].1 = v;
                    let mut j = i + 1;
                    while j < f.len() {
                        if f[j].0 == k { f.remove(j); } else { j += 1; }
                    }
                }
                None => f.push((k, v)),
            }
        };
        for m in js_re!(r"<input([^>]*)>").captures_iter(page) {
            let a = &m[1];
            let Some(name) = js_re!(r#"name="([^"]+)""#).captures(a).map(|c| c[1].to_owned()) else { continue };
            let kind = js_re!(r#"type="([^"]+)""#).captures(a).map_or("text".into(), |c| c[1].to_lowercase());
            if ["submit", "button", "image", "checkbox", "radio"].contains(&kind.as_str()) {
                continue;
            }
            let value = js_re!(r#"value="([^"]*)""#).captures(a).map_or(String::new(), |c| c[1].to_owned());
            set(&mut f, un(&name), un(&value));
        }
        for m in js_re!(r#"<select[^>]*name="([^"]+)"[^>]*>([\s\S]*?)<\/select>"#).captures_iter(page) {
            let sel = js_re!(r#"<option[^>]*selected="selected"[^>]*value="([^"]*)""#)
                .captures(&m[2])
                .or_else(|| js_re!(r#"<option[^>]*value="([^"]*)"[^>]*selected"#).captures(&m[2]))
                .map_or(String::new(), |c| c[1].to_owned());
            set(&mut f, un(&m[1]), un(&sel));
        }
        f
    }

    async fn post_back(&mut self, url: &str, page: &str, target: &str) -> Result<String, Error> {
        let mut f = Self::fields(page);
        for (k, v) in [("__EVENTTARGET", target), ("__EVENTARGUMENT", "")] {
            match f.iter_mut().find(|(n, _)| n == k) {
                Some(slot) => slot.1 = v.into(),
                None => f.push((k.into(), v.into())),
            }
        }
        let form = form_encode(&f);
        let origin = self.origin.clone();
        // Accela refuses a post without these ("Potential cross-site request forgery attacks").
        let extra = [("referer", url), ("origin", origin.as_str())];
        let res = self.fetch(url, Some((&form, &extra))).await?;
        if !res.ok() {
            return Err(Error(format!("{} from Michigan's license search", res.status)));
        }
        Ok(res.text())
    }
}

/// A small CSV reader: quoted fields, doubled quotes, commas and newlines inside quotes.
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut field, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' && chars.peek() == Some(&'"') {
                field.push('"');
                chars.next();
            } else if c == '"' {
                quoted = false;
            } else {
                field.push(c);
            }
        } else if c == '"' {
            quoted = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|x: &String| !x.is_empty()) {
                rows.push(std::mem::take(&mut row));
            }
            row.clear();
        } else {
            field.push(c);
        }
    }
    row.push(field);
    if row.iter().any(|x| !x.is_empty()) {
        rows.push(row);
    }
    rows
}

fn records(csv: &str) -> Vec<Vec<(String, String)>> {
    let mut rows = parse_csv(csv.trim_start_matches('\u{FEFF}')).into_iter();
    let Some(head) = rows.next() else { return vec![] };
    rows.map(|r| head.iter().enumerate().map(|(i, h)| (js::trim(h).to_owned(), js::trim(r.get(i).map_or("", String::as_str)).to_owned())).collect())
        .collect()
}

fn field<'r>(r: &'r [(String, String)], k: &str) -> Option<&'r str> {
    // Object.fromEntries: a repeated header keeps the last column's value.
    r.iter().rev().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

async fn michigan_list(net: &Net, module: &str) -> Result<Vec<Vec<(String, String)>>, Error> {
    let url = format!("{MI_ACA}?module={module}&TabName={module}");
    let mut s = FormSession::new(net, "https://aca-prod.accela.com");
    let first = s.fetch(&url, None).await?;
    if !first.ok() {
        return Err(Error(format!("{} from Michigan's license search", first.status)));
    }
    let results = s.post_back(&url, &first.text(), "ctl00$PlaceHolderMain$btnNewSearch").await?;
    let Some(target) = js_re!(r"(ctl00\$PlaceHolderMain\$dgvPermitList\$gdvPermitList\$gdvPermitListtop4btnExport)").captures(&results).map(|c| c[1].to_owned()) else {
        return Err(Error("Michigan's license search changed: no Download results link".into()));
    };
    // The export button stores the whole result on the server; the page's script then fetches it from Export2CSV.ashx.
    s.post_back(&url, &results, &target).await?;
    let flag = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() % 10000;
    let csv = s.fetch(&format!("https://aca-prod.accela.com/MIMM/Export2CSV.ashx?flag={flag}"), None).await?;
    if !csv.ok() || !js_re!("csv", "i").is_match(csv.header("content-type").unwrap_or("")) {
        return Err(Error(format!("{} from Michigan's license download", csv.status)));
    }
    Ok(records(&csv.text()))
}

/// "1/5/2027" -> "2027-01-05".
fn us_date(d: &str) -> Option<String> {
    js_re!(r"^(\d{1,2})\/(\d{1,2})\/(\d{4})$").captures(d).map(|m| format!("{}-{:0>2}-{:0>2}", &m[3], &m[1], &m[2]))
}

async fn michigan(net: &Net, log: &(dyn Fn(&str) + Sync)) -> Result<Vec<RegistryStore>, Error> {
    let mut rows = Vec::new();
    // Adult-use first, so a store with both licenses keeps its adult-use name.
    for kind in ["Adult_Use", "Licenses"] {
        let list = michigan_list(net, kind).await?;
        let mut kept = 0;
        for r in &list {
            let kind_text = field(r, "Record Type").unwrap_or("");
            // Retailers, microbusinesses (they sell what they grow) and medical provisioning centers; open ones only.
            if !js_re!("Retailer|Microbusiness|Provisioning Center", "i").is_match(kind_text)
                || !js_re!("^Active", "i").is_match(field(r, "Status").unwrap_or(""))
            {
                continue;
            }
            let Some(address) = field(r, "Address").filter(|a| !a.is_empty()) else { continue };
            let (street, city, _, zip) = split_address(address);
            let number = field(r, "Record Number").unwrap_or("").to_owned();
            rows.push(Row {
                name: field(r, "License Name").filter(|n| !n.is_empty()).map_or(number.clone(), str::to_owned),
                address: Some(street),
                city,
                zip,
                phone: None,
                website: None,
                lat: None,
                lon: None,
                license: License {
                    number,
                    kind: Some(kind_text.into()),
                    status: field(r, "Status").map(str::to_owned),
                    expires: us_date(field(r, "Expiration Date").unwrap_or("")),
                },
            });
            kept += 1;
        }
        let what = if kind == "Adult_Use" { "adult-use" } else { "medical" };
        log(&format!("registry MI: {} {what} records, {kept} open storefront licenses", list.len()));
    }
    Ok(by_address("MI", rows))
}

// ---- Oklahoma: OMMA Verify, every DAAA (dispensary) license (`src/ingest/omma.ts`) ----

const OMMA: &str = "https://medportal.omma.ok.gov";
const OMMA_PAGE: &str = "/s/verify-license-number";
const OMMA_DELAY: Duration = Duration::from_millis(3000);

#[derive(Clone, Debug)]
pub struct LicenseRecord {
    pub license_number: String,
    pub license_type: Option<String>,
    pub status: Option<String>,
    pub legal_name: Option<String>,
    pub trade_name: Option<String>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub hours: Option<String>,
    /// YYYY-MM-DD
    pub expires_on: Option<String>,
}

/// The framework id and app version the page's own script sends; they change with Salesforce releases.
async fn omma_session(net: &Net) -> Result<(String, String), Error> {
    let res = net.get(&format!("{OMMA}{OMMA_PAGE}"), OMMA_DELAY).await?;
    let html = res.text();
    if !res.ok() {
        return Err(Error(format!("{} from OMMA Verify", res.status)));
    }
    let find = |plain: &regex::Regex, encoded: &regex::Regex| {
        plain.captures(&html).or_else(|| encoded.captures(&html)).map(|m| percent_decode(&m[1]))
    };
    let fwuid = find(js_re!(r#""fwuid":"([^"]+)""#), js_re!("fwuid%22%3A%22([^%]+)%22"));
    let app = find(
        js_re!(r#""APPLICATION@markup:\/\/siteforce:communityApp":"([^"]+)""#),
        js_re!("APPLICATION%40markup%3A%2F%2Fsiteforce%3AcommunityApp%22%3A%22([^%]+)%22"),
    );
    match (fwuid, app) {
        (Some(f), Some(a)) => Ok((f, a)),
        _ => Err(Error("OMMA Verify's page changed: no fwuid in it".into())),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len()).then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok()).flatten();
        if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One page of OMMA Verify's search; None when the page's session is out of date.
async fn omma_search(net: &Net, session: &(String, String), search: &str, offset: usize, page_size: usize) -> Result<Option<Vec<Value>>, Error> {
    let message = json!({ "actions": [{
        "id": "1;a", "descriptor": "aura://ApexActionController/ACTION$execute", "callingDescriptor": "UNKNOWN",
        "params": {
            "namespace": "", "classname": "OMMA_VerifyLicenseNumberController", "method": "getBusinessLicenses",
            "params": { "searchString": search, "offsetSize": offset, "pageSize": page_size }, "cacheable": false, "isContinuation": false,
        },
    }] });
    let context = json!({
        "mode": "PROD", "fwuid": session.0, "app": "siteforce:communityApp",
        "loaded": { "APPLICATION@markup://siteforce:communityApp": session.1 }, "dn": [], "globals": {}, "uad": true,
    });
    let body = form_encode(&[
        ("message", message.to_string()), ("aura.context", context.to_string()), ("aura.pageURI", OMMA_PAGE.into()), ("aura.token", "null".into()),
    ]);
    let res = net
        .request(&format!("{OMMA}/s/sfsites/aura?r=1&aura.ApexAction.execute=1"), Body::Raw("application/x-www-form-urlencoded;charset=UTF-8", body.as_bytes()), &[], OMMA_DELAY)
        .await?;
    let text = res.text();
    if text.contains("clientOutOfSync") {
        return Ok(None);
    }
    if !res.ok() {
        return Err(Error(format!("{} from OMMA Verify", res.status)));
    }
    let j: Value = serde_json::from_str(text.strip_prefix("while(1);").unwrap_or(&text))
        .map_err(|_| Error(format!("Not JSON from OMMA Verify: {}", head(&text, 120))))?;
    let a = &j["actions"][0];
    if a["state"].as_str() != Some("SUCCESS") {
        let why = if a.get("error").is_some_and(|e| !e.is_null()) { a["error"].to_string() } else { a["state"].to_string() };
        return Err(Error(format!("OMMA Verify: {}", head(&why, 200))));
    }
    Ok(Some(a.pointer("/returnValue/returnValue/records").and_then(Value::as_array).cloned().unwrap_or_default()))
}

fn to_record(r: &Value) -> LicenseRecord {
    let text = |k: &str| r.get(k).filter(|v| !v.is_null()).map(|v| string_of(Some(v)));
    let exp = js_re!(r"^(\d{2})\/(\d{2})\/(\d{4})$").captures(&s_raw(r.get("expirationDate"))).map(|m| format!("{}-{}-{}", &m[3], &m[1], &m[2]));
    LicenseRecord {
        license_number: string_of(r.get("licenseNumber")).to_uppercase(),
        license_type: text("licenseType"),
        status: text("licenseStatus"),
        legal_name: text("legalEntityName"),
        trade_name: text("tradeName"),
        // OMMA lets a licensee keep the address private (addressDisclosure false).
        address: if r.get("addressDisclosure") == Some(&Value::Bool(false)) { None } else { text("physicalAddress") },
        phone: text("telephoneNumber"),
        hours: text("hoursOfOperation"),
        expires_on: exp,
    }
}

/// `String(v ?? "")`.
fn s_raw(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        x => string_of(x),
    }
}

/// Every license OMMA Verify's search finds, page by page, the way the page's Next button pages through them.
pub async fn omma_list_all(net: &Net, session: &mut Option<(String, String)>, search: &str, page_size: usize) -> Result<Vec<LicenseRecord>, Error> {
    let mut out = Vec::new();
    for offset in (0..).step_by(page_size) {
        if session.is_none() {
            *session = Some(omma_session(net).await?);
        }
        let mut res = omma_search(net, session.as_ref().unwrap(), search, offset, page_size).await?;
        if res.is_none() {
            *session = Some(omma_session(net).await?);
            res = omma_search(net, session.as_ref().unwrap(), search, offset, page_size).await?;
        }
        let records = res.unwrap_or_default();
        let n = records.len();
        out.extend(records.iter().map(to_record));
        if n < page_size {
            break;
        }
    }
    Ok(out)
}

/// One license's record, or None when OMMA Verify has no such license (`OmmaVerify.lookup` in `src/ingest/omma.ts`).
pub async fn omma_lookup(net: &Net, session: &mut Option<(String, String)>, license_number: &str) -> Result<Option<LicenseRecord>, Error> {
    if session.is_none() {
        *session = Some(omma_session(net).await?);
    }
    let mut res = omma_search(net, session.as_ref().unwrap(), license_number, 0, 20).await?;
    if res.is_none() {
        *session = Some(omma_session(net).await?);
        res = omma_search(net, session.as_ref().unwrap(), license_number, 0, 20).await?;
    }
    let want = license_number.to_uppercase();
    Ok(res.unwrap_or_default().iter().map(to_record).find(|r| r.license_number == want))
}

/// Every flag the license check writes starts with this, so a new check replaces the old ones.
pub const OMMA_FLAG: &str = "OMMA ";

/// The store flag the license check gives a record (`ingestOmma` in `src/ingest/run.ts`); None when the license is
/// active and not past its expiration date. `today` is YYYY-MM-DD (UTC).
pub fn omma_flag(license_number: &str, r: Option<&LicenseRecord>, today: &str) -> Option<String> {
    let Some(r) = r else { return Some(format!("{OMMA_FLAG}Verify has no license {license_number}")) };
    let status = r.status.as_deref();
    if !status.unwrap_or("").to_lowercase().starts_with("active") {
        return Some(format!("{OMMA_FLAG}license {license_number} is {}", status.unwrap_or("unknown")));
    }
    match r.expires_on.as_deref() {
        Some(exp) if exp < today => {
            Some(format!("{OMMA_FLAG}license {license_number} expired {exp} (OMMA still lists it as {})", status.unwrap_or("null")))
        }
        _ => None,
    }
}

async fn oklahoma(net: &Net, log: &(dyn Fn(&str) + Sync)) -> Result<Vec<RegistryStore>, Error> {
    // OMMA's search pages no further than 2,000 results (Salesforce's limit), so it's split by the license number's next
    // characters ("DAAA-A", "DAAA-B", ...), and a piece that reaches the limit is split again. 100 a page (it refuses 200).
    let chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut pieces: std::collections::VecDeque<String> = chars.chars().map(|c| format!("DAAA-{c}")).collect();
    let mut by_number: Vec<(String, LicenseRecord)> = Vec::new();
    let mut session = None;
    while let Some(prefix) = pieces.pop_front() {
        let got = match omma_list_all(net, &mut session, &prefix, 100).await {
            Ok(g) => g,
            Err(e) if prefix.len() < 9 => {
                let _ = e;
                for c in chars.chars().rev() {
                    pieces.push_front(format!("{prefix}{c}"));
                }
                continue;
            }
            Err(e) => return Err(e),
        };
        for r in got.into_iter().filter(|r| r.license_number.starts_with(&prefix)) {
            match by_number.iter_mut().find(|(k, _)| *k == r.license_number) {
                Some(slot) => slot.1 = r,
                None => by_number.push((r.license_number.clone(), r)),
            }
        }
    }
    let all: Vec<LicenseRecord> = by_number.into_iter().map(|(_, r)| r).collect();
    let today = normalize::deals::iso(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64)[..10].to_owned();
    let active: Vec<&LicenseRecord> = all
        .iter()
        .filter(|r| {
            js_re!("^active", "i").is_match(r.status.as_deref().unwrap_or(""))
                && js_re!("dispensar", "i").is_match(r.license_type.as_deref().unwrap_or("Dispensary"))
                && r.expires_on.as_deref().is_none_or(|e| e.is_empty() || e >= today.as_str())
        })
        .collect();
    let open: Vec<&&LicenseRecord> = active.iter().filter(|r| r.address.as_deref().is_some_and(|a| !a.is_empty())).collect();
    // OMMA lets a licensee keep its address private; those can't be placed or matched.
    log(&format!(
        "registry OK: {} dispensary licenses, {} active and unexpired, {} of them with the address kept private",
        all.len(), active.len(), active.len() - open.len()
    ));
    let rows = open
        .into_iter()
        .map(|r| {
            // "2264 Highway 412, Colcord, Delaware, 74338": street, town, county, zip.
            let mut parts: Vec<String> = js_re!(r"\s*,\s*").split(r.address.as_deref().unwrap()).map(str::to_owned).collect();
            let zip = if js_re!(r"^\d{5}").is_match(parts.last().map_or("", String::as_str)) { parts.pop().map(|z| head(&z, 5)) } else { None };
            if parts.len() >= 3 {
                parts.pop(); // the county
            }
            let city = if parts.len() >= 2 { parts.pop() } else { None };
            let name = [&r.trade_name, &r.legal_name].into_iter().flatten().find(|n| !n.is_empty()).cloned().unwrap_or(r.license_number.clone());
            Row {
                name,
                address: Some(parts.join(", ")),
                city,
                zip,
                phone: r.phone.clone(),
                website: None,
                lat: None,
                lon: None,
                license: License { number: r.license_number.clone(), kind: r.license_type.clone(), status: r.status.clone(), expires: r.expires_on.clone() },
            }
        })
        .collect();
    Ok(by_address("OK", rows))
}

// ---- New York and Connecticut: Socrata open data ----

/// Every row of a Socrata dataset matching `filter`, 1,000 at a time.
async fn socrata(net: &Net, base: &str, filter: &str) -> Result<Vec<Value>, Error> {
    let mut out = Vec::new();
    let host = url::Url::parse(base).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
    for offset in (0..).step_by(1000) {
        let filter = if filter.is_empty() { String::new() } else { format!("&$where={}", uri_component(filter)) };
        let url = format!("{base}?$limit=1000&$offset={offset}&$order=:id{filter}");
        let page = json_of(&get_ok(net, &url, &host).await?)?;
        let page = page.as_array().cloned().unwrap_or_default();
        let n = page.len();
        out.extend(page);
        if n < 1000 {
            break;
        }
    }
    Ok(out)
}

async fn new_york(net: &Net, log: &(dyn Fn(&str) + Sync)) -> Result<Vec<RegistryStore>, Error> {
    let rows = socrata(net, "https://data.ny.gov/resource/jskf-tt3q.json", "operational_status = 'Active' AND license_type like '%Dispensary%'").await?;
    log(&format!("registry NY: {} open dispensary licenses", rows.len()));
    Ok(by_address("NY", rows.iter().map(|r| {
        let dba = s(r.get("dba"));
        Row {
            name: title_case(&if dba.is_empty() { s(r.get("entity_name")) } else { dba }),
            address: some(s(r.get("address_line_1"))),
            city: some(s(r.get("city"))),
            zip: some(head(&s(r.get("zip_code")), 5)),
            phone: None,
            website: None,
            lat: None,
            lon: None,
            license: License {
                number: s(r.get("license_number")),
                kind: some(s(r.get("license_type"))),
                status: some(s(r.get("license_status"))),
                expires: some(head(&s(r.get("expiration_date")), 10)),
            },
        }
    }).collect()))
}

async fn connecticut(net: &Net) -> Result<Vec<RegistryStore>, Error> {
    let rows = socrata(net, "https://data.ct.gov/resource/42yd-3x3d.json", "").await?;
    Ok(by_address("CT", rows.iter().map(|r| {
        let c = r.pointer("/location/coordinates").and_then(Value::as_array);
        let dba = s(r.get("dba"));
        Row {
            name: title_case(&if dba.is_empty() { s(r.get("business")) } else { dba }),
            address: some(s(r.get("street"))),
            city: some(s(r.get("city"))),
            zip: some(head(&s(r.get("zipcode")), 5)),
            phone: None,
            website: None,
            lat: c.map(|c| number_of(c.get(1))),
            lon: c.map(|c| number_of(c.first())),
            license: License { number: s(r.get("license")), kind: some(s(r.get("type"))), status: Some("Licensed".into()), expires: None },
        }
    }).collect()))
}

// ---- Massachusetts: CCC's licenses that have started operating (masscannabiscontrol.com open data) ----

async fn massachusetts(net: &Net, log: &(dyn Fn(&str) + Sync)) -> Result<Vec<RegistryStore>, Error> {
    let all = json_of(&get_ok(net, "https://masscannabiscontrol.com/resource/l_licenses_commence_ops.json", "masscannabiscontrol.com").await?)?;
    let all = all.as_array().cloned().unwrap_or_default();
    let open: Vec<&Value> = all
        .iter()
        .filter(|r| js_re!("Retailer|Treatment Center|Microbusiness", "i").is_match(&s(r.get("LICENSE_TYPE"))) && js_re!("^Active", "i").is_match(&s(r.get("LICENSE_STATUS"))))
        .collect();
    log(&format!("registry MA: {} operating licenses, {} open stores", all.len(), open.len()));
    Ok(by_address("MA", open.into_iter().map(|r| {
        let address: Vec<String> = [s(r.get("ESTABLISHMENT_ADDRESS_1")), s(r.get("ESTABLISHMENT_ADDRESS_2"))].into_iter().filter(|a| !a.is_empty()).collect();
        Row {
            name: s(r.get("BUSINESS_NAME")),
            address: some(address.join(", ")),
            city: some(title_case(&s(r.get("ESTABLISHMENT_CITY")))),
            zip: some(head(&s(r.get("ESTABLISHMENT_ZIP")), 5)),
            phone: some(s(r.get("BUSINESS_PHONE"))),
            website: None,
            lat: None,
            lon: None,
            license: License {
                number: s(r.get("LICENSE_NUMBER")),
                kind: some(s(r.get("LICENSE_TYPE"))),
                status: some(s(r.get("LICENSE_STATUS"))),
                expires: some(head(&s(r.get("LIC_EXPIRATION_DATE")), 10)),
            },
        }
    }).collect()))
}

// ---- Washington: the LCB's licensee list (an Excel file, linked from its "Frequently Requested Lists" page) ----

/// The first sheet of an .xlsx file as rows of cell text (an .xlsx is a zip of XML files).
pub fn xlsx_rows(data: &[u8]) -> Result<Vec<Vec<String>>, Error> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| Error(format!("not an .xlsx file: {e}")))?;
    let mut text = |name: &str| -> String {
        use std::io::Read;
        let mut s = String::new();
        if let Ok(mut f) = zip.by_name(name) {
            let _ = f.read_to_string(&mut s);
        }
        s
    };
    let shared_xml = text("xl/sharedStrings.xml");
    let sheet = text("xl/worksheets/sheet1.xml");
    let unxml = |s: &str| {
        js_re!(r"<[^>]+>").replace_all(s, "").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
    };
    let shared: Vec<String> = js_re!(r"<si>([\s\S]*?)<\/si>").captures_iter(&shared_xml).map(|m| unxml(&m[1])).collect();
    let col = |r: &str| r.bytes().fold(0usize, |n, ch| n * 26 + (ch - 64) as usize) - 1;
    Ok(js_re!(r"<row[^>]*>([\s\S]*?)<\/row>")
        .captures_iter(&sheet)
        .map(|row| {
            let mut out: Vec<String> = Vec::new();
            for c in js_re!(r#"<c r="([A-Z]+)\d+"([^>]*?)(?:\/>|>([\s\S]*?)<\/c>)"#).captures_iter(&row[1]) {
                let inner = c.get(3).map(|m| m.as_str());
                let v = inner
                    .and_then(|i| js_re!(r"<v>([\s\S]*?)<\/v>").captures(i).map(|m| m[1].to_owned()))
                    .unwrap_or_else(|| inner.filter(|i| !i.is_empty()).map_or(String::new(), unxml));
                let cell = if js_re!(r#"t="s""#).is_match(&c[2]) && !v.is_empty() {
                    shared.get(js::number(&v) as usize).cloned().unwrap_or_default()
                } else {
                    unxml(&v)
                };
                let i = col(&c[1]);
                if out.len() <= i {
                    out.resize(i + 1, String::new());
                }
                out[i] = js::trim(&cell).to_owned();
            }
            out
        })
        .collect())
}

async fn washington(net: &Net, log: &(dyn Fn(&str) + Sync)) -> Result<Vec<RegistryStore>, Error> {
    let page = net.get("https://lcb.wa.gov/node/1438", DELAY).await?.text();
    let Some(href) = js_re!(r#"href="([^"]*CannabisApplicants[^"]*\.xlsx)""#, "i").captures(&page).map(|c| c[1].to_owned()) else {
        return Err(Error("Washington's lists page changed: no CannabisApplicants .xlsx link".into()));
    };
    let link = url::Url::parse("https://lcb.wa.gov/").and_then(|b| b.join(&href)).map_err(|e| Error(e.to_string()))?;
    let res = get_ok(net, link.as_str(), "Washington's licensee list").await?;
    let mut rows = xlsx_rows(&res.body)?.into_iter();
    let head_row = rows.next().unwrap_or_default();
    let at = |re: &regex::Regex| head_row.iter().position(|h| re.is_match(h));
    let ix_name = at(js_re!("^Tradename", "i"));
    let ix_lic = at(js_re!("^License", "i"));
    let ix_street = at(js_re!("^Street", "i"));
    let ix_suite = at(js_re!("^Suite", "i"));
    let ix_city = at(js_re!("^City", "i"));
    let ix_zip = at(js_re!("^Zip", "i"));
    let ix_kind = at(js_re!("^Priv Desc", "i"));
    let ix_status = at(js_re!("^Privilege Status", "i"));
    let ix_phone = at(js_re!("Phone", "i"));
    let cell = |r: &[String], i: Option<usize>| i.and_then(|i| r.get(i)).cloned().unwrap_or_default();
    let all: Vec<Vec<String>> = rows.collect();
    // Retailers that are open: "ACTIVE (ISSUED)", or "PENDING (ISSUED)" while a change is reviewed (LCB's own note).
    let open: Vec<&Vec<String>> = all
        .iter()
        .filter(|r| js_re!("RETAILER", "i").is_match(&cell(r, ix_kind)) && js_re!(r"\(ISSUED\)", "i").is_match(&cell(r, ix_status)))
        .collect();
    log(&format!("registry WA: {} licenses and applicants, {} open retailers", all.len(), open.len()));
    Ok(by_address("WA", open.into_iter().map(|r| {
        let street: Vec<String> = [cell(r, ix_street), cell(r, ix_suite)].into_iter().filter(|x| !x.is_empty()).collect();
        Row {
            name: title_case(&cell(r, ix_name)),
            address: some(title_case(&street.join(" "))),
            city: some(title_case(&cell(r, ix_city))),
            zip: some(head(&cell(r, ix_zip), 5)),
            phone: some(cell(r, ix_phone)),
            website: None,
            lat: None,
            lon: None,
            license: License { number: cell(r, ix_lic), kind: Some(title_case(&cell(r, ix_kind))), status: Some(cell(r, ix_status)), expires: None },
        }
    }).collect()))
}

// ---- California: DCC's license search, its retailer map call (map positions included) ----

async fn california(net: &Net, log: &(dyn Fn(&str) + Sync)) -> Result<Vec<RegistryStore>, Error> {
    let base = "https://as-dcc-pub-cann-w-p-002.azurewebsites.net/licenses/RetailerLocationSearch";
    let bbox = "minLatitude=32.4&maxLatitude=42.1&minLongitude=-124.5&maxLongitude=-114.0";
    let mut all = Vec::new();
    for n in 1.. {
        let j = json_of(&get_ok(net, &format!("{base}?{bbox}&pageSize=50&pageNumber={n}"), "California's license search").await?)?;
        let data = j["data"].as_array().cloned().unwrap_or_default();
        let empty = data.is_empty();
        all.extend(data);
        if !js::truthy_at(j.pointer("/metadata/hasNext")) || empty {
            break;
        }
    }
    let open: Vec<&Value> = all.iter().filter(|r| js_re!("^Active", "i").is_match(&s(r.get("licenseStatus")))).collect();
    log(&format!("registry CA: {} retailer licenses, {} active", all.len(), open.len()));
    let position = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|n| *n != 0.0);
    Ok(by_address("CA", open.into_iter().map(|r| {
        let dba = s(r.get("businessDbaName"));
        let kind: Vec<String> = [s(r.get("licenseType")), s(r.get("licenseDesignation"))].into_iter().filter(|x| !x.is_empty()).collect();
        Row {
            name: if !dba.is_empty() && !js_re!("not available", "i").is_match(&dba) { dba } else { s(r.get("businessLegalName")) },
            address: some(s(r.get("premiseStreetAddress"))),
            city: some(title_case(&s(r.get("premiseCity")))),
            zip: some(head(&s(r.get("premiseZipCode")), 5)),
            phone: some(s(r.get("businessPhone"))),
            website: None,
            lat: position(r.get("premiseLatitude")),
            lon: position(r.get("premiseLongitude")),
            license: License { number: s(r.get("licenseNumber")), kind: Some(kind.join(", ")), status: Some(s(r.get("licenseStatus"))), expires: some(head(&s(r.get("expirationDate")), 10)) },
        }
    }).collect()))
}

/// One state's open storefronts from its license list.
pub async fn list_registry(net: &Net, state: &str, log: &(dyn Fn(&str) + Sync)) -> Result<Vec<RegistryStore>, Error> {
    match state {
        "MO" => missouri(net).await,
        "MI" => michigan(net, log).await,
        "NY" => new_york(net, log).await,
        "CT" => connecticut(net).await,
        "MA" => massachusetts(net, log).await,
        "WA" => washington(net, log).await,
        "CA" => california(net, log).await,
        _ => oklahoma(net, log).await,
    }
}

// ---- Map positions: the US Census Bureau's geocoder (free, batches of up to 10,000 addresses) ----

const CENSUS_BATCH: &str = "https://geocoding.geo.census.gov/geocoder/locations/addressbatch";

/// Fills in lat/lon for stores without one. Addresses the Census can't place stay without (and aren't saved).
pub async fn geocode(net: &Net, stores: &mut [RegistryStore], log: &(dyn Fn(&str) + Sync)) -> Result<(), Error> {
    let need: Vec<usize> = (0..stores.len()).filter(|&i| stores[i].lat.is_none() && stores[i].address.is_some() && stores[i].city.is_some()).collect();
    for (chunk, part) in need.chunks(1000).enumerate() {
        let q = |v: Option<&str>| format!("\"{}\"", v.unwrap_or("").replace('"', ""));
        let csv = part
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let st = &stores[i];
                [(chunk * 1000 + n).to_string(), q(st.address.as_deref()), q(st.city.as_deref()), q(Some(&st.state)), q(st.zip.as_deref())].join(",")
            })
            .collect::<Vec<_>>()
            .join("\n");
        let parts = [
            Part::Text { name: "benchmark", value: "Public_AR_Current" },
            Part::File { name: "addressFile", file_name: "addresses.csv", mime: "text/csv", bytes: csv.as_bytes() },
        ];
        let res = net.request(CENSUS_BATCH, Body::Multipart(&parts), &[], DELAY).await?;
        if !res.ok() {
            return Err(Error(format!("{} from the Census geocoder", res.status)));
        }
        let mut placed = 0;
        for r in parse_csv(&res.text()) {
            let Some(&i) = r.first().and_then(|x| x.parse::<usize>().ok()).and_then(|n| need.get(n)) else { continue };
            let m = js_re!(r"^(-?[\d.]+),(-?[\d.]+)$").captures(r.get(5).map_or("", String::as_str)).map(|m| (js::number(&m[1]), js::number(&m[2])));
            if let (Some("Match"), Some((lon, lat))) = (r.get(2).map(String::as_str), m) {
                stores[i].lon = Some(lon);
                stores[i].lat = Some(lat);
                placed += 1;
            }
        }
        log(&format!("registry: the Census placed {placed} of {} addresses", part.len()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_csv() {
        assert_eq!(
            split_address("14470 Livernois AVE Suite D, Detroit MI 48238"),
            ("14470 Livernois AVE Suite D".into(), Some("Detroit".into()), Some("MI".into()), Some("48238".into()))
        );
        assert_eq!(split_address("nowhere"), ("nowhere".into(), None, None, None));
        assert_eq!(parse_csv("a,\"b,c\",\"d\"\"e\"\r\n\r\n1,2,3"), [vec!["a", "b,c", "d\"e"], vec!["1", "2", "3"]]);
        assert_eq!(us_date("1/5/2027").as_deref(), Some("2027-01-05"));
        assert_eq!(title_case("GREEN LEAF CO"), "Green Leaf Co");
        assert_eq!(title_case("Green LEAF"), "Green LEAF");
        assert_eq!(percent_decode("a%2Fb%22"), "a/b\"");
    }

    #[test]
    fn form_fields() {
        let page = r#"<input type="hidden" name="__VIEWSTATE" value="a&amp;b"><input name="q" value="x"><input type="submit" name="go" value="Go">
            <select name="s"><option value="1">One</option><option selected="selected" value="2">Two</option></select>"#;
        assert_eq!(
            FormSession::fields(page),
            [("__VIEWSTATE".to_string(), "a&b".to_string()), ("q".into(), "x".into()), ("s".into(), "2".into())]
        );
    }

    #[test]
    fn omma_flags_read_as_the_typescript_ones() {
        let rec = |status: Option<&str>, exp: Option<&str>| LicenseRecord {
            license_number: "DAAA-X".into(), license_type: None, status: status.map(Into::into), legal_name: None,
            trade_name: None, address: None, phone: None, hours: None, expires_on: exp.map(Into::into),
        };
        let today = "2026-11-06";
        assert_eq!(omma_flag("DAAA-X", None, today).as_deref(), Some("OMMA Verify has no license DAAA-X"));
        assert_eq!(omma_flag("DAAA-X", Some(&rec(Some("Revoked"), None)), today).as_deref(), Some("OMMA license DAAA-X is Revoked"));
        assert_eq!(omma_flag("DAAA-X", Some(&rec(None, None)), today).as_deref(), Some("OMMA license DAAA-X is unknown"));
        assert_eq!(
            omma_flag("DAAA-X", Some(&rec(Some("Active"), Some("2026-11-05"))), today).as_deref(),
            Some("OMMA license DAAA-X expired 2026-11-05 (OMMA still lists it as Active)")
        );
        assert_eq!(omma_flag("DAAA-X", Some(&rec(Some("Active - Pending"), Some("2026-11-06"))), today), None);
    }
}
