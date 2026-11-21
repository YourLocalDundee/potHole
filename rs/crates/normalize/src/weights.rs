//! Raw menu sizes and prices as numbers that compare across stores (`src/lib/normalize.ts`, top half).

use crate::js::{self, js_re};
use regex::{Captures, Regex};

/// The industry convention: 1/8 oz = 3.5 g.
pub const GRAMS_PER_OUNCE: f64 = 28.0;

/// Types where price per gram means something (`WEIGHT_TYPES`).
pub fn by_weight(product_type: &str) -> bool {
    matches!(product_type, "Flower" | "Pre-rolls" | "Infused Pre-rolls" | "Concentrates" | "Vape Pens")
}

/// Types where price per 100 mg THC means something (`DOSE_TYPES`).
pub fn by_dose(product_type: &str) -> bool {
    matches!(product_type, "Edibles" | "Drinks")
}

/// "1/8" -> 0.125, "2.5" -> 2.5, junk -> None (`parseQuantity` on text).
pub fn parse_quantity(q: &str) -> Option<f64> {
    let s = js::trim(q);
    if let Some(m) = js_re!(r"^(\d+)\s*\/\s*(\d+)$").captures(s) {
        let d = js::number(&m[2]);
        return if d != 0.0 { Some(js::number(&m[1]) / d) } else { None };
    }
    let n = js::number(s);
    (n.is_finite() && n > 0.0).then_some(n)
}

/// `parseQuantity` on a number.
pub fn parse_quantity_number(n: f64) -> Option<f64> {
    parse_quantity(&js::num_text(n))
}

// NUMBER in the TypeScript is (?<![\d./])(\d*\.\d+|\d+): a number that doesn't start inside another one, so ".75g" is
// 0.75, not 75, and the "8 oz" in "1/8 oz" isn't eight ounces. The regex crate has no look-behind, so `find_number`
// checks the character before each match and looks again one character on, as a backtracking engine would.
const NUMBER: &str = r"(\d*\.\d+|\d+)";
const GRAMS: &str = r"\s*(?:g|gr|gram|grams)\b";

/// The first match of `re` (which starts with NUMBER) not preceded by a digit, dot or slash.
fn find_number<'h>(re: &Regex, text: &'h str) -> Option<Captures<'h>> {
    let mut at = 0;
    while at <= text.len() {
        let m = re.captures_at(text, at)?;
        let start = m.get(0).unwrap().start();
        match text[..start].chars().next_back() {
            Some(c) if c.is_ascii_digit() || c == '.' || c == '/' => {
                at = start + text[start..].chars().next().map_or(1, char::len_utf8);
            }
            _ => return Some(m),
        }
    }
    None
}

fn n(m: &Captures, i: usize) -> f64 {
    js::number(&m[i])
}

