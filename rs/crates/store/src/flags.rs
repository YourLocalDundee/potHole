//! The data-problem flags worked out after a refresh (`flagPinsOutsideState` and `flagPrices` in `src/ingest/save.ts`).
//!
//! `flag_prices` gives each live price the same `auto_flags` the TypeScript's SQL does: prices far from the state median
//! for the same product type, subtype and size (over 3 times or under a sixth, with at least 5 prices to compare),
//! multipacks whose size is probably per piece, THC numbers that can't be right, stores whose flower THC bunches at
//! round numbers, and "sales" whose "was" price is above the regular price seen in the last 45 days. Every flag depends
//! only on prices in the same state, so a refresh recomputes the states it touched.

use crate::{Result, View, Writer};
use model::{ProductType, State, StrId, Time};
use std::collections::HashMap;

/// Flags stores whose address state doesn't contain their map pin.
pub fn flag_pins_outside_state(w: &mut Writer) -> Result<u32> {
    let mut n = 0;
    for st in State::all() {
        let Some(outline) = w.outline(st)? else { continue };
        for id in w.stores_in(st)? {
            let Some(s) = w.store(id)? else { continue };
            if !outline.contains(f64::from(s.lon_e6) / 1e6, f64::from(s.lat_e6) / 1e6) {
                w.add_flag(id, &format!("address says {st} but the map pin is outside {st}"))?;
                n += 1;
            }
        }
    }
    Ok(n)
}

/// One live price with what its flags read.
struct Row {
    key: Vec<u8>,
    tier: u8,
    store_id: u32,
    product_type: String,
    sub: String,
    weight_g: Option<f64>,
    original_price: Option<f64>,
    on_sale: Option<bool>,
    price_per_g: Option<f64>,
    price_per_100mg: Option<f64>,
    thc: Option<f64>,
    thc_unit: Option<&'static str>,
    cbd: Option<f64>,
    cbd_unit: Option<&'static str>,
    infused: Option<bool>,
    pack: Option<i64>,
    piece_g: Option<f64>,
    /// The whole pack's size as the name gives it (`normalize::products::pack_size`).
    pack_total_g: Option<f64>,
    /// Every amount in grams the name gives.
    named_g: Vec<f64>,
    /// What the name says is in it, when that's one of the dear kinds (`premium_class`).
    class: Option<&'static str>,
    /// The name gives a dose in mg ("400 mg"): what edibles, drinks and topicals list.
    mg_in_name: bool,
    flags: Vec<StrId>,
}

/// Each product type's price per gram in a state, the median by size (sizes with 10 prices or more) and over all its
/// sizes (types with 30 or more), as the last flags run found them. Kept in `meta` per state, so a state's file is
/// built with the same numbers: `save::fix_sizes_with` lets a price decide between a name's size and a different
/// listed one with them.
#[derive(Debug, Default, Clone)]
pub struct SizeMedians {
    by_size: HashMap<(u8, u64), f64>,
    by_type: HashMap<u8, f64>,
}

fn grams_key(g: f64) -> u64 {
    (g * 1000.0).round().max(0.0) as u64
}

impl SizeMedians {
    fn meta_key(st: State) -> String {
        format!("size_medians:{}", st.usps())
    }

    /// The state's medians as last kept, or none.
    pub fn load(v: &impl View, st: State) -> Result<SizeMedians> {
        let mut out = SizeMedians::default();
        let Some(text) = v.meta_text(&Self::meta_key(st))? else { return Ok(out) };
        let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        for e in json["s"].as_array().into_iter().flatten() {
            if let (Some(t), Some(g), Some(m)) = (e[0].as_u64(), e[1].as_u64(), e[2].as_f64()) {
                out.by_size.insert((t as u8, g), m);
            }
        }
        for e in json["t"].as_array().into_iter().flatten() {
            if let (Some(t), Some(m)) = (e[0].as_u64(), e[1].as_f64()) {
                out.by_type.insert(t as u8, m);
            }
        }
        Ok(out)
    }

    fn save(&self, w: &mut Writer, st: State) -> Result<()> {
        let mut s: Vec<_> = self.by_size.iter().map(|((t, g), m)| serde_json::json!([t, g, m])).collect();
        s.sort_by_key(|v| (v[0].as_u64(), v[1].as_u64()));
        let mut t: Vec<_> = self.by_type.iter().map(|(t, m)| serde_json::json!([t, m])).collect();
        t.sort_by_key(|v| v[0].as_u64());
        w.put_meta_text(&Self::meta_key(st), &serde_json::json!({ "s": s, "t": t }).to_string())
    }

