//! The price trend and the outside medians (`src/server/price-index.ts`; FEATURES.md "Price trend", 2026-10-19).
//!
//! Once a day `fetcherd` works out how the prices of the same items moved the day before (Central time), by state and
//! category, from the price history (a row only when a price changes). Only prices that existed the whole day count,
//! so new stores and states being loaded don't move it. Each change counts as a log ratio, averaged over every such
//! price; unchanged prices count as no change. Changes over 3x either way are left out as data problems. The Reports
//! screen chains the days into an index.
//!
//! Once a week it also loads WeedBuddy's open dataset of median eighths (github.com/sarmis500-web/cannabis-price-index,
//! CC BY 4.0) to check potHole's medians against.

use crate::{Result, Store, View};
use model::{OutsideMedian, PricePoint, ProductType, State, Time, TrendDay};
use std::collections::HashMap;
use std::time::Duration;

/// The trend's categories (`index_category_of` in db/schema.sql), by code; 0 is every category together.
pub const CATEGORIES: [&str; 6] = ["All", "Flower", "Pre-rolls", "Vapes", "Concentrates", "Edibles"];

const ZONE: &str = "America/Chicago";
const DAY_MS: i64 = 86_400_000;
const WEEDBUDDY: &str = "https://raw.githubusercontent.com/sarmis500-web/cannabis-price-index/main/data/latest";
/// WeedBuddy's medians are loaded again after this long.
pub const WEEDBUDDY_EVERY_MS: i64 = 7 * DAY_MS;

/// `index_category_of`.
pub fn category_of(t: Option<ProductType>) -> Option<u8> {
    Some(match t? {
        ProductType::Flower => 1,
        ProductType::PreRolls | ProductType::InfusedPreRolls => 2,
        ProductType::VapePens => 3,
        ProductType::Concentrates | ProductType::Solventless => 4,
        ProductType::Edibles | ProductType::Drinks => 5,
        _ => return None,
    })
}

fn tz() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::get(ZONE).expect("the bundled time zones have America/Chicago")
}

/// Days since 1970 as a date.
pub fn date_of(day: i32) -> jiff::civil::Date {
    jiff::civil::date(1970, 1, 1).checked_add(jiff::Span::new().days(i64::from(day))).unwrap()
}

/// A date as days since 1970.
pub fn day_number(d: jiff::civil::Date) -> i32 {
    d.since(jiff::civil::date(1970, 1, 1)).map_or(0, |s| s.get_days())
}

/// The Central-time day a time falls on, as days since 1970.
pub fn day_at(t: Time) -> i32 {
    let ts = jiff::Timestamp::from_millisecond(t.0).unwrap_or_default();
    day_number(ts.to_zoned(tz()).date())
}

/// When a Central-time day starts, in ms (`($1::date)::timestamp AT TIME ZONE 'America/Chicago'`).
fn day_start(day: i32) -> i64 {
    date_of(day).to_zoned(tz()).map_or(0, |z| z.timestamp().as_millisecond())
}

/// The regular price a history row says: the original when it's on sale for less, else the price.
fn shelf(p: &PricePoint) -> f64 {
    match p.original_price {
        Some(o) if p.on_sale == Some(true) && o > p.price => o,
        _ => p.price,
    }
}

/// A store's state, each store looked up once.
fn state_of(v: &impl View, cache: &mut HashMap<u32, Option<State>>, id: u32) -> Result<Option<State>> {
    if let Some(s) = cache.get(&id) {
        return Ok(*s);
    }
    let s = v.store(id)?.and_then(|s| s.state);
    cache.insert(id, s);
    Ok(s)
}

#[derive(Default)]
struct Sums {
    log_paid: f64,
    log_shelf: f64,
    up: u32,
    down: u32,
}

