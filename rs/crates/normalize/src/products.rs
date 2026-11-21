//! Product names: splitting them into parts, multipack sizes, the strain type a name states, and the master product
//! key that compares one product across stores (`src/lib/products.ts`). The name splitting follows
//! LJrobinson/MenuGoblinNormalizer: brand first, then category hints, weight aliases, then the rest is the product.

use crate::js::{self, js_re};
use crate::weights::GRAMS_PER_OUNCE;
use model::StrainType;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    High,
    Medium,
    Low,
}

impl Confidence {
    pub fn text(self) -> &'static str {
        match self {
            Confidence::High => "high",
            Confidence::Medium => "medium",
            Confidence::Low => "low",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NameParts {
    pub brand: Option<String>,
    pub product: String,
    pub category: Option<String>,
    pub weight_g: Option<f64>,
    pub pack_count: Option<u32>,
    /// High: brand, product, category and weight all found. Medium: two or three. Low: fewer.
    pub confidence: Confidence,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pack {
    pub count: u32,
    pub piece_g: f64,
    pub total_g: f64,
}

static WEIGHT_WORDS: LazyLock<Vec<(Regex, f64)>> = LazyLock::new(|| {
    [
        (r"\bhalf\s*(?:a\s*)?gram\b", 0.5),
        (r"\b(?:1\/8(?:\s*oz)?|eighth)\b", 3.5),
        (r"\b(?:1\/4(?:\s*oz)?|quarter)\b", 7.0),
        (r"\b(?:1\/2\s*oz|half\s*(?:an?\s*)?(?:oz|ounce))\b", 14.0),
        (r"\b(?:1\s*oz|ounce|zip)\b", GRAMS_PER_OUNCE),
    ]
    .into_iter()
    .map(|(p, g)| (js::re(p, "i"), g))
    .collect()
});

static CATEGORY_HINTS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("Infused Pre-rolls", r"\binfused\s*(?:pre[\s-]*rolls?|joints?|blunts?)\b"),
        ("Pre-rolls", r"\b(?:pre[\s-]*rolls?|prerolls?|joints?|blunts?|pr)\b"),
        ("Vape Pens", r"\b(?:carts?|cartridges?|vapes?|disposables?|pods?|aio|all[\s-]*in[\s-]*one|510)\b"),
        ("Concentrates", r"\b(?:badder|budder|batter|shatter|wax|crumble|diamonds|sauce|rosin|resin|sugar|hash|kief|rso|distillate|concentrates?|dabs?)\b"),
        ("Edibles", r"\b(?:gumm(?:y|ies)|chocolates?|cookies?|brownies?|edibles?|candies|candy|mints?|chews?|lozenges?|taffy)\b"),
        ("Drinks", r"\b(?:drinks?|sodas?|seltzers?|beverages?|shots?|tea|lemonade)\b"),
        ("Flower", r"\b(?:flower|buds?|smalls|shake|popcorn|eighth|1\/8)\b"),
    ]
    .into_iter()
    .map(|(c, p)| (c, js::re(p, "i")))
    .collect()
});