/// A weight in grams from a product name: "Badder | 7g" -> 7 (`weightFromName`).
pub fn weight_from_name(name: &str) -> Option<f64> {
    static SUM: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| js::re(&format!(r"{NUMBER}{GRAMS}\s*\+\s*{NUMBER}{GRAMS}"), "i"));
    static TIMES: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| js::re(&format!(r"\b(\d{{1,3}})\s*[x×]\s*{NUMBER}{GRAMS}"), "i"));
    static ONE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| js::re(&format!(r"{NUMBER}{GRAMS}"), "i"));
    static OZ: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| js::re(&format!(r"{NUMBER}\s*oz\b"), "i"));

    // "$40 oz", "($15/Oz)", "$5 per g": a price for a unit, not the size sold. The $ starts a word: in "Canna Whoop
    // A$$ 3.5g" it's part of a name (Dragon Fire Farms, 2026-11-20, read as 0.5 g).
    let unpriced =
        js_re!(r"(?:^|[^\w$])\$\s*\d*\.?\d+\s*(?:/|per|an?|each)?\s*(?:oz|ounces?|g|gr|grams?)\b", "i").replace_all(name, " ");
    let name: &str = &unpriced;
    // "1 1/4 Cone", "King Size 1 1/2 Papers": a paper size, not a quarter ounce.
    let papers = if js_re!(r"\b(?:cones?|papers?|rolling|wraps?)\b", "i").is_match(name) {
        // "1 1/4", "1-1/4\"", "1 1/4th" (Zig-Zag and RAW cones read as a quarter ounce, 2026-11-20).
        js_re!(r"\b\d+(?:\s+|\s*-\s*)\d/\d+(?:th)?\b|\b1\s*1/[24](?:th)?\b", "i").replace_all(name, " ")
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    // "10 G's", "10G's": a brand (Verano's, all:hours', Strane's), not ten grams. "10 G's | Terp Sugar | 1g" read as
    // 10 g for $35 (2026-11-21, about 60 prices in 8 states).
    let brand = js_re!(r"\b10\s*g['’]s\b", "i").replace_all(&papers, " ");
    // Any "N G's" beside a size of its own is a name too ("BB | Pre-Roll | 41 G's 1g"); alone, "28g's" is the size.
    let gs = js_re!(r"\b\d+\s*g['’]s\b", "i").replace_all(&brand, " ");
    let brand = if ONE.is_match(&gs) { gs } else { brand };
    let name: &str = &brand;
    // "1g+1g", "0.5g + 0.5g": the sum.
    if let Some(m) = find_number(&SUM, name) {
        return Some(n(&m, 1) + n(&m, 2));
    }
    // "2 x 1g", "(5x.7g)": count times size. The second number follows an x, so its look-behind always holds.
    if let Some(m) = TIMES.captures(name) {
        return Some(n(&m, 1) * n(&m, 2));
    }
    if let Some(m) = find_number(&ONE, name) {
        return Some(n(&m, 1));
    }
    if let Some(m) = find_number(&OZ, name) {
        return Some(n(&m, 1) * GRAMS_PER_OUNCE);
    }
    if js_re!(r"\b1\/8(?:th)?\b|\beighth\b", "i").is_match(name) {
        return Some(3.5);
    }
    if js_re!(r"\b1\/4(?:th)?\b|\bquarter\b", "i").is_match(name) {
        return Some(7.0);
    }
    // "Half Ounce", "half an oz", "1/2 ounce": 14 g. "Diamond OG Half Ounce" was a whole one (2026-11-21, 195 prices).
    if js_re!(r"\b1\/2\s*(?:oz|ounce)\b|\bhalf[\s-]*(?:an?\s+)?(?:oz|ounce)\b", "i").is_match(name) {
        return Some(14.0);
    }
    // "OZ Kush", "GMO x OZ": a strain, not a size ("Live Resin Cartridge OZ Kush" as a 28 g cartridge, 2026-11-21).
    let strain = js_re!(r"\boz\s+kush\b|[x×]\s*oz\b", "i").replace_all(name, " ");
    if js_re!(r"\boz\b|\bounce\b", "i").is_match(&strain) {
        return Some(GRAMS_PER_OUNCE);
    }
    None
}

/// Every amount in grams a name gives ("5-Pack x 0.7g (3.5g)": 0.7 and 3.5), for telling whether a listed size is one
/// the name states too.
pub fn sizes_in_name(name: &str) -> Vec<f64> {
    static ONE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| js::re(&format!(r"{NUMBER}{GRAMS}"), "i"));
    let mut out = Vec::new();
    let mut at = 0;
    while at <= name.len() {
        let Some(m) = ONE.captures_at(name, at) else { break };
        let whole = m.get(0).unwrap();
        // As `find_number`: a number that starts inside another one isn't one.
        if !matches!(name[..whole.start()].chars().next_back(), Some(c) if c.is_ascii_digit() || c == '.' || c == '/') {
            out.push(n(&m, 1));
        }
        at = whole.end().max(at + 1);
        while at < name.len() && !name.is_char_boundary(at) {
            at += 1;
        }
    }
    out
}

