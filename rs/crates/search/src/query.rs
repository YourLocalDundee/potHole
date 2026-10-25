//! Free text such as "concentrate under $10/g", "sativa eighth over 25% thc on sale" or "live rosin 1g under 30"
//! turned into search filters (`parseQuery` in `src/lib/query-text.ts`). Words that aren't understood are kept as the
//! name, subtype and brand text.
//!
//! Each pattern is the TypeScript one with JavaScript's meaning (`normalize::js::re`). The look-behinds and the one
//! look-ahead, which Rust's regex lacks, are checked by hand.

use crate::Filters;
use model::Form;
use normalize::js::{self, js_re, Regex};
use serde::Serialize;
use std::sync::LazyLock;

/// What `parseQuery` gives (`ParsedQuery`); a field it didn't fill is none.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Parsed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_types: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forms: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strain_types: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizes_g: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_price_per_g: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_thc_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_sale_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub infused: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub services: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_now: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flower_kinds: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_flower_kinds: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
}

impl Parsed {
    /// The search's filters with these under them: a filter the search body sets wins
    /// (`{ ...parsed, ...b.filters, openNow: b.filters.openNow ?? openNow }`).
    pub fn under(self, f: &Filters) -> Filters {
        let mut out = f.clone();
        macro_rules! fill {
            ($($k:ident),*) => { $( if out.$k.is_none() { out.$k = self.$k; } )* };
        }
        fill!(product_types, forms, strain_types, sizes_g, max_price, max_price_per_g, min_thc_pct, on_sale_only, infused,
            services, open_now, flower_kinds, exclude_flower_kinds, tiers, text);
        out
    }
}

/// `Number(text)` of a matched number.
fn number(t: &str) -> f64 {
    js::number(t)
}

fn push(list: &mut Option<Vec<String>>, v: &str) {
    list.get_or_insert_with(Vec::new).push(v.to_owned());
}

fn has(list: &Option<Vec<String>>, v: &str) -> bool {
    list.as_ref().is_some_and(|l| l.iter().any(|x| x == v))
}

/// The words in the form lists ("Live Rosin", "Badder/Budder", "Cartridge") as regexes, longer names first so "live
/// rosin" wins over "rosin" (`formRules`).
static FORM_RULES: LazyLock<Vec<(Regex, &'static str, &'static str)>> = LazyLock::new(|| {
    let mut rules = Vec::new();
    for f in Form::ALL {
        let name = f.text();
        let pattern = if f.code() <= Form::Jam.code() {
            let words: Vec<String> =
                name.split('/').map(|w| js_re!(r"\s+").replace_all(&js::trim(w).to_lowercase(), r"\s*").into_owned()).collect();
            format!(r"\b(?:{})\b", words.join("|"))
        } else {
            let w = name.to_lowercase();
            let re = match w.as_str() {
                "cartridge" => "carts?|cartridges?".to_owned(),
                "disposable" => "disposables?".to_owned(),
                "pod" => "pods?".to_owned(),
                _ => format!("{w}s?"),
            };
            format!(r"\b(?:{re})\b")
        };
        let ty = if f.code() <= Form::Jam.code() { "Concentrates" } else { "Vape Pens" };
        rules.push((js::re(&pattern, "i"), name, ty));
    }
    // A stable sort, as JavaScript's is.
    rules.sort_by_key(|r| std::cmp::Reverse(js::len16(r.1)));
    rules
});

const TYPE_WORDS: [(&str, &str); 7] = [
    (r"\binfused\s+pre[\s-]*rolls?\b", "Infused Pre-rolls"),
    (r"\b(?:pre[\s-]*rolls?|prerolls?|joints?|blunts?)\b", "Pre-rolls"),
    (r"\b(?:concentrates?|dabs?|extracts?)\b", "Concentrates"),
    (r"\b(?:vapes?|vape\s*pens?|carts?|cartridges?|disposables?|pods?)\b", "Vape Pens"),
    (r"\b(?:edibles?|gumm(?:y|ies)|chocolates?)\b", "Edibles"),
    (r"\b(?:drinks?|beverages?|sodas?)\b", "Drinks"),
    (r"\b(?:flower|buds?|eighths?|ounces?|zips?|quarters?)\b", "Flower"),
];