/// "5pk 0.5g", "5 x 0.5g", "5x.5g", "(5) 0.5g", "0.5g x 5", "5 pack - 0.5g". None when there's no multipack.
pub fn pack_size(name: &str) -> Option<Pack> {
    static PATTERNS: LazyLock<Vec<(Regex, bool)>> = LazyLock::new(|| {
        let g = r"(\d*\.?\d+)\s*(?:g|grams?)\b";
        // "5pk", "5 pack", "5-Pack" (the hyphen since 2026-11-21).
        let unit = r"-?\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b";
        // true: the count is the first group, the piece weight the second.
        vec![
            (js::re(&format!(r"\b(\d+)\s*{unit}[^0-9.]{{0,12}}{g}"), "i"), true),
            (js::re(&format!(r"{g}[^0-9.]{{0,12}}\b(\d+)\s*{unit}"), "i"), false),
            (js::re(&format!(r"\b(\d+)\s*[x×]\s*{g}"), "i"), true),
            (js::re(&format!(r"{g}\s*[x×]\s*(\d+)\b"), "i"), false),
            (js::re(&format!(r"\((\d+)\)\s*{g}"), "i"), true),
        ]
    });
    static EACH: LazyLock<Regex> = LazyLock::new(|| js::re(r"(\d*\.?\d+)\s*(?:g|grams?)\s*(?:each|ea)\b", "i"));
    static COUNT: LazyLock<Regex> =
        LazyLock::new(|| js::re(r"\b(\d+)\s*-?\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b", "i"));
    // Two different counts ("6-14pk ... 10pk") or a range ("6-14pk"): no pack can be trusted (2026-11-17).
    if ambiguous_pack(name) {
        return None;
    }
    // A size the name says is each one's, with a count anywhere: that's the piece, whatever other size stands next to
    // the count. "5 Pack 1.75g | 0.35g ea" was 5 × 1.75 g and "7pk Prerolls | 3.5g (0.5g Ea)" 24.5 g until
    // 2026-11-21 (141 prices in 5 states).
    if let (Some(e), Some(c)) = (EACH.captures(name), COUNT.captures(name)) {
        let (piece_g, count) = (js::number(&e[1]), js::number(&c[1]));
        if count > 1.0 && count <= 100.0 && piece_g > 0.0 && piece_g <= 3.5 {
            return Some(Pack { count: count as u32, piece_g, total_g: js::round(count * piece_g * 1000.0) / 1000.0 });
        }
    }
    // Two sizes the count ties together, one the pack's and one each piece's: ".5g 2-pack (1g)", "5-Pack x 0.7g
    // (3.5g)", "0.75g 2pk | 1.5g". ".5g 2-pack (1g)" read as two of 1 g until 2026-11-21.
    if let Some(c) = COUNT.captures(name) {
        let count = js::number(&c[1]);
        let sizes = crate::weights::sizes_in_name(name);
        if count > 1.0 && count <= 100.0 {
            for &piece_g in &sizes {
                if let Some(&total_g) = sizes.iter().find(|t| piece_g > 0.0 && piece_g <= 3.5 && (count * piece_g - **t).abs() <= 0.03 * **t) {
                    return Some(Pack { count: count as u32, piece_g, total_g });
                }
            }
        }
    }
    for (i, (re, count_first)) in PATTERNS.iter().enumerate() {
        let Some(m) = re.captures(name) else { continue };
        let (a, b) = (js::number(&m[1]), js::number(&m[2]));
        let (count, piece_g) = if *count_first { (a, b) } else { (b, a) };
        // "7pk | 3.5g": an eighth is the pack's total, not each joint's (St. Louis, 2026-11-17). So is any size from
        // 1.5 g in a pack of three or more: "5pk 1.75g" (Dogwalkers minis), "5PK | 2g", "5pk 2.5g", "3pk 3g", read
        // as 5 or 3 pieces of that size until 2026-11-20 (161 offers in 8 states, "6 Pack Prerolls 3g" at 18 g).
        // Under 1.5 g it's each piece's ("Infused Blunts 1.3g 5 pack | 6.5g"), and so is any size the name says is
        // each one's ("Infused Joints | 1.5g each | 5pk"). Since 2026-11-21 a pack of two as well, when the name
        // counts packs ("2pk 1.8g", "2.4g 2 Pack": 306 odd sizes, each plainly two halves; "1.5g 2pk" at New York's
        // usual price per gram only as 1.5 g in all), not when it multiplies ("2 x 1.5g").
        let whole_from = if i < 2 { 2.0 } else { 3.0 };
        if count >= whole_from && count <= 100.0 && (1.5..=3.5).contains(&piece_g) && !EACH.is_match(name) {
            return Some(Pack { count: count as u32, piece_g: js::round(piece_g / count * 1000.0) / 1000.0, total_g: piece_g });
        }
        if count > 1.0 && count <= 100.0 && piece_g > 0.0 && piece_g <= 3.5 {
            return Some(Pack { count: count as u32, piece_g, total_g: js::round(count * piece_g * 1000.0) / 1000.0 });
        }
    }
    pack_apart(name)
}