/// `round(n, places)`: None for a missing or non-finite number.
pub fn round(n: Option<f64>, places: i32) -> Option<f64> {
    let n = n.filter(|n| n.is_finite())?;
    let f = 10f64.powi(places);
    Some(js::round(n * f) / f)
}

fn truthy(n: Option<f64>) -> Option<f64> {
    n.filter(|n| *n != 0.0 && !n.is_nan())
}

pub fn price_per_gram(price: Option<f64>, grams: Option<f64>, product_type: &str) -> Option<f64> {
    let (price, grams) = (truthy(price)?, truthy(grams)?);
    if !by_weight(product_type) {
        return None;
    }
    round(Some(price / grams), 2)
}

pub fn price_per_100mg(price: Option<f64>, thc_mg: Option<f64>, product_type: &str) -> Option<f64> {
    let (price, mg) = (truthy(price)?, truthy(thc_mg)?);
    if !by_dose(product_type) {
        return None;
    }
    round(Some(price / mg * 100.0), 2)
}

/// True when two weights differ by more than 20%.
pub fn weights_conflict(a: f64, b: f64) -> bool {
    (a - b).abs() / a.max(b) > 0.2
}

/// How many pieces a name says the package holds: "10ct", "4pk", "20 pieces" (2 to 100), else None (`pieceCount`).
pub fn piece_count(name: &str) -> Option<f64> {
    // "5pk", "5 pack", and "5-Pack" (the hyphen since 2026-11-21: about 12,000 names).
    let m = js_re!(r"\b(\d+)\s*-?\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b", "i").captures(name)?;
    let n = js::number(&m[1]);
    (n > 1.0 && n <= 100.0).then_some(n)
}

/// The most one pre-roll weighs: the biggest joints and blunts sold run 2 to 5 g.
const MOST_A_PRE_ROLL_G: f64 = 5.0;

/// A pre-roll pack's listed size that can't be right: more than `MOST_A_PRE_ROLL_G` a pre-roll for the count in its
/// name. Stores' size fields (2026-11-20, about 160 in 10 states): "Papaya 2pk" at 21 g, "0.5g/2pk" at 28 g, "3pk
/// 1.875g" at 1,875 g; each topped the price-per-gram sort. Gives the size to use instead (the name's pack, or none,
/// so no price per gram) and a note saying why; None when the size is possible.
pub fn pre_roll_pack_size(product_type: &str, name: &str, weight_g: f64) -> Option<(Option<f64>, String)> {
    if !matches!(product_type, "Pre-rolls" | "Infused Pre-rolls") {
        return None;
    }
    let count = piece_count(name)?;
    if !(weight_g / count > MOST_A_PRE_ROLL_G) {
        return None;
    }
    let listed = js::num_text(weight_g);
    Some(match crate::products::pack_size(name) {
        Some(p) => (Some(p.total_g), format!("size listed as {listed} g; the name says {} × {} g", p.count, js::num_text(p.piece_g))),
        None => (None, format!("size listed as {listed} g, too much for {} pre-rolls", count as u32)),
    })
}

/// The first milligram amount in a name: "Gummies | 100mg | 10ct" -> 100 (`mgFromName`).
pub fn mg_from_name(name: &str) -> Option<f64> {
    static MG: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| js::re(&format!(r"{NUMBER}\s*mg\b"), "i"));
    let m = find_number(&MG, name)?;
    let n = n(&m, 1);
    (n > 0.0).then_some(n)
}