    /// The median price per gram for this type at this size, else over all its sizes.
    pub fn get(&self, ty: ProductType, g: f64) -> Option<f64> {
        self.by_size.get(&(ty.code(), grams_key(g))).or_else(|| self.by_type.get(&ty.code())).copied().filter(|m| *m > 0.0)
    }

    /// For tests: (type, size, median) and (type, median).
    pub fn from_pairs(sizes: &[(ProductType, f64, f64)], types: &[(ProductType, f64)]) -> SizeMedians {
        SizeMedians {
            by_size: sizes.iter().map(|(t, g, m)| ((t.code(), grams_key(*g)), *m)).collect(),
            by_type: types.iter().map(|(t, m)| (t.code(), *m)).collect(),
        }
    }
}

/// The dear kinds of extract a name gives, which sell at several times distillate's price per gram: solventless
/// (rosin, ice water and bubble hash, hash holes, Persy) and live resin (with sauce and liquid diamonds).
fn premium_class(name: &str) -> Option<&'static str> {
    static ROSIN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:rosin|solventless|ice\s*water|bubble\s*hash|hash\s*holes?|persy|full\s*melt|temple\s*ball)\b").expect("rosin")
    });
    static RESIN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:live\s*resin|cured\s*resin|liquid\s*diamonds?|live\s*sauce|lrd|lr)\b").expect("resin")
    });
    if ROSIN.is_match(name) {
        Some("live rosin")
    } else if RESIN.is_match(name) {
        Some("live resin")
    } else {
        None
    }
}

/// Each group's count and median.
fn stats<K: std::hash::Hash + Eq>(m: HashMap<K, Vec<f64>>) -> HashMap<K, (usize, f64)> {
    m.into_iter().map(|(k, mut v)| (k, (v.len(), median(&mut v)))).collect()
}

/// `percentile_cont(0.5)`: the middle value, or the mean of the two middle ones.
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { v[n / 2 - 1] + (v[n / 2] - v[n / 2 - 1]) * 0.5 }
}

pub use normalize::pg::{pg_float8, pg_round};

/// The first `\m([0-9]+) ?(?:pk|pack|ct|count)\M` in a name (case-insensitive), as Postgres's `substring` finds it.
fn pack_in(name: &str) -> Option<i64> {
    // Plain (Unicode) regexes, not JavaScript's: Postgres's \m and \M count letters of every script as word characters.
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\b{start}([0-9]+) ?(?:pk|pack|ct|count)\b{end}").unwrap());
    let m = RE.captures(name)?;
    Some(m[1].parse::<i64>().unwrap_or(i64::MAX))
}

/// The first `([0-9]*\.?[0-9]+) ?g\M` in a name (case-insensitive).
fn piece_in(name: &str) -> Option<f64> {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)([0-9]*\.?[0-9]+) ?g\b{end}").unwrap());
    let m = RE.captures(name)?;
    m[1].parse().ok()
}

/// A dose in mg in a name: "400 mg", "250mg:100mg".
fn mg_in(name: &str) -> bool {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)[0-9]\s*mg\b").unwrap());
    RE.is_match(name)
}

/// Under 10 cents a gram nothing sold by weight is real (Colorado trim goes down to about 20 cents, Washington's CBD
/// shake 37): the size or the price is wrong ("Moonrocks" as 454 g for $12 in Michigan, "1.875g" joints as 1,875 g in
/// Denver). Sizes too rare for the state median check need this.
fn too_cheap(product_type: &str, price_per_g: Option<f64>) -> Option<String> {
    let ppg = price_per_g.filter(|p| *p > 0.0 && *p < 0.1)?;
    normalize::weights::by_weight(product_type)
        .then(|| format!("price per gram ${} is too low to be real, so the size or the price is probably wrong", pg_round(ppg, 2)))
}