/// A count of three or more and one size with words between them that `pack_size`'s patterns don't read past:
/// ".5G 40's Infused Preroll 5 Pack", "Kites .5G Motor Breath & Cap Junkie 10PK PR", "STIIIZY 40s | 4pk Infused
/// Pre-Roll 2g". Read as when they stand together: under 1.5 g each piece's, from 1.5 to 3.5 g the pack's. Only the
/// name's one size, and not for a pack of two, whose one size is as often both pieces as each (a look at every
/// state's prices, 2026-11-21: 7,500 packs of three or more priced as one piece, and two-packs fitting either).
pub fn pack_apart(name: &str) -> Option<Pack> {
    static COUNT: LazyLock<Regex> = LazyLock::new(|| js::re(r"\b(\d+)\s*-?\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b", "i"));
    static EACH: LazyLock<Regex> = LazyLock::new(|| js::re(r"\d\s*(?:g|grams?)\s*(?:each|ea)\b", "i"));
    if ambiguous_pack(name) {
        return None;
    }
    let count = js::number(&COUNT.captures(name)?[1]);
    if !(3.0..=100.0).contains(&count) {
        return None;
    }
    let sizes = crate::weights::sizes_in_name(name);
    let size = *sizes.first()?;
    if sizes.iter().any(|g| (g - size).abs() > 0.0005) {
        return None;
    }
    let round = |g: f64| js::round(g * 1000.0) / 1000.0;
    if size > 0.0 && size < 1.5 {
        Some(Pack { count: count as u32, piece_g: size, total_g: round(count * size) })
    } else if (1.5..=3.5).contains(&size) && !EACH.is_match(name) {
        Some(Pack { count: count as u32, piece_g: round(size / count), total_g: size })
    } else {
        None
    }
}

/// A name giving a range of pack counts ("6-14pk") or two different counts ("10pk" and "14pk").
pub fn ambiguous_pack(name: &str) -> bool {
    static COUNTS: LazyLock<Regex> = LazyLock::new(|| js::re(r"(\d+-)?\b(\d+)\s*(?:pk|pack)\b", "i"));
    let mut seen: Option<String> = None;
    for m in COUNTS.captures_iter(name) {
        if m.get(1).is_some() {
            return true;
        }
        let n = m[2].to_owned();
        match &seen {
            Some(s) if *s != n => return true,
            _ => seen = Some(n),
        }
    }
    false
}

/// Under this a gram, a multipack's price is one piece's, not the pack's ("Cadillac Rainbow | Infused Joints | 1g
/// each | 28pk" at $3, sold as "1 g"). The cheapest real packs of joints run about $0.50 a gram.
const PACK_MIN_PRICE_PER_G: f64 = 0.3;

#[derive(Clone, Debug, PartialEq)]
pub struct Tier {
    pub price: f64,
    pub weight_g: Option<f64>,
    pub weight_source: String,
}

/// What `packTier` does to an item's only tier: Some((weight, source)) when it changes it. A multipack listed at one
/// piece's size ("5pk 0.5g" sold as 0.5 g) is usually priced for the pack, so its weight becomes the pack's; when that
/// makes it implausibly cheap, the price is one piece's and the weight stays.
pub fn pack_change(tier_count: usize, price: f64, weight_g: Option<f64>, pack: Option<Pack>) -> Option<(Option<f64>, String)> {
    let pack = pack?;
    let w = weight_g.filter(|w| *w != 0.0 && !w.is_nan())?;
    if tier_count != 1 || (w - pack.piece_g).abs() >= 0.01 {
        return None;
    }
    Some(if price / pack.total_g < PACK_MIN_PRICE_PER_G {
        (weight_g, format!("one piece of a {}-pack (too cheap for the whole pack)", pack.count))
    } else {
        (Some(pack.total_g), format!("multipack in name ({} × {} g)", pack.count, js::num_text(pack.piece_g)))
    })
}

/// `packTier` on tiers of price, weight and weight source.
pub fn pack_tier(mut tiers: Vec<Tier>, pack: Option<Pack>) -> Vec<Tier> {
    if let Some(t) = tiers.first()
        && let Some((w, source)) = pack_change(tiers.len(), t.price, t.weight_g, pack)
    {
        tiers[0].weight_g = w;
        tiers[0].weight_source = source;
    }
    tiers
}