/// One day's trend (`DAY_SQL`): (state or none for the US, category code, the day's moves), for every state and
/// category with prices that existed the whole day.
pub fn day_rows(v: &impl View, day: i32) -> Result<Vec<(Option<State>, u8, TrendDay)>> {
    let (t0, t1) = (day_start(day), day_start(day + 1));
    let mut states: HashMap<u32, Option<State>> = HashMap::new();
    // Every grouping: the state and category, the state, the category, everything.
    let groups = |st: State, cat: u8| [(Some(st), cat), (Some(st), 0), (None, cat), (None, 0)];

    // ---- the changes: each price's last row of the day against its last row before it ----
    let mut sums: HashMap<(Option<State>, u8), Sums> = HashMap::new();
    v.each_history(&mut |item, _tier, points| {
        let Some(d) = points.iter().rev().find(|p| p.observed_at.0 >= t0 && p.observed_at.0 < t1) else { return Ok(()) };
        let Some(p) = points.iter().rev().find(|p| p.observed_at.0 < t0) else { return Ok(()) };
        if !(p.price > 0.0 && d.price > 0.0 && d.weight_g == p.weight_g) {
            return Ok(());
        }
        let (paid, shelf) = (d.price / p.price, shelf(d) / shelf(p));
        let within = |r: f64| (1.0 / 3.0..=3.0).contains(&r);
        if !within(paid) || !within(shelf) {
            return Ok(());
        }
        let Some(it) = v.item(item)? else { return Ok(()) };
        let (Some(cat), Some(st)) = (category_of(it.product_type), state_of(v, &mut states, it.store_id)?) else { return Ok(()) };
        let (lp, ls) = (paid.ln(), shelf.ln());
        for g in groups(st, cat) {
            let s = sums.entry(g).or_default();
            s.log_paid += lp;
            s.log_shelf += ls;
            s.up += u32::from(lp > 0.0);
            s.down += u32::from(lp < 0.0);
        }
        Ok(())
    })?;

    // ---- the prices that existed the whole day ----
    let mut counts: HashMap<(Option<State>, u8), u32> = HashMap::new();
    v.each_item_with_prices(&mut |_, it, prices| {
        let whole_day = it.first_seen_at.is_some_and(|t| t.0 < t0) && it.removed_at.is_none_or(|t| t.0 >= t1);
        let n = prices.iter().filter(|p| p.price > 0.0).count() as u32;
        if !whole_day || n == 0 {
            return Ok(());
        }
        let (Some(cat), Some(st)) = (category_of(it.product_type), state_of(v, &mut states, it.store_id)?) else { return Ok(()) };
        for g in groups(st, cat) {
            *counts.entry(g).or_default() += n;
        }
        Ok(())
    })?;

    let mut out: Vec<(Option<State>, u8, TrendDay)> = counts
        .into_iter()
        .map(|((st, cat), n)| {
            let s = sums.remove(&(st, cat)).unwrap_or_default();
            let f = f64::from(n);
            (st, cat, TrendDay { items: n, up: s.up, down: s.down, log_paid: s.log_paid / f, log_shelf: s.log_shelf / f })
        })
        .collect();
    out.sort_by_key(|(st, cat, _)| (st.map_or(0, State::code), *cat));
    Ok(out)
}

/// The days the trend still needs (`runPriceIndex`): from the day after the price history starts to yesterday, each
/// without its US row.
pub fn due_days(v: &impl View, now: Time) -> Result<Vec<i32>> {
    let Some(since) = v.history_since()? else { return Ok(vec![]) };
    let mut out = Vec::new();
    for day in day_at(since) + 1..day_at(now) {
        if !v.trend_has(day)? {
            out.push(day);
        }
    }
    Ok(out)
}