/// Over an ounce, a size sold by weight is unusual except for flower (quarter pounds are sold in Oklahoma); with a
/// dose in mg in the name it's an edible or a topical filed under a weight type ("CBD Infused Beef Wraps 400 mg" as
/// 272 g), whose price per gram would top every cheapest-per-gram list.
fn odd_size(product_type: &str, weight_g: Option<f64>, mg_in_name: bool) -> Option<String> {
    let w = weight_g.filter(|w| *w > 28.5)?;
    let by_weight = normalize::weights::by_weight(product_type);
    if !by_weight || (product_type == "Flower" && !mg_in_name) {
        return None;
    }
    Some(if mg_in_name {
        format!("{} g with a dose in mg in the name: probably not {product_type}, so price per gram may be wrong", pg_float8(w))
    } else {
        format!("{} g is over an ounce, unusual for {product_type}, so price per gram may be wrong", pg_float8(w))
    })
}

/// A price per gram far from the state's median for its whole product type, whatever the size. The check by size
/// above needs five prices of the same size, and misses two kinds of wrong size (every state's file, 2026-11-21):
/// - a size almost nothing else has, which has no median of its own: a "[1G]" joint a store listed at 9 g ($0.56 a
///   gram) and a pre-roll at 14.5 g for $2.99 topped their cheapest-per-gram lists. Of 8,007 such prices, the 512
///   under a sixth of their type's median and the 839 over six times it were nearly all wrong sizes;
/// - a wrong size many share, which is its own "usual": Weedmaps' "0.001 g" on 1,549 vape pens, at $25,000 a gram.
///   Over ten times the type's median it's flagged whatever the size; under a tenth too, except flower, where an
///   ounce of shake really does sell at a tenth of an eighth's price per gram.
///
/// `same_size` is how many prices share this one's size; `(n, median)` the whole type's.
fn far_from_type(product_type: &str, weight_g: Option<f64>, price_per_g: Option<f64>, same_size: usize, of_type: Option<(usize, f64)>) -> Option<String> {
    let (ppg, w) = (price_per_g.filter(|p| *p > 0.0)?, weight_g?);
    let (n, med) = of_type.filter(|(n, med)| *n >= 20 && *med > 0.0)?;
    let _ = n;
    let ratio = ppg / med;
    let rare = same_size < 5;
    let what = format!("the state median (${}) for {product_type} of any size", pg_round(med, 2));
    let size = if rare { format!(", and {} g is a size little else has", pg_float8(w)) } else { String::new() };
    if ratio > 10.0 || (rare && ratio > 6.0) {
        return Some(format!("price per gram is {}× {what}{size}", pg_round(ratio, 1)));
    }
    if rare && ratio < 1.0 / 6.0 {
        return Some(format!("price per gram is under a sixth of {what}{size}"));
    }
    if ratio < 0.1 && product_type != "Flower" {
        return Some(format!("price per gram is under a tenth of {what}"));
    }
    None
}

/// A size over an ounce the name or the item itself accounts for, so `odd_size` has nothing to say (1,700 of its
/// flags on 2026-11-21): the name states it, or its pack's total ("30 Pack - 30x1g Pre-roll", "50-PACK" of 1 g
/// joints at 50 g), or the item has a size of an ounce or less at about the same price per gram, so this one is a
/// quantity price ("Single 1g Pre-roll" also sold as 84 g at $2.04 a gram).
fn size_explained(r: &Row, sizes: &[(f64, f64)]) -> bool {
    let Some(w) = r.weight_g else { return false };
    let near = |g: f64| (g - w).abs() <= 0.03 * w.max(g);
    if r.named_g.iter().any(|g| near(*g)) || r.pack_total_g.is_some_and(near) {
        return true;
    }
    if let Some(count) = r.pack.filter(|c| *c > 1) {
        let each = r.piece_g.unwrap_or(1.0);
        if near(count as f64 * each) || near(count as f64) {
            return true;
        }
    }
    let Some(ppg) = r.price_per_g else { return false };
    sizes.iter().any(|(g, p)| *g <= 28.5 && *g < w && *p > 0.0 && ppg / p >= 1.0 / 3.0 && ppg / p <= 3.0)
}

/// Works out the auto flags of every live price in these states, and writes the ones that changed. Returns how many.
pub fn flag_prices(w: &mut Writer, states: &[State], now: Time) -> Result<usize> {
    let mut changed = 0;
    for &st in states {
        changed += flag_state(w, st, now, None)?;
    }
    Ok(changed)
}

/// What a check of the flags against the stored ones found: prices checked, prices whose flags differ, and a few of them.
#[derive(Debug, Default)]
pub struct FlagCheck {
    pub prices: usize,
    pub differ: usize,
    pub examples: Vec<(String, Vec<String>, Vec<String>)>,
}

