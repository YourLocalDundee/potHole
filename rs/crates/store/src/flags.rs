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
    flags: Vec<StrId>,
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

/// `round(x::numeric, places)` as text: a float8 becomes numeric at 15 significant digits, then rounds half away from
/// zero, and the text keeps exactly `places` decimals.
pub fn pg_round(x: f64, places: usize) -> String {
    // The float8-to-numeric step: 15 significant digits.
    let s = format!("{:.*e}", 14, x);
    let (mantissa, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let negative = mantissa.starts_with('-');
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    // The number as integer digits times 10^(exp - 14); keep `places` decimals, rounding half away from zero.
    let shift = exp - 14 + places as i32;
    let mut int: Vec<u8> = digits.clone();
    let mut round_up = false;
    if shift < 0 {
        let cut = (-shift) as usize;
        if cut > int.len() {
            int = vec![0];
        } else {
            round_up = int[int.len() - cut] >= 5;
            int.truncate(int.len() - cut);
            if int.is_empty() {
                int.push(0);
            }
        }
    } else {
        int.extend(std::iter::repeat_n(0, shift as usize));
    }
    if round_up {
        let mut i = int.len();
        loop {
            if i == 0 {
                int.insert(0, 1);
                break;
            }
            i -= 1;
            if int[i] == 9 {
                int[i] = 0;
            } else {
                int[i] += 1;
                break;
            }
        }
    }
    while int.len() <= places {
        int.insert(0, 0);
    }
    let (whole, frac) = int.split_at(int.len() - places);
    let whole: String = whole.iter().map(|d| (d + b'0') as char).collect::<String>().trim_start_matches('0').to_owned();
    let whole = if whole.is_empty() { "0".to_owned() } else { whole };
    let frac: String = frac.iter().map(|d| (d + b'0') as char).collect();
    let zero = whole == "0" && frac.bytes().all(|b| b == b'0');
    let sign = if negative && !zero { "-" } else { "" };
    if places == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{frac}") }
}

/// `x::float8` as text: the shortest digits that read back the same, with an exponent below 1e-4 or from 1e15.
pub fn pg_float8(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let s = format!("{:e}", x);
    let (mantissa, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if !(-4..15).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exp.abs());
    }
    normalize::js::num_text(x)
}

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
    // The state's live prices.
    let mut rows: Vec<Row> = Vec::new();
    for store_id in w.stores_in(st)? {
        for (key, it) in w.items_of(store_id)? {
            if it.removed_at.is_some() {
                continue;
            }
            let name = w.text(it.name)?.unwrap_or_default();
            let product_type = it.product_type.map_or(String::new(), |p| p.text().to_owned());
            let sub = w.opt_text(it.subtype)?.unwrap_or_default();
            let (pack, piece_g) = (pack_in(&name), piece_in(&name));
            for p in w.prices_of(&key)? {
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
                    price_per_100mg: p.price_per_100mg_thc,
                    thc: it.thc.map(|t| t.value),
                    thc_unit: it.thc.and_then(|t| t.unit).map(|u| u.text()),
                    cbd: it.cbd.map(|c| c.value),
                    cbd_unit: it.cbd.and_then(|c| c.unit).map(|u| u.text()),
                    infused: it.infused,
                    pack,
                    piece_g,
                    flags: p.auto_flags.clone(),
                });
            }
        }
    }
    // Medians per type, subtype and size; per type and size; per type and subtype for doses.
    let key_w = |w: Option<f64>| w.map(f64::to_bits);
    let mut fine: HashMap<(String, String, Option<u64>), Vec<f64>> = HashMap::new();
    let mut coarse: HashMap<(String, Option<u64>), Vec<f64>> = HashMap::new();
    let mut dose: HashMap<(String, String), Vec<f64>> = HashMap::new();
    for r in &rows {
        if let Some(ppg) = r.price_per_g {
            fine.entry((r.product_type.clone(), r.sub.clone(), key_w(r.weight_g))).or_default().push(ppg);
            coarse.entry((r.product_type.clone(), key_w(r.weight_g))).or_default().push(ppg);
        }
        if let Some(pp) = r.price_per_100mg {
            dose.entry((r.product_type.clone(), r.sub.clone())).or_default().push(pp);
        }
    }
    let (fine, coarse, dose) = (stats(fine), stats(coarse), stats(dose));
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
    let since = now.0 - 45 * 86_400_000;
    let mut out = 0;
    for r in &rows {
        let mut f: Vec<String> = Vec::new();
        let wk = key_w(r.weight_g);
        let fine_s = fine.get(&(r.product_type.clone(), r.sub.clone(), wk)).filter(|_| r.price_per_g.is_some());
        let coarse_s = coarse.get(&(r.product_type.clone(), wk)).filter(|_| r.price_per_g.is_some());
        // Compare with the same subtype when there are enough of them, else the whole product type.
        let (n, med, sub) = match fine_s {
            Some(&(n, m)) if n >= 5 => (Some(n), Some(m), r.sub.as_str()),
            _ => (coarse_s.map(|c| c.0), coarse_s.map(|c| c.1), ""),
        };
        let size = |r: &Row| {
            let label = if sub != r.product_type && !sub.is_empty() { format!(" ({sub})") } else { String::new() };
            format!("{} g {}{label}", r.weight_g.map_or(String::new(), pg_float8), r.product_type)
        };
        if let (Some(n), Some(med), Some(ppg)) = (n, med, r.price_per_g)
            && n >= 5
        {
            if ppg > 3.0 * med {
                f.push(format!("price per gram is {}× the state median (${}) for {}", pg_round(ppg / med, 1), pg_round(med, 2), size(r)));
            }
            // Cheap side loosened (Joseph, 2026-10-18: "I want to be able to see my $2.95 carts"): only under a sixth.
            if ppg < med / 6.0 {
                f.push(format!("price per gram is under a sixth of the state median (${}) for {}", pg_round(med, 2), size(r)));
            }
        }
        if let (Some(pack), Some(piece), Some(wg)) = (r.pack, r.piece_g, r.weight_g)
            && pack > 1
            && piece <= 2.0
            && (wg - piece).abs() < 0.01
        {
            f.push(format!("name says {pack}-pack but the size listed looks like one piece, so price per gram may be wrong"));
        }
        if let (Some(&(n, med)), Some(pp)) = (dose.get(&(r.product_type.clone(), r.sub.clone())), r.price_per_100mg)
            && n >= 5
        {
            if pp > 3.0 * med {
                f.push(format!("price per 100 mg THC is {}× the state median (${})", pg_round(pp / med, 1), pg_round(med, 2)));
            }
            if pp < med / 6.0 {
                f.push(format!("price per 100 mg THC is under a sixth of the state median (${})", pg_round(med, 2)));
            }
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
            let min_regular = w
                .history_of(&r.key, r.tier)?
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