/// Price changes by the store's local day of the week across the US (the Reports screen's patterns): how many prices
/// dropped or rose, sales that started and the average change; with when price history starts and how many changes it
/// holds. As JSON, for `meta`'s "weekdays".
pub fn weekdays(v: &impl View, now: Time) -> Result<serde_json::Value> {
    #[derive(Default)]
    struct Day {
        rows: u64,
        drops: u32,
        rises: u32,
        sales: u32,
        change_sum: f64,
        changes: u64,
    }
    let mut days: [Day; 7] = Default::default();
    let mut zones: HashMap<u32, jiff::tz::TimeZone> = HashMap::new();
    let (mut since, mut changes) = (i64::MAX, 0u64);
    v.each_history(&mut |item, _tier, points| {
        since = since.min(points[0].observed_at.0);
        changes += points.windows(2).filter(|w| w[1].price != w[0].price).count() as u64;
        if points.len() < 2 {
            return Ok(());
        }
        let Some(it) = v.item(item)? else { return Ok(()) };
        let Some(store) = v.store(it.store_id)? else { return Ok(()) };
        let zone = match zones.entry(it.store_id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let name = v.opt_text(store.timezone)?.unwrap_or_else(|| ZONE.to_owned());
                e.insert(jiff::tz::TimeZone::get(&name).unwrap_or_else(|_| tz()))
            }
        };
        for w in points.windows(2) {
            let (prev, cur) = (&w[0], &w[1]);
            let at = jiff::Timestamp::from_millisecond(cur.observed_at.0).unwrap_or_default();
            let d = &mut days[at.to_zoned(zone.clone()).weekday().to_sunday_zero_offset() as usize];
            d.rows += 1;
            d.drops += u32::from(cur.price < prev.price);
            d.rises += u32::from(cur.price > prev.price);
            d.sales += u32::from(cur.on_sale == Some(true) && prev.on_sale != Some(true));
            if cur.price != prev.price && prev.price != 0.0 {
                d.change_sum += (cur.price - prev.price) / prev.price * 100.0;
                d.changes += 1;
            }
        }
        Ok(())
    })?;
    let list: Vec<serde_json::Value> = days
        .iter()
        .enumerate()
        .filter(|(_, d)| d.rows > 0)
        .map(|(dow, d)| {
            let avg = (d.changes > 0).then(|| normalize::pg::round_f(d.change_sum / d.changes as f64, 1));
            serde_json::json!({ "dow": dow, "drops": d.drops, "rises": d.rises, "sales_started": d.sales, "avg_change_pct": avg })
        })
        .collect();
    let since = (since != i64::MAX).then_some(since);
    Ok(serde_json::json!({ "at": now.0, "since": since, "changes": changes, "days": list }))
}

/// Works out every day due, each written as it's done, then the day-of-week patterns once a day. `log` gets a line per
/// day.
pub fn run_due(store: &Store, now: Time, log: &dyn Fn(&str)) -> Result<()> {
    let today = day_at(now).to_string();
    if store.read()?.meta_text("weekdays_day")?.as_deref() != Some(today.as_str()) {
        let started = std::time::Instant::now();
        let w_json = weekdays(&store.read()?, now)?;
        let mut w = store.write()?;
        w.put_meta_text("weekdays", &w_json.to_string())?;
        w.put_meta_text("weekdays_day", &today)?;
        w.commit()?;
        log(&format!("price patterns by weekday: {} changes ({} s)", w_json["changes"], started.elapsed().as_secs()));
    }
    {
        let r = store.read()?;
        if r.meta_text(crate::HISTORY_SINCE)?.is_none()
            && let Some(since) = r.history_since()?
        {
            drop(r);
            let mut w = store.write()?;
            w.put_meta_text(crate::HISTORY_SINCE, &since.0.to_string())?;
            w.commit()?;
        }
    }
    let days = due_days(&store.read()?, now)?;
    for day in days {
        let started = std::time::Instant::now();
        let rows = day_rows(&store.read()?, day)?;
        let mut w = store.write()?;
        for (st, cat, d) in &rows {
            w.put_trend(day, *st, *cat, d)?;
        }
        w.commit()?;
        let us = rows.iter().find(|(st, cat, _)| st.is_none() && *cat == 0);
        let summary = us.map_or("no prices".to_owned(), |(_, _, d)| {
            format!("{} prices, {} up, {} down, {:.2}%", d.items, d.up, d.down, (d.log_paid.exp() - 1.0) * 100.0)
        });
        log(&format!("price trend: {}: {summary} ({} s)", date_of(day), started.elapsed().as_secs()));
    }
    Ok(())
}

/// A small CSV reader (quoted fields allowed): each row as (header, value) pairs.
fn csv(text: &str) -> Vec<HashMap<String, String>> {
    let lines: Vec<Vec<String>> = text
        .trim()
        .lines()
        .map(|l| {
            let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
            let mut chars = l.chars().peekable();
            while let Some(ch) = chars.next() {
                if quoted {
                    if ch == '"' && chars.peek() == Some(&'"') {
                        cur.push('"');
                        chars.next();
                    } else if ch == '"' {
                        quoted = false;
                    } else {
                        cur.push(ch);
                    }
                } else if ch == '"' {
                    quoted = true;
                } else if ch == ',' {
                    out.push(std::mem::take(&mut cur));
                } else {
                    cur.push(ch);
                }
            }
            out.push(cur);
            out
        })
        .collect();
    let Some((head, rest)) = lines.split_first() else { return vec![] };
    rest.iter().map(|r| head.iter().enumerate().map(|(i, h)| (h.clone(), r.get(i).cloned().unwrap_or_default())).collect()).collect()
}