/// The THC in a whole edible or drink package, in mg (`packThcMg`). Weedmaps' `compliance_net_mg` on these is the
/// package's THC (what state limits count), not its weight; its THC number is one piece's. When the piece count times
/// the amount matches the name's total ("100mg | 10ct" with 10 mg), the amount was one piece's.
pub fn pack_thc_mg(compliance_mg: Option<f64>, thc_mg: Option<f64>, name: &str) -> Option<f64> {
    let base = truthy(compliance_mg.filter(|v| *v > 0.0)).or(truthy(thc_mg.filter(|v| *v > 0.0)))?;
    if let (Some(count), Some(total)) = (piece_count(name), mg_from_name(name))
        && !weights_conflict(base * count, total)
    {
        return round(Some(base * count), 3);
    }
    Some(base)
}

#[cfg(test)]
mod pack_thc {
    use super::*;

    #[test]
    fn a_package_of_pieces_counts_every_piece() {
        // Pal's, Bishop CA (Weedmaps, 2026-11): compliance mg, Weedmaps' THC, name.
        let name = "Eighth Brother | Sour Citrus | Gummies | 100mg | 10ct";
        assert_eq!(pack_thc_mg(Some(10.0), None, name), Some(100.0));
        let name = "Strawberry 20:1 CBD:THC Hybrid Enhanced Gummies | 200mg | 10ct | 20mg/ea";
        assert_eq!(pack_thc_mg(Some(10.0), Some(1.0), name), Some(10.0));
        let name = "NANO | Cran-Pomegranate Gummies | 100mg | 10ct | 10mg/ea";
        assert_eq!(pack_thc_mg(Some(100.0), Some(10.0), name), Some(100.0));
        assert_eq!(pack_thc_mg(None, Some(10.0), name), Some(100.0));
        assert_eq!(pack_thc_mg(None, Some(5.0), "KANHA | Tranquility SLEEP | 1:1:1 | 50mg CBN/50mg CBD/50mg THC"), Some(5.0));
        assert_eq!(pack_thc_mg(None, None, name), None);
        assert_eq!(piece_count("Midnight Berries 15mg 4pk Seltzers"), Some(4.0));
        assert_eq!(piece_count("Bubble Hash Infused .5g 5-PK"), Some(5.0));
        assert_eq!(mg_from_name("Bar 1.5mg"), Some(1.5));
        assert_eq!(mg_from_name("Eighth Brother"), None);
    }

    #[test]
    fn a_pre_roll_pack_too_heavy_for_its_count() {
        // Aura of Rhode Island (Dutchie, 2026-11-20): a "21g" size option on a two-pack.
        assert_eq!(pre_roll_pack_size("Pre-rolls", "Preroll Pack | Papaya 2pk | Vibez", 21.0), Some((None, "size listed as 21 g, too much for 2 pre-rolls".into())));
        // The name has the pack: its size.
        let (w, note) = pre_roll_pack_size("Pre-rolls", "Maui Skunk Cookies 0.5g/2pk Pre-Roll", 28.0).unwrap();
        assert_eq!((w, note.as_str()), (Some(1.0), "size listed as 28 g; the name says 2 × 0.5 g"));
        assert_eq!(pre_roll_pack_size("Infused Pre-rolls", "Cali Blaze Infused Joints 3pk 1.875g - Tropical Smoothie (H)", 1875.0).unwrap().0, Some(1.875));
        // Possible sizes, other types and names with no count are left alone.
        assert_eq!(pre_roll_pack_size("Pre-rolls", "Mini Joints 10pk", 5.0), None);
        assert_eq!(pre_roll_pack_size("Pre-rolls", "Big Blunt 2pk", 8.0), None);
        assert_eq!(pre_roll_pack_size("Flower", "Shake 2pk", 28.0), None);
        assert_eq!(pre_roll_pack_size("Pre-rolls", "Jar of joints", 28.0), None);
    }
}