/// Works out a state's flags as of `now` and compares them with the stored ones, writing nothing.
pub fn check_flags(w: &mut Writer, st: State, now: Time) -> Result<FlagCheck> {
    let mut check = FlagCheck::default();
    flag_state(w, st, now, Some(&mut check))?;
    Ok(check)
}

fn flag_state(w: &mut Writer, st: State, now: Time, mut check: Option<&mut FlagCheck>) -> Result<usize> {
    // POTHOLE_FLAG_TIMES=1 prints where the time went (seconds): reading the items, their names, what the names say,
    // their prices, the medians, the prices' history, and the rest.
    let started = std::time::Instant::now();
    let mut spent = [0.0f64; 6];
    let since_t = |t: std::time::Instant| t.elapsed().as_secs_f64();
    // The state's live prices.
    let mut rows: Vec<Row> = Vec::new();
    // The medians the state's file is built with, for the same sizes (`SizeMedians`).
    let medians = SizeMedians::load(w, st)?;
    let mut source_texts: HashMap<StrId, String> = HashMap::new();
    for store_id in w.stores_in(st)? {
        let at = std::time::Instant::now();
        let items = w.items_of(store_id)?;
        spent[0] += since_t(at);
        for (key, it) in items {
            if it.removed_at.is_some() {
                continue;
            }
            let at = std::time::Instant::now();
            let name = w.text(it.name)?.unwrap_or_default();
            spent[1] += since_t(at);
            let at = std::time::Instant::now();
            // The type and dose the app shows (packing's type fix; an edible's dose from its name first, as the
            // search does), so a "1000mg" pack the source calls 100 mg is checked at 1000 mg.
            let ty = crate::packing::type_of(it.product_type, &name);
            let product_type = ty.map_or(String::new(), |p| p.text().to_owned());
            let name_mg = ty.filter(|t| t.by_dose()).and_then(|_| normalize::dose::package_mg(&name)).filter(|m| *m > 0.0);
            let (pack, piece_g) = (pack_in(&name), piece_in(&name));
            let pack_total_g = normalize::products::pack_size(&name).map(|p| p.total_g);
            let named_g = normalize::weights::sizes_in_name(&name);
            let class = premium_class(&name);
            let mg_in_name = mg_in(&name);
            spent[2] += since_t(at);
            let at = std::time::Instant::now();
            let sub = w.opt_text(it.subtype)?.unwrap_or_default();
            spent[1] += since_t(at);
            let at = std::time::Instant::now();
            let mut prices = w.prices_of(&key)?;
            // The sizes the state's file shows: names read as today and impossible sizes put right, as packing does
            // (`save::name_size_now`, `save::fix_sizes`). A menu that comes back the same isn't saved again, so a
            // stored size can stay behind a fix for weeks; checked as stored, a "1G" pen Weedmaps lists at 0.001 g
            // would be flagged for a price per gram the file no longer shows.
            prices.sort_by_key(|p| p.tier);
            crate::save::drop_repeated_sizes(&mut prices);
            let by_weight_type = ty.map_or("", |t| t.text());
            let mut sources: Vec<(u8, Option<String>, Option<String>)> = Vec::with_capacity(prices.len());
            for p in prices.iter_mut() {
                let mut source = match p.weight_source {
                    Some(id) => match source_texts.get(&id) {
                        Some(t) => Some(t.clone()),
                        None => {
                            let t = w.text(id)?.unwrap_or_default();
                            source_texts.insert(id, t.clone());
                            Some(t)
                        }
                    },
                    None => None,
                };
                if let Some(ws) = &source
                    && let Some((size, now)) = crate::save::name_size_now(ws, &name, p.price, p.weight_g)
                {
                    p.weight_g = size;
                    p.price_per_g = normalize::weights::price_per_gram(Some(p.price), size, by_weight_type);
                    source = (!now.is_empty()).then_some(now);
                }
                let label = match p.label {
                    Some(id) => match source_texts.get(&id) {
                        Some(t) => Some(t.clone()),
                        None => {
                            let t = w.text(id)?.unwrap_or_default();
                            source_texts.insert(id, t.clone());
                            Some(t)
                        }
                    },
                    None => None,
                };
                sources.push((p.tier, source, label));
            }
            crate::save::fix_sizes_with(ty, &name, &mut prices, Some(&medians), |p| {
                sources.iter().find(|(tier, ..)| *tier == p.tier).map_or((None, None), |(_, s, l)| (s.clone(), l.clone()))
            });
            spent[3] += since_t(at);
            for p in prices {
                rows.push(Row {
                    key: key.clone(),
                    tier: p.tier,
                    store_id,
                    product_type: product_type.clone(),
                    sub: sub.clone(),
                    weight_g: p.weight_g,
                    original_price: p.original_price,
                    on_sale: p.on_sale,
                    price_per_g: p.price_per_g,
                    price_per_100mg: name_mg.map(|mg| (p.price / mg * 100.0 * 100.0).round() / 100.0).or(p.price_per_100mg_thc),
                    thc: it.thc.map(|t| t.value),
                    thc_unit: it.thc.and_then(|t| t.unit).map(|u| u.text()),
                    cbd: it.cbd.map(|c| c.value),
                    cbd_unit: it.cbd.and_then(|c| c.unit).map(|u| u.text()),
                    infused: it.infused,
                    pack,
                    piece_g,
                    pack_total_g,
                    named_g: named_g.clone(),
                    class,
                    mg_in_name,
                    flags: p.auto_flags.clone(),
                });
            }
        }
    }
    // Medians per type, subtype and size; per type and size; per type and subtype for doses.
    let medians_at = std::time::Instant::now();
    let key_w = |w: Option<f64>| w.map(f64::to_bits);
    let mut fine: HashMap<(String, String, Option<u64>), Vec<f64>> = HashMap::new();
    let mut coarse: HashMap<(String, Option<u64>), Vec<f64>> = HashMap::new();
    let mut dose: HashMap<(String, String), Vec<f64>> = HashMap::new();
    // Every price per gram of a type sold by weight, whatever its size (`far_from_type`).
    let mut typed: HashMap<String, Vec<f64>> = HashMap::new();
    // By what's in it and size: a live rosin pod is compared with live rosin pods, not with every pod (a look at every
    // state's flags, 2026-11-21: 12,000 of the "3 times the state median" were rosin, Persy and hash holes at their
    // usual prices, measured against distillate). The sources' form field says pod or cartridge, not what's inside.
    let mut by_form: HashMap<(String, &'static str, Option<u64>), Vec<f64>> = HashMap::new();
    for r in &rows {
        if let Some(ppg) = r.price_per_g {
            fine.entry((r.product_type.clone(), r.sub.clone(), key_w(r.weight_g))).or_default().push(ppg);
            coarse.entry((r.product_type.clone(), key_w(r.weight_g))).or_default().push(ppg);
            if normalize::weights::by_weight(&r.product_type) {
                typed.entry(r.product_type.clone()).or_default().push(ppg);
            }
            if let Some(c) = r.class {
                by_form.entry((r.product_type.clone(), c, key_w(r.weight_g))).or_default().push(ppg);
            }
        }
        if let Some(pp) = r.price_per_100mg {
            dose.entry((r.product_type.clone(), r.sub.clone())).or_default().push(pp);
        }
    }
    let (fine, coarse, dose, typed, by_form) = (stats(fine), stats(coarse), stats(dose), stats(typed), stats(by_form));
    // The medians kept for `save::fix_sizes_with`, from these prices.
    if check.is_none() {
        let mut kept = SizeMedians::default();
        for ((t, wk), (n, m)) in &coarse {
            if let (Some(ty), Some(wb)) = (ProductType::ALL.iter().find(|p| p.text() == t), wk)
                && *n >= 10
                && ty.by_weight()
            {
                kept.by_size.insert((ty.code(), grams_key(f64::from_bits(*wb))), *m);
            }
        }
        for (t, (n, m)) in &typed {
            if let Some(ty) = ProductType::ALL.iter().find(|p| p.text() == t)
                && *n >= 30
            {
                kept.by_type.insert(ty.code(), *m);
            }
        }
        kept.save(w, st)?;
    }
    // Each item's sizes and prices per gram, for telling a quantity price ("84 g" of 1 g joints at $2 a gram) from a
    // wrong size (`odd_size`).
    let mut item_sizes: HashMap<&[u8], Vec<(f64, f64)>> = HashMap::new();
    for r in &rows {
        if let (Some(wg), Some(ppg)) = (r.weight_g, r.price_per_g) {
            item_sizes.entry(r.key.as_slice()).or_default().push((wg, ppg));
        }
    }
    // Stores where at least 10 flower items list THC and 60% or more sit exactly on 20, 25 or 30%.
    let mut flower: HashMap<u32, (std::collections::HashSet<Vec<u8>>, std::collections::HashSet<Vec<u8>>)> = HashMap::new();
    for r in rows.iter().filter(|r| r.product_type == "Flower" && r.thc_unit == Some("%") && r.thc.is_some_and(|t| t > 0.0)) {
        let e = flower.entry(r.store_id).or_default();
        e.0.insert(r.key.clone());
        if matches!(r.thc, Some(t) if t == 20.0 || t == 25.0 || t == 30.0) {
            e.1.insert(r.key.clone());
        }
    }
    let bunched: std::collections::HashSet<u32> = flower
        .into_iter()
        .filter(|(_, (all, round))| all.len() >= 10 && round.len() as f64 >= 0.6 * all.len() as f64)
        .map(|(s, _)| s)
        .collect();
    spent[4] = since_t(medians_at);
    let since = now.0 - 45 * 86_400_000;
    let mut out = 0;
    for r in &rows {
        let mut f: Vec<String> = Vec::new();
        let wk = key_w(r.weight_g);
        let fine_s = fine.get(&(r.product_type.clone(), r.sub.clone(), wk)).filter(|_| r.price_per_g.is_some());
        let coarse_s = coarse.get(&(r.product_type.clone(), wk)).filter(|_| r.price_per_g.is_some());
        let form_s = r.class.and_then(|c| by_form.get(&(r.product_type.clone(), c, wk))).filter(|_| r.price_per_g.is_some());
        // Compare with the same form when there are enough of them, else the same subtype, else the whole type.
        let (n, med, sub) = match (form_s, fine_s) {
            (Some(&(n, m)), _) if n >= 5 => (Some(n), Some(m), r.class.unwrap_or("")),
            (_, Some(&(n, m))) if n >= 5 => (Some(n), Some(m), r.sub.as_str()),
            _ => (coarse_s.map(|c| c.0), coarse_s.map(|c| c.1), ""),
        };
        let size = |r: &Row| {
            let label = if sub != r.product_type && !sub.is_empty() { format!(" ({sub})") } else { String::new() };
            format!("{} g {}{label}", r.weight_g.map_or(String::new(), pg_float8), r.product_type)
        };
        // A $0 median (placeholder prices) gives no ratio to compare with.
        if let (Some(n), Some(med), Some(ppg)) = (n, med, r.price_per_g)
            && n >= 5
            && med > 0.0
        {
            if ppg > 3.0 * med {
                f.push(format!("price per gram is {}× the state median (${}) for {}", pg_round(ppg / med, 1), pg_round(med, 2), size(r)));
            }
            // Cheap side loosened (Joseph, 2026-10-18: "I want to be able to see my $2.95 carts"): only under a sixth.
            if ppg < med / 6.0 {
                f.push(format!("price per gram is under a sixth of the state median (${}) for {}", pg_round(med, 2), size(r)));
            }
        }
        // Not already far from its own size's median: far from its whole type's?
        if f.is_empty()
            && let Some(far) = far_from_type(&r.product_type, r.weight_g, r.price_per_g, coarse_s.map_or(0, |c| c.0), typed.get(&r.product_type).copied())
        {
            f.push(far);
        }
        if let (Some(pack), Some(piece), Some(wg)) = (r.pack, r.piece_g, r.weight_g)
            && pack > 1
            && piece <= 2.0
            && (wg - piece).abs() < 0.01
            // The first size in the name can be the pack's own ("5 Pack 1.75g | 0.35g ea", "2pk 1.8g"): then the
            // size listed is the whole pack, not a piece (7,400 such flags on 2026-11-21).
            && !r.pack_total_g.is_some_and(|t| (t - wg).abs() < 0.01)
        {
            f.push(format!("name says {pack}-pack but the size listed looks like one piece, so price per gram may be wrong"));
        }
        if let (Some(&(n, med)), Some(pp)) = (dose.get(&(r.product_type.clone(), r.sub.clone())), r.price_per_100mg)
            && n >= 5
            && med > 0.0
        {
            if pp > 3.0 * med {
                f.push(format!("price per 100 mg THC is {}× the state median (${})", pg_round(pp / med, 1), pg_round(med, 2)));
            }
            if pp < med / 6.0 {
                f.push(format!("price per 100 mg THC is under a sixth of the state median (${})", pg_round(med, 2)));
            }
        }
        if let Some(odd) = odd_size(&r.product_type, r.weight_g, r.mg_in_name)
            && !size_explained(r, item_sizes.get(r.key.as_slice()).map_or(&[][..], Vec::as_slice))
        {
            f.push(odd);
        }
        if let Some(low) = too_cheap(&r.product_type, r.price_per_g) {
            f.push(low);
        }
        let pct = r.thc_unit == Some("%");
        let flower = r.product_type == ProductType::Flower.text();
        if pct && r.thc.is_some_and(|t| t > 100.0) {
            f.push("THC listed over 100%".into());
        }
        if flower && r.infused != Some(true) && pct && r.thc.is_some_and(|t| t > 35.0 && t <= 100.0) {
            f.push("THC over 35% is not realistic for flower that isn't infused".into());
        }
        // NOT (cbd_unit = '%' AND cbd >= 1) in SQL's three-valued logic: true only when that is false, not unknown.
        let unit_pct = r.cbd_unit.map(|u| u == "%");
        let cbd_ge1 = r.cbd.map(|c| c >= 1.0);
        let has_cbd = match (unit_pct, cbd_ge1) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        };
        if flower && pct && r.thc.is_some_and(|t| t > 0.0 && t < 5.0) && has_cbd == Some(false) {
            f.push("THC under 5% for flower, with no CBD listed".into());
        }
        if bunched.contains(&r.store_id) && flower && matches!(r.thc, Some(t) if t == 20.0 || t == 25.0 || t == 30.0) {
            f.push("most flower THC at this store is exactly 20, 25 or 30%, so this number may be a placeholder".into());
        }
        // The lowest regular (not on sale) price seen in the 45 days before now.
        if r.on_sale == Some(true)
            && let Some(orig) = r.original_price
        {
            let at = std::time::Instant::now();
            let history = w.history_of(&r.key, r.tier)?;
            spent[5] += since_t(at);
            let min_regular = history
                .iter()
                .filter(|h| h.on_sale != Some(true) && h.observed_at.0 >= since)
                .map(|h| h.price)
                .reduce(f64::min);
            if let Some(m) = min_regular
                && orig > m * 1.02
            {
                f.push(format!(
                    "the \"was\" price (${}) is above the regular price seen in the last 45 days (${})",
                    pg_round(orig, 2), pg_round(m, 2)
                ));
            }
        }
        if let Some(c) = check.as_deref_mut() {
            c.prices += 1;
            let stored: Vec<String> = r.flags.iter().map(|id| w.text(*id).ok().flatten().unwrap_or_default()).collect();
            if stored != f {
                c.differ += 1;
                if c.examples.len() < 12 {
                    let at = crate::item_key_parts(&r.key).map_or(String::new(), |(s, src, id)| format!("store {s} {src} {id} tier {}", r.tier));
                    c.examples.push((at, stored, f));
                }
            }
            continue;
        }
        let mut ids = Vec::with_capacity(f.len());
        for text in &f {
            ids.push(w.string(text)?);
        }
        if ids != r.flags
            && let Some(mut p) = w.prices_of(&r.key)?.into_iter().find(|p| p.tier == r.tier)
        {
            p.auto_flags = ids;
            w.put_price(&r.key, &p)?;
            out += 1;
        }
    }
    if std::env::var_os("POTHOLE_FLAG_TIMES").is_some() {
        let all = since_t(started);
        eprintln!(
            "flags {st}: {all:.1} s for {} prices: items {:.1}, names {:.1}, what the names say {:.1}, prices {:.1}, medians {:.1}, history {:.1}, the rest {:.1}",
            rows.len(), spent[0], spent[1], spent[2], spent[3], spent[4], spent[5], all - spent.iter().sum::<f64>()
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_numbers_as_text() {
        assert_eq!(pg_round(3.25, 1), "3.3");
        assert_eq!(pg_round(3.0, 1), "3.0");
        assert_eq!(pg_round(50.0, 2), "50.00");
        // As numeric, 12.004999999999999 is 12.0050000000000 (15 significant digits), which rounds up.
        assert_eq!(pg_round(12.004999999999999, 2), "12.01");
        assert_eq!(pg_round(12.004, 2), "12.00");
        // 2.675 is 2.67499999999999982236431605997495353221893310546875 as a float8, but 15 digits make it 2.675.
        assert_eq!(pg_round(2.675, 2), "2.68");
        assert_eq!(pg_round(0.05, 1), "0.1");
        assert_eq!(pg_round(99.96, 1), "100.0");
        assert_eq!(pg_round(f64::INFINITY, 1), "Infinity");
        assert_eq!(pg_round(f64::NAN, 2), "NaN");
        assert_eq!(pg_float8(3.5), "3.5");
        assert_eq!(pg_float8(28.0), "28");
        assert_eq!(pg_float8(0.875), "0.875");
        assert_eq!(pg_float8(0.00001), "1e-05");
    }

    #[test]
    fn packs_and_pieces() {
        assert_eq!(pack_in("Joints 5pk 0.5g"), Some(5));
        assert_eq!(pack_in("Joints 5 Pack"), Some(5));
        assert_eq!(pack_in("Joints5pk"), None);
        assert_eq!(piece_in("Joints 5pk 0.5g"), Some(0.5));
        assert_eq!(piece_in("Joints 5pk .7 G"), Some(0.7));
        assert_eq!(median(&mut [3.0, 1.0, 2.0, 10.0]), 2.5);
    }
}

#[cfg(test)]
mod odd_sizes {
    use super::{odd_size, too_cheap};


    #[test]
    fn misfiled_by_size() {
        assert!(odd_size("Flower", Some(272.0), true).is_some());
        assert!(odd_size("Flower", Some(112.0), false).is_none());
        assert!(odd_size("Concentrates", Some(56.0), false).is_some());
        assert!(odd_size("Vape Pens", Some(1.0), true).is_none());
        assert!(odd_size("Edibles", Some(272.0), true).is_none());
        assert!(odd_size("Flower", Some(28.0), true).is_none());
    }

    #[test]
    fn far_from_the_whole_type() {
        use super::far_from_type as far;
        let oregon = Some((5000, 8.0));
        // DiamondTREE West, Bend OR (2026-11-20): "Cascade Crisp Hybrid Infused Preroll [1G]" listed at 9 g for $5.
        let note = far("Infused Pre-rolls", Some(9.0), Some(0.56), 2, oregon).unwrap();
        assert_eq!(note, "price per gram is under a sixth of the state median ($8.00) for Infused Pre-rolls of any size, and 9 g is a size little else has");
        // Sam's Exotics, Battle Creek MI: "Cali Blaze | Studio 54 | Pre-Roll" at 14.5 g for $2.99.
        assert!(far("Pre-rolls", Some(14.5), Some(0.21), 1, Some((9000, 4.0))).is_some());
        // A rare size at a usual price, and a usual size a little off, are left alone.
        assert_eq!(far("Infused Pre-rolls", Some(1.08), Some(6.18), 3, oregon), None);
        assert_eq!(far("Infused Pre-rolls", Some(1.0), Some(1.5), 4000, oregon), None);
        assert_eq!(far("Infused Pre-rolls", Some(0.5), Some(60.0), 900, oregon), None);
        // A wrong size many share: Weedmaps' 0.001 g on a $25 cartridge.
        assert!(far("Vape Pens", Some(0.001), Some(25_000.0), 1549, Some((90_000, 25.0))).unwrap().starts_with("price per gram is 1000.0× the state median ($25.00) for Vape Pens of any size"));
        assert!(far("Vape Pens", Some(28.0), Some(1.07), 133, Some((90_000, 25.0))).unwrap().starts_with("price per gram is under a tenth"));
        // An ounce of shake at a tenth of flower's usual price per gram is real; a size nothing else has isn't spared.
        assert_eq!(far("Flower", Some(28.0), Some(0.36), 20_000, Some((60_000, 4.0))), None);
        assert!(far("Flower", Some(9744.0), Some(0.01), 1, Some((60_000, 4.0))).is_some());
        // Too few prices of the type to say.
        assert_eq!(far("Pre-rolls", Some(14.5), Some(0.21), 1, Some((12, 4.0))), None);
        assert_eq!(far("Pre-rolls", Some(14.5), None, 1, oregon), None);
    }

    #[test]
    fn too_cheap_per_gram() {
        assert!(too_cheap("Flower", Some(0.03)).is_some());
        assert!(too_cheap("Concentrates", Some(0.09)).is_some());
        assert!(too_cheap("Flower", Some(0.2)).is_none());
        assert!(too_cheap("Edibles", Some(0.1)).is_none());
        assert!(too_cheap("Flower", None).is_none());
    }
}