/// Whether WeedBuddy's medians are a week old (or never loaded).
pub fn weedbuddy_due(v: &impl View, now: Time) -> Result<bool> {
    let newest = v.outside_medians()?.into_iter().filter(|m| m.0 == "weedbuddy").map(|m| m.4.loaded_at.0).max();
    Ok(newest.is_none_or(|t| now.0 - t > WEEDBUDDY_EVERY_MS))
}

/// WeedBuddy's latest state and city medians, replacing the last ones (`loadWeedBuddy`). Gives a line for the log.
pub async fn load_weedbuddy(net: &net::Net, store: &Store, now: Time) -> std::result::Result<String, String> {
    let get = async |f: &str| -> std::result::Result<Vec<HashMap<String, String>>, String> {
        let res = net.get(&format!("{WEEDBUDDY}/{f}"), Duration::from_secs(2)).await.map_err(|e| e.to_string())?;
        if !res.ok() {
            return Err(format!("{} for {f}", res.status));
        }
        Ok(csv(&res.text()))
    };
    let states = get("state_medians.csv").await?;
    let cities = get("city_medians.csv").await?;
    let field = |r: &HashMap<String, String>, k: &str| r.get(k).cloned().unwrap_or_default();
    // `Number(s)`, none for "" (and 0 or NaN counts as none where the TypeScript tests the number).
    let num = |s: String| (!s.is_empty()).then(|| normalize::js::number(&s));
    let as_of = |s: String| -> Time {
        s.parse::<jiff::civil::Date>().ok().and_then(|d| d.to_zoned(jiff::tz::TimeZone::UTC).ok()).map_or(Time(0), |z| Time(z.timestamp().as_millisecond()))
    };
    let mut rows: Vec<(State, String, String, OutsideMedian)> = Vec::new();
    let mut add = |st: &str, city: String, size: &str, date: String, median: f64, sample: Option<f64>| {
        let Some(st) = State::parse(st) else { return };
        // The primary key keeps the first of a repeat (`ON CONFLICT DO NOTHING`).
        if rows.iter().any(|r| r.0 == st && r.1 == city && r.2 == size) {
            return;
        }
        let sample = sample.filter(|x| x.is_finite()).map(|x| x as u32);
        rows.push((st, city, size.to_owned(), OutsideMedian { as_of: as_of(date), median, sample, loaded_at: now }));
    };
    let truthy = |x: Option<f64>| x.filter(|v| *v != 0.0 && !v.is_nan());
    for r in &states {
        let st = field(r, "state");
        if let Some(m) = truthy(num(field(r, "median_eighth_usd"))) {
            add(&st, String::new(), "3.5 g", field(r, "date"), m, num(field(r, "flower_price_sample")));
        }
        if let Some(m) = truthy(num(field(r, "median_ounce_usd"))) {
            add(&st, String::new(), "28 g", field(r, "date"), m, None);
        }
    }
    for r in &cities {
        if let Some(m) = truthy(num(field(r, "median_eighth_usd"))) {
            add(&field(r, "state"), field(r, "city"), "3.5 g", field(r, "date"), m, num(field(r, "price_sample")));
        }
    }
    if rows.is_empty() {
        return Ok("WeedBuddy: no rows".into());
    }
    let mut w = store.write().map_err(|e| e.to_string())?;
    w.replace_outside_medians("weedbuddy", &rows).map_err(|e| e.to_string())?;
    w.commit().map_err(|e| e.to_string())?;
    let date = states.first().map(|r| field(r, "date")).unwrap_or_default();
    Ok(format!("WeedBuddy: {} states and {} cities as of {date}", states.len(), cities.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days() {
        let d = day_number(jiff::civil::date(2026, 10, 22));
        assert_eq!(date_of(d).to_string(), "2026-10-22");
        // Midnight in Chicago in October is 05:00 UTC.
        assert_eq!(day_start(d), 1_792_645_200_000);
        assert_eq!(day_at(Time(1_792_645_200_000)), d);
        assert_eq!(day_at(Time(1_792_645_199_999)), d - 1);
        let rows = csv("a,b\n1,\"x, \"\"y\"\"\"\n2");
        assert_eq!(rows[0]["b"], "x, \"y\"");
        assert_eq!(rows[1]["b"], "");
    }
}
