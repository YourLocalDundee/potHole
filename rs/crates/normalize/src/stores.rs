//! Store matching helpers: addresses, phone numbers, store names and how alike two names are (`src/lib/normalize.ts`,
//! "address matching helpers").

use crate::js::js_re;

fn address_word(w: &str) -> &str {
    match w {
        "east" => "e",
        "west" => "w",
        "north" => "n",
        "south" => "s",
        "boulevard" => "blvd",
        "highway" | "us" | "ok" => "hwy",
        "street" => "st",
        "avenue" => "ave",
        "road" => "rd",
        "drive" => "dr",
        "lane" => "ln",
        _ => w,
    }
}

pub fn normalize_address(a: Option<&str>) -> String {
    let lower = a.unwrap_or("").to_lowercase();
    let spaced = js_re!(r"[.,\-#&]").replace_all(&lower, " ");
    js_re!(r"\s+")
        .split(&spaced)
        .filter(|w| !w.is_empty())
        .map(address_word)
        .filter(|w| *w != "suite" && *w != "ste")
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn street_number(a: Option<&str>) -> Option<String> {
    js_re!(r"^\s*(\d+)").captures(a.unwrap_or("")).map(|m| m[1].to_owned())
}

/// The last ten digits of a phone number, or None when it has fewer.
pub fn phone_digits(p: Option<&str>) -> Option<String> {
    let digits: Vec<char> = p.unwrap_or("").chars().filter(char::is_ascii_digit).collect();
    let last: String = digits[digits.len().saturating_sub(10)..].iter().collect();
    (last.len() == 10).then_some(last)
}

const GENERIC_NAME_WORDS: &[&str] = &[
    "dispensary", "cannabis", "llc", "co", "company", "the", "medical", "marijuana", "of", "drive", "thru", "now",
    "open", "i",
];

/// A store name without generic words or the city, for comparing names across sources.
pub fn core_name(name: &str, city: Option<&str>) -> String {
    let city = city.unwrap_or("").to_lowercase();
    let city_words: Vec<&str> = js_re!(r"\s+").split(&city).collect();
    let lower = name.to_lowercase();
    let cleaned = js_re!(r"[^a-z0-9 ]").replace_all(&lower, " ");
    js_re!(r"\s+")
        .split(&cleaned)
        .filter(|w| !w.is_empty() && !GENERIC_NAME_WORDS.contains(w) && !city_words.contains(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Similarity from 0 to 1: the Dice coefficient on pairs of UTF-16 units, as the TypeScript counts them.
pub fn similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    let pairs = |s: &[u16]| {
        let mut out = std::collections::HashMap::<[u16; 2], usize>::new();
        for w in s.windows(2) {
            *out.entry([w[0], w[1]]).or_default() += 1;
        }
        out
    };
    let (pa, pb) = (pairs(&a), pairs(&b));
    let overlap: usize = pa.iter().map(|(p, n)| (*n).min(pb.get(p).copied().unwrap_or(0))).sum();
    let total = a.len() as f64 - 1.0 + (b.len() as f64 - 1.0);
    if total > 0.0 { 2.0 * overlap as f64 / total } else { 0.0 }
}