/// The sizes. Each pattern starts with `(?<![\d.])`, checked by hand: none starts inside a number, so "3.5g" isn't
/// ".5g" (half a gram), nor "1.7g" "7g" (2026-10-25).
const SIZE_WORDS: [(&str, f64); 7] = [
    (r"\b(?:half\s*(?:a\s*)?gram|\.5\s*g|0\.5\s*g)\b", 0.5),
    (r"\b(?:eighths?|1\/8(?:\s*oz)?|3\.5\s*g)\b", 3.5),
    (r"\b(?:quarters?|1\/4(?:\s*oz)?|7\s*g)\b", 7.0),
    (r"\b(?:half\s*(?:an?\s*)?(?:oz|ounce)|1\/2\s*oz|14\s*g)\b", 14.0),
    (r"\b(?:ounces?|zips?|1\s*oz|28\s*g)\b", 28.0),
    (r"(?:1\s*g|one\s+gram|a\s+gram)\b", 1.0),
    (r"2\s*g\b", 2.0),
];

static TYPE_RES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| TYPE_WORDS.iter().map(|(p, t)| (js::re(p, "i"), *t)).collect());
static SIZE_RES: LazyLock<Vec<(Regex, f64)>> = LazyLock::new(|| SIZE_WORDS.iter().map(|(p, g)| (js::re(p, "i"), *g)).collect());
static STRAIN_RES: LazyLock<Vec<(Regex, &'static str)>> =
    LazyLock::new(|| ["Indica", "Sativa", "Hybrid"].into_iter().map(|t| (js::re(&format!(r"\b{t}s?\b"), "i"), t)).collect());

/// The text being read, with what's understood taken out as it goes.
struct Text(String);

impl Text {
    /// Takes `re`'s first match out (replaced by a space), giving its first group (or the whole match).
    fn take(&mut self, re: &Regex) -> Option<String> {
        let c = re.captures(&self.0)?;
        let m = c.get(0).unwrap();
        let g = c.get(1).map_or(m.as_str(), |g| g.as_str()).to_owned();
        self.0.replace_range(m.range(), " ");
        Some(g)
    }

    fn took(&mut self, re: &Regex) -> bool {
        self.take(re).is_some()
    }

    /// Like `take`, for a pattern that starts with a look-behind: a match whose text before it fails `allowed` is
    /// skipped, as JavaScript would.
    fn take_not_after(&mut self, re: &Regex, allowed: impl Fn(&str) -> bool) -> Option<String> {
        let (range, whole, g) = {
            let c = js::captures_not_after(re, &self.0, allowed).into_iter().next()?;
            let m = c.get(0).unwrap();
            (m.range(), m.as_str().to_owned(), c.get(1).map(|g| g.as_str().to_owned()))
        };
        self.0.replace_range(range, " ");
        Some(g.unwrap_or(whole))
    }

    /// `\b(?:under|below|less\s+than|max|<=?|cheaper\s+than)\s*\$?\s*(\d+(?:\.\d+)?)\b(?!\s*%)`: a price, not a THC
    /// share. Where the number with its decimals is followed by a %, JavaScript backs off to the whole number alone,
    /// which then ends at the point and passes ("under 2.5%" is a price of 2).
    fn take_price(&mut self) -> Option<f64> {
        let re = js_re!(r"\b(?:under|below|less\s+than|max|<=?|cheaper\s+than)\s*\$?\s*(\d+)(\.\d+)?", "i");
        let pct = js_re!(r"^\s*%");
        let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let mut at = 0;
        while at <= self.0.len() {
            let c = re.captures_at(&self.0, at)?;
            let start = c.get(0).unwrap().start();
            let int = c.get(1).unwrap();
            let ends = c.get(2).map(|f| f.end()).into_iter().chain([int.end()]);
            let found = ends.into_iter().find(|&end| !word(self.0[end..].chars().next()) && !pct.is_match(&self.0[end..]));
            if let Some(end) = found {
                let v = number(&self.0[int.start()..end]);
                self.0.replace_range(start..end, " ");
                return Some(v);
            }
            at = start + self.0[start..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }
}

fn not_after(chars: &'static str) -> impl Fn(&str) -> bool {
    move |before: &str| !before.chars().next_back().is_some_and(|c| chars.contains(c))
}

/// `parseQuery`.
pub fn parse(input: &str) -> Parsed {
    let mut s = Text(format!(" {input} "));
    let mut out = Parsed::default();

    // Prices first, so their numbers aren't read as sizes.
    if let Some(v) =
        s.take(js_re!(r"\b(?:under|below|less\s+than|max|<=?|cheaper\s+than)\s*\$?\s*(\d+(?:\.\d+)?)\s*(?:\/|per|a)\s*(?:g|gram)\b", "i"))
    {
        out.max_price_per_g = Some(number(&v));
    }
    if let Some(v) = s.take(js_re!(r"\$\s*(\d+(?:\.\d+)?)\s*(?:\/|per|a)\s*(?:g|gram)\b", "i"))
        && out.max_price_per_g.is_none()
    {
        out.max_price_per_g = Some(number(&v));
    }
    if let Some(v) = s.take_price() {
        out.max_price = Some(v);
    }
    let thc = s
        .take(js_re!(r"\b(?:over|above|at\s+least|min|>=?)\s*(\d+(?:\.\d+)?)\s*%\s*(?:thc)?", "i"))
        .or_else(|| s.take(js_re!(r"\b(\d+(?:\.\d+)?)\s*%\s*\+?\s*thc\b", "i")));
    if let Some(v) = thc {
        out.min_thc_pct = Some(number(&v));
    }

    if s.took(js_re!(r"\bbest\s+deals?\b|\btop\s+deals?\b", "i")) {
        out.sort = Some("deal_score".into());
    }
    if s.took(js_re!(r"\bon\s+sale\b|\bsales?\b|\bdeals?\b|\bdiscounted\b", "i")) {
        out.on_sale_only = Some(true);
    }
    if s.took(js_re!(r"\bopen\s+now\b", "i")) {
        out.open_now = Some(true);
    }
    if s.took(js_re!(r"\bdelivery\b|\bdelivered\b", "i")) {
        out.services = Some(vec!["delivery".into()]);
    }
    if s.took(js_re!(r"\bnot\s+infused\b|\bno\s+infused\b|\bnon[\s-]*infused\b", "i")) {
        out.infused = Some("exclude".into());
    }
    // "no shake", "without trim", "no ground": hide those kinds of flower.
    for (re, kind) in [
        (js_re!(r"\b(?:no|without|not)\s+(?:shake|trim)\b", "i"), "Shake"),
        (js_re!(r"\b(?:no|without|not)\s+ground\b", "i"), "Ground"),
        (js_re!(r"\b(?:no|without|not)\s+smalls\b", "i"), "Smalls"),
    ] {
        if s.took(re) {
            push(&mut out.exclude_flower_kinds, kind);
        }
    }
    for (re, kind) in [
        (js_re!(r"\b(?:shake|trim)\b", "i"), "Shake"),
        (js_re!(r"\bsmalls\b", "i"), "Smalls"),
        (js_re!(r"\bground\s+flower\b", "i"), "Ground"),
    ] {
        if s.took(re) {
            push(&mut out.flower_kinds, kind);
            if !has(&out.product_types, "Flower") {
                push(&mut out.product_types, "Flower");
            }
        }
    }
    for (re, tier) in [
        (js_re!(r"\btop[\s-]*shelf\b", "i"), "Top shelf"),
        (js_re!(r"\bmid[\s-]*shelf\b", "i"), "Mid shelf"),
        (js_re!(r"\bexotics?\b", "i"), "Exotic"),
        (js_re!(r"\bpremium\b", "i"), "Premium"),
        (js_re!(r"\bmids\b", "i"), "Mids"),
        (js_re!(r"\bcraft\b", "i"), "Craft"),
    ] {
        if s.took(re) {
            push(&mut out.tiers, tier);
        }
    }

    for (re, form, ty) in FORM_RULES.iter() {
        if s.took(re) {
            push(&mut out.forms, form);
            if !has(&out.product_types, ty) {
                push(&mut out.product_types, ty);
            }
        }
    }
    for (re, g) in SIZE_RES.iter() {
        // These patterns have no group, so what's taken is the whole match.
        let Some(whole) = s.take_not_after(re, not_after("0123456789.")) else { continue };
        out.sizes_g.get_or_insert_with(Vec::new).push(*g);
        // "eighth", "ounce" and "quarter" also say flower.
        if js_re!("eighth|ounce|zip|quarter", "i").is_match(&whole) && out.product_types.is_none() {
            out.product_types = Some(vec!["Flower".into()]);
        }
    }
    if let Some(v) = s.take_not_after(js_re!(r"(\d+(?:\.\d+)?)\s*(?:g|grams?)\b", "i"), not_after("0123456789.$")) {
        out.sizes_g.get_or_insert_with(Vec::new).push(number(&v));
    }
    if s.took(js_re!(r"\binfused\b", "i")) {
        out.infused = Some("only".into());
    }

    for (re, ty) in TYPE_RES.iter() {
        if s.took(re) && !has(&out.product_types, ty) {
            push(&mut out.product_types, ty);
        }
    }
    for (re, t) in STRAIN_RES.iter() {
        if s.took(re) {
            push(&mut out.strain_types, t);
        }
    }
    if s.took(js_re!(r"\b(?:cheapest|lowest\s+price|best\s+price)\b", "i")) {
        out.sort = Some("price_per_g".into());
    }
    if s.took(js_re!(r"\b(?:closest|nearest|nearby)\b", "i")) {
        out.sort = Some("distance".into());
    }

    let rest = js_re!(r"\b(?:find|show|me|for|the|a|an|some|cheap|any|with|in|near|around|of|and|i|want|need|price|prices)\b", "i")
        .replace_all(&s.0, " ");
    let rest = js_re!(r"[^\w\s'&.-]").replace_all(&rest, " ");
    let rest = js_re!(r"\s+").replace_all(&rest, " ");
    let rest = js::trim(&rest);
    if !rest.is_empty() {
        out.text = Some(rest.to_owned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples() {
        let p = parse("concentrate under $10/g");
        assert_eq!(p.max_price_per_g, Some(10.0));
        assert_eq!(p.product_types.as_deref(), Some(&["Concentrates".to_owned()][..]));
        assert_eq!(p.text, None);
        let p = parse("sativa eighth over 25% thc on sale");
        assert_eq!((p.min_thc_pct, p.on_sale_only, p.sizes_g.clone()), (Some(25.0), Some(true), Some(vec![3.5])));
        assert_eq!(p.strain_types.as_deref(), Some(&["Sativa".to_owned()][..]));
        assert_eq!(p.product_types.as_deref(), Some(&["Flower".to_owned()][..]));
        let p = parse("live rosin 1g under 30");
        assert_eq!((p.max_price, p.sizes_g.clone()), (Some(30.0), Some(vec![1.0])));
        assert_eq!(p.forms.as_deref(), Some(&["Live Rosin".to_owned()][..]));
        // The look-ahead backs off to the whole number.
        assert_eq!(parse("under 2.5%").max_price, Some(2.0));
        assert_eq!(parse("under 25%").max_price, None);
        // A size doesn't start inside a number.
        let p = parse("blue dream 3.5g");
        assert_eq!((p.sizes_g, p.text.as_deref()), (Some(vec![3.5]), Some("blue dream")));
        assert_eq!(parse("1.7g").sizes_g, Some(vec![1.7]));
        assert_eq!(parse("2.5g").sizes_g, Some(vec![2.5]));
        assert_eq!(parse("find me some Blue Dream").text.as_deref(), Some("Blue Dream"));
        assert_eq!(parse("21g").sizes_g, Some(vec![21.0]));
    }
}