/// A strain type the name states outright: "(Sativa)", "Indica Dominant", "- Hybrid".
pub fn strain_from_name(name: &str) -> Option<StrainType> {
    let (mut indica, mut sativa, mut hybrid) = (false, false, false);
    for m in js_re!(r"\b(indica|sativa|hybrid)\b", "i").captures_iter(name) {
        match m[1].to_lowercase().as_str() {
            "indica" => indica = true,
            "sativa" => sativa = true,
            _ => hybrid = true,
        }
    }
    // "Indica-dominant hybrid" and "Sativa hybrid" are hybrids.
    match (hybrid, indica, sativa) {
        (true, _, _) | (false, true, true) => Some(StrainType::Hybrid),
        (false, true, false) => Some(StrainType::Indica),
        (false, false, true) => Some(StrainType::Sativa),
        _ => None,
    }
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let keep = js_re!(r"\d").is_match(w) || (js::len16(w) <= 2 && w == w.to_uppercase());
            if keep { w.to_owned() } else { js::capitalize(w) }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn weight_in(text: &str) -> Option<f64> {
    for (re, g) in WEIGHT_WORDS.iter() {
        if re.is_match(text) {
            return Some(*g);
        }
    }
    if let Some(m) = js_re!(r"(\d*\.?\d+)\s*(?:g|gr|grams?)\b", "i").captures(text) {
        return Some(js::number(&m[1]));
    }
    js_re!(r"(\d*\.?\d+)\s*oz\b", "i").captures(text).map(|m| js::number(&m[1]) * GRAMS_PER_OUNCE)
}

/// Where the brand sits in ` name `: after the start or a separator, and followed by a separator or the end. The
/// TypeScript writes the "followed by" as a look-ahead; here each candidate is checked and the search moves on one
/// character, as a backtracking engine would. Returns the range that `replace` swaps for a space.
fn brand_in(rest: &str, brand: &str) -> Option<std::ops::Range<usize>> {
    let re = js::re(&format!(r"(^|[\s\-|(\[]){}", regex::escape(brand)), "i");
    let mut at = 0;
    while at <= rest.len() {
        let m = re.find_at(rest, at)?;
        let next = rest[m.end()..].chars().next();
        if next.is_none_or(|c| js::is_space(c) || "-|)]:,".contains(c)) {
            return Some(m.range());
        }
        at = m.start() + rest[m.start()..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// Splits a menu name into brand, product, category and weight. `brand` is the source's brand when it has one; it's
/// also taken off the name.
pub fn split_name(name: &str, brand: Option<&str>, product_type: Option<&str>) -> NameParts {
    let mut rest = format!(" {name} ");
    let mut found_brand = None;
    if let Some(b) = brand.filter(|b| !b.is_empty()) {
        let b = js::trim(b);
        if let Some(r) = brand_in(&rest, b) {
            rest.replace_range(r, " ");
        }
        found_brand = Some(b.to_owned());
    }
    // With no brand from the source, none is guessed from the name: menus put the strain, the brand or the product
    // type first ("Slurricane | Solvent | Sugar", "Hash Rosin - Fizz Face").
    let pack = pack_size(name);
    let weight_g = match pack {
        Some(p) => Some(p.total_g),
        None => weight_in(name),
    };
    let mut category = CATEGORY_HINTS.iter().find(|(_, re)| re.is_match(name)).map(|(c, _)| (*c).to_owned());
    if category.is_none() {
        category = product_type.map(str::to_owned);
    }
    if category.is_none() && weight_g == Some(3.5) {
        category = Some("Flower".into());
    }

    let steps: [(&Regex, &str); 11] = [
        (js_re!(r"\b\d+\s*(?:pk|pack|ct|count|pc|pcs)\b", "i"), " "),
        (js_re!(r"\(\d+\)"), " "),
        (js_re!(r"\b\d*\.?\d+\s*(?:g|gr|grams?|mg|oz)\b", "i"), " "),
        (js_re!(r"\b\d+\s*\/\s*\d+(?:\s*oz)?\b", "i"), " "),
        (js_re!(r"\b(?:eighth|quarter|half\s*(?:a\s*)?gram|half\s*oz|ounce)\b", "i"), " "),
        (js_re!(r"\(\s*(?:indica|sativa|hybrid)\s*\)", "i"), " "),
        (js_re!(r"\b(?:pre[\s-]*pack(?:ed|aged)?|prepack(?:ed|aged)?)\b", "i"), " "),
        (js_re!(r"[|[\]{}()]"), " "),
        (js_re!(r"\s+[-–:]\s+"), " "),
        (js_re!(r"^\s*[-–:]+|[-–:]+\s*$"), " "),
        (js_re!(r"\s+"), " "),
    ];
    let mut product = rest;
    for (re, with) in steps {
        product = re.replace_all(&product, with).into_owned();
    }
    let mut product = js::trim(&product).to_owned();
    if product.is_empty() {
        product = js::trim(name).to_owned();
    }
    let product = title_case(&product);

    let found = [found_brand.as_deref().is_some_and(|b| !b.is_empty()), !product.is_empty(), category.is_some(),
        weight_g.is_some()]
    .iter()
    .filter(|x| **x)
    .count();
    NameParts {
        brand: found_brand,
        product,
        category,
        weight_g: weight_g.map(|w| js::round(w * 1000.0) / 1000.0),
        pack_count: pack.map(|p| p.count),
        confidence: match found {
            4.. => Confidence::High,
            2.. => Confidence::Medium,
            _ => Confidence::Low,
        },
    }
}

// Words that say nothing about which product it is.
const KEY_STOP: &[&str] = &[
    "flower", "buds", "bud", "the", "and", "of", "by", "with", "a", "indica", "sativa", "hybrid", "dominant",
    "cannabis", "marijuana", "thc", "pre", "pack", "prepack", "packaged", "prepackaged", "premium", "med", "medical",
    "rec", "each", "new", "strain", "x",
];

fn words(s: &str) -> Vec<String> {
    let lower = s.to_lowercase();
    let lower = js_re!(r"[’']").replace_all(&lower, "");
    js_re!(r"[^a-z0-9]+").split(&lower).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

fn squash_brand(b: &str) -> String {
    b.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

/// Known brand names (ones other menus list as the brand), found inside names that come with none: "Cure Injoy - 2G
/// Disposable - Green Gusherz" -> "Cure Injoy". A brand matches when all its words appear together, in order; the
/// longest match wins.
pub struct BrandFinder {
    by_first_word: HashMap<String, Vec<(String, Vec<String>)>>,
}

impl BrandFinder {
    pub fn new<S: AsRef<str>>(brands: impl IntoIterator<Item = S>) -> BrandFinder {
        let mut by_first_word: HashMap<String, Vec<(String, Vec<String>)>> = HashMap::new();
        for name in brands {
            let w = words(name.as_ref());
            // Very short one-word brands ("OG", "Gas") would match ordinary words.
            if w.is_empty() || (w.len() == 1 && js::len16(&w[0]) < 5) {
                continue;
            }
            by_first_word.entry(w[0].clone()).or_default().push((name.as_ref().to_owned(), w));
        }
        for list in by_first_word.values_mut() {
            list.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        }
        BrandFinder { by_first_word }
    }

    pub fn find(&self, name: &str) -> Option<&str> {
        let w = words(name);
        let mut best: Option<&(String, Vec<String>)> = None;
        for i in 0..w.len() {
            for b in self.by_first_word.get(&w[i]).into_iter().flatten() {
                let all = b.1.iter().enumerate().all(|(k, x)| w.get(i + k) == Some(x));
                if all && best.is_none_or(|best| b.1.len() > best.1.len()) {
                    best = Some(b);
                }
            }
        }
        best.map(|b| b.0.as_str())
    }
}

// Different words menus use for the same thing.
fn key_synonym(w: &str) -> &str {
    match w {
        "cart" | "carts" | "cartridge" | "cartridges" | "510" => "cart",
        "disposable" | "disposables" | "aio" | "all-in-one" => "disposable",
        "preroll" | "prerolls" | "pre-roll" | "pre-rolls" | "joint" | "joints" => "preroll",
        "gummy" | "gummies" => "gummy",
        "chocolate" | "chocolates" => "chocolate",
        "budder" | "batter" => "badder",
        "diamond" => "diamonds",
        "sauces" => "sauce",
        "pod" | "pods" => "pod",
        "og" | "o.g." => "og",
        _ => w,
    }
}

/// The master product key: brand + product words + product type (+ dose for edibles and drinks). The size isn't part
/// of it, since each price tier has its own weight; word order doesn't matter.
pub fn product_key(name: &str, brand: Option<&str>, product_type: &str, thc_mg: Option<f64>) -> String {
    let parts = split_name(name, brand, Some(product_type));
    let key_brand = brand.or(parts.brand.as_deref()).unwrap_or("");
    let brand_lower = key_brand.to_lowercase();
    let brand_words: Vec<&str> = js_re!(r"[^a-z0-9]+").split(&brand_lower).filter(|w| !w.is_empty()).collect();
    let product = parts.product.to_lowercase();
    let product = js_re!(r"[’']").replace_all(&product, "");
    let product = js_re!(r"\bpre[\s-]+rolls?\b").replace_all(&product, "preroll");
    let product = js_re!(r"\ball[\s-]+in[\s-]+one\b").replace_all(&product, "disposable");
    let mut unique: Vec<&str> = Vec::new();
    for w in js_re!(r"[^a-z0-9.]+").split(&product) {
        let w = key_synonym(w);
        if !w.is_empty() && !KEY_STOP.contains(&w) && !brand_words.contains(&w) && !unique.contains(&w) {
            unique.push(w);
        }
    }
    unique.sort_unstable();
    let dose = if product_type == "Edibles" || product_type == "Drinks" {
        match thc_mg.filter(|m| *m != 0.0 && !m.is_nan()) {
            Some(mg) => format!("|{}mg", js::num_text(js::round(mg))),
            None => js_re!(r"(\d+)\s*mg\b", "i").captures(name).map_or(String::new(), |m| format!("|{}mg", &m[1])),
        }
    } else {
        String::new()
    };
    format!("{}|{}|{product_type}{dose}", squash_brand(key_brand), unique.join(" "))
}

#[cfg(test)]
mod suggest_names {
    #[test]
    fn sizes_come_off_product_names() {
        for (name, want) in [
            ("3.5g | Blue Dream", "Blue Dream"),
            ("1g - Wedding Cake Live Resin Cart", "Wedding Cake Live Resin Cart"),
            ("Gelato 28g", "Gelato"),
            ("10 Pack Diamond Infused Pre-roll", "Diamond Infused Pre-roll"),
            ("5pk Pre-Roll Sour Diesel (2.5g)", "Pre-roll Sour Diesel"),
        ] {
            assert_eq!(super::split_name(name, None, None).product, want, "{name}");
        }
    }
}

#[cfg(test)]
mod ambiguous_packs {
    use super::*;

    #[test]
    fn two_counts_or_a_range_is_no_pack() {
        assert_eq!(pack_size("Preroll | 6-14pk | 3.5g | Alien Sunset | 10pk | H |-| Common Buds"), None);
        assert_eq!(pack_size("Joints 5pk 0.5g").map(|p| p.count), Some(5));
        assert_eq!(pack_size("Joints 5pk 0.5g (5 pack)").map(|p| p.count), Some(5));
        assert!(ambiguous_pack("6-14pk"));
        assert!(!ambiguous_pack("10pk 3.5g"));
        assert!(!ambiguous_pack("Area 52 - 5 Pack 1g Prerolls"));
        assert_eq!(pack_size("Gush Mints Pre-Roll 7pk | 3.5g").map(|p| (p.count, p.total_g)), Some((7, 3.5)));
        // A pack of two counts the same way since 2026-11-21: two halves of the size given.
        assert_eq!(pack_size("Joints 2pk 3.5g").map(|p| (p.piece_g, p.total_g)), Some((1.75, 3.5)));
        assert_eq!(pack_size("White Cherries 2pk/1.8g - Stone Age").map(|p| (p.piece_g, p.total_g)), Some((0.9, 1.8)));
        assert_eq!(pack_size("2.4g 2pk Sherb Cake Infused Pre Roll Nugz").map(|p| p.total_g), Some(2.4));
        assert_eq!(pack_size("Runtz I Obama Runtz I 1.5g 2pk Pre-rolls").map(|p| p.total_g), Some(1.5));
        // Two of a size the name multiplies or calls each one's are two of that size.
        assert_eq!(pack_size("Minny Grown Zesty Parm Pre-Rolls | 2 x 1.5g").map(|p| p.total_g), Some(3.0));
        assert_eq!(pack_size("Pacific Stone | Cereal Milk | Blunts | 1.75g each | 2pk").map(|p| p.total_g), Some(3.5));
        assert_eq!(pack_size("Joints 2pk 1g").map(|p| p.total_g), Some(2.0));
        // The size said to be each one's is the piece, whatever stands next to the count.
        assert_eq!(pack_size("Dogwalkers Animal Face | 5 Pack 1.75g | 0.35g ea").map(|p| (p.piece_g, p.total_g)), Some((0.35, 1.75)));
        assert_eq!(pack_size("Airmail 7pk Prerolls | 3.5g (0.5g Ea)").map(|p| (p.count, p.total_g)), Some((7, 3.5)));
        assert_eq!(pack_size("Sour Diesel | Pre-Rolls | Sativa | 5 Pack | Total 1.75g | 0.35g each").map(|p| p.total_g), Some(1.75));
        assert_eq!(pack_size("Sativa Blend Pre-Roll Pack 3.5g (0.35g ea | 10-Pack)").map(|p| (p.count, p.total_g)), Some((10, 3.5)));
        // Two sizes the count ties together.
        assert_eq!(pack_size("PICC - Pre-Roll .5g 2-pack (1g) Chopstix - Sour Diesel").map(|p| (p.piece_g, p.total_g)), Some((0.5, 1.0)));
        assert_eq!(pack_size("Pineapple Express | Diamond Infused 0.75g 2pk | 1.5g").map(|p| (p.piece_g, p.total_g)), Some((0.75, 1.5)));
        assert_eq!(pack_size("Grow Sciences | 5-Pack x 0.7g (3.5g) Live Resin Rolls").map(|p| (p.count, p.total_g)), Some((5, 3.5)));
        assert_eq!(pack_size("Lil Leftys | Infused Blunts 1.3g 5 pack | 6.5g").map(|p| (p.piece_g, p.total_g)), Some((1.3, 6.5)));
        // A count and a size apart.
        assert_eq!(pack_size("- CEREAL MILK - .5G 40's Infused Mini Blunt 5 Pack").map(|p| (p.count, p.total_g)), Some((5, 2.5)));
        assert_eq!(pack_size("$20 Kites .5G Motor Breath & Cap Junkie 10PK PR").map(|p| p.total_g), Some(5.0));
        assert_eq!(pack_size("STIIIZY 40s | King Louis XIII 4pk Infused Pre-Roll 2g").map(|p| (p.piece_g, p.total_g)), Some((0.5, 2.0)));
        assert_eq!(pack_size("Fried Ice Cream 2pk Pre-Rolls - 1g"), None);
        assert_eq!(pack_size("Revelry Sequoia Kush | Flower 56pk | 28g"), None);
        // "5-PK", "5-Pack".
        assert_eq!(pack_size("DDIII | Black Garlic | Bubble Hash Infused .5g 5-PK").map(|p| (p.count, p.total_g)), Some((5, 2.5)));
        assert_eq!(pack_size("OG Redneck .5g Pre-Roll 6-Pack").map(|p| p.total_g), Some(3.0));
        assert_eq!(pack_size("Roaring 20s - 6 Pack Prerolls 3g - Forest Fire").map(|p| (p.count, p.total_g)), Some((6, 3.0)));
        assert_eq!(pack_size("Dogwalkers Choclava Pre-Roll Pack 5 Pack | 1.75g").map(|p| (p.piece_g, p.total_g)), Some((0.35, 1.75)));
        assert_eq!(pack_size("Lil Leftys Maui Pineapple | Infused Blunts 1.3g 5 pack | 6.5g").map(|p| p.total_g), Some(6.5));
        assert_eq!(pack_size("Churro Cheesecake | Infused Joints | 1.5g each | 5pk").map(|p| p.total_g), Some(7.5));
        assert_eq!(pack_size("Cantaloupe Haze | Mini Infused Pre-Roll | 2G | 5pk").map(|p| p.total_g), Some(2.0));
        assert!(!ambiguous_pack("Cali Vibes 2g Rice 3pk 8ct"));
    }
}