#[cfg(test)]
mod unit_prices {
    #[test]
    fn a_price_per_unit_is_not_the_size() {
        assert_eq!(super::weight_from_name("Oklafornia | $40 oz | Boss Cake"), None);
        assert_eq!(super::weight_from_name("Flower/Shake ($15/Oz)"), None);
        assert_eq!(super::weight_from_name("$5/g Pre-roll 1g"), Some(1.0));
        assert_eq!(super::weight_from_name("Boss Cake 1oz $40"), Some(28.0));
        assert_eq!(super::weight_from_name("Gelato 3.5g"), Some(3.5));
        assert_eq!(super::weight_from_name("Juicy J - Blue Haze 1 1/4 Cone (Terp Infused)"), None);
        assert_eq!(super::weight_from_name("RAW Cone 1 1/4 6pk"), None);
        assert_eq!(super::weight_from_name("Cones Pre-roll 1g"), Some(1.0));
        assert_eq!(super::weight_from_name("Canna Whoop A$$ 3.5g 7pk .5g Prerolls - Dragon Fire Farms"), Some(3.5));
        assert_eq!(super::weight_from_name("Oklafornia | $40 oz"), None);
        assert_eq!(super::weight_from_name("Shake ($15/Oz) 28g"), Some(28.0));
        assert_eq!(super::weight_from_name("$5 per g Pre-roll 1g"), Some(1.0));
        for cones in ["Zig-Zag - Unbleached Pre-rolled Cones 1-1/4\" Size - 2 P", "RAW Cone Ethereal 1 1/4th | 6ct", "Element Cones - 6pk - 1 1/4", "King Size 1 1/2 Papers"] {
            assert_eq!(super::weight_from_name(cones), None, "{cones}");
        }
        assert_eq!(super::weight_from_name("Purple Punch 1/4 oz"), Some(7.0));
    }

    #[test]
    fn every_size_in_a_name() {
        assert_eq!(super::sizes_in_name("Grow Sciences | 5-Pack x 0.7g (3.5g) Live Resin Rolls"), vec![0.7, 3.5]);
        assert_eq!(super::sizes_in_name("Sativa Blend Pre-Roll Pack 3.5g (0.35g ea | 10-Pack)"), vec![3.5, 0.35]);
        assert_eq!(super::sizes_in_name("Blue Dream"), Vec::<f64>::new());
        assert_eq!(super::sizes_in_name("Café Racer .5g × 2"), vec![0.5]);
    }

    #[test]
    fn brands_strains_and_half_ounces() {
        use super::weight_from_name as w;
        // The brand "10 G's" (2026-11-21).
        assert_eq!(w("Galactic: Concentrate | 10 G's | Terp Sugar | 1g"), Some(1.0));
        assert_eq!(w("all:hours 10G's Rosin Roll 41990"), None);
        assert_eq!(w("Verano Reserve 10 G's Live Resin 1g Cartridge"), Some(1.0));
        assert_eq!(w("Heartland Farms Packaged Shake - Citrus Gelato Cake - 28g's"), Some(28.0));
        assert_eq!(w("Shake 10g"), Some(10.0));
        assert_eq!(w("BB | Pre-Roll | 41 G's 1g"), Some(1.0));
        // Half an ounce.
        assert_eq!(w("Diamond OG Half Ounce"), Some(14.0));
        assert_eq!(w("MAUI WOWIE INFUSED READY TO ROLL - HALF OUNCE"), Some(14.0));
        assert_eq!(w("Smalls half an oz"), Some(14.0));
        assert_eq!(w("Prepack 1/2 Ounce"), Some(14.0));
        assert_eq!(w("Prepack OZ Chiquita Sunrise"), Some(28.0));
        assert_eq!(w("High Hill Moonbow SMALLS Ounce 27%"), Some(28.0));
        // A strain called OZ.
        assert_eq!(w("Buddies Live Resin Cartridge OZ Kush"), None);
        assert_eq!(w("GMO x OZ"), None);
        assert_eq!(w("OZ KUSH 28G"), Some(28.0));
        assert_eq!(w("OZ - 28PK PREROLL - GELONADE"), Some(28.0));
    }
}
