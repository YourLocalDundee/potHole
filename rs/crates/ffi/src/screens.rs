//! The other screens' answers (PLAN-REWRITE.md milestone 10): the product page, the store deals list, the Reports
//! screen, and the phone's own data (settings, cart, saved searches and alerts, trips). Each works out everything the
//! screen shows, so Kotlin only lays it out.

use crate::phone::{Phone, Prepared};
use crate::profile::{Alert, CartLine, Discount, Saved, Trip, TripStop};
use crate::wire::{In, Out};
use model::{Eligibility, License, ProductType, State};
use pack::{tri_of, NONE, NO_TIME};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const DAY_MS: i64 = 86_400_000;

/// The price trend's categories by code (`store::trend::CATEGORIES`, which the phone doesn't build).
const CATEGORIES: [&str; 6] = ["All", "Flower", "Pre-rolls", "Vapes", "Concentrates", "Edibles"];

/// Days since 1970 as a date (`store::trend::date_of`).
fn date_of(day: i32) -> jiff::civil::Date {
    jiff::civil::date(1970, 1, 1).checked_add(jiff::Span::new().days(i64::from(day))).unwrap_or_default()
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn money(x: f64) -> String {
    format!("${x:.2}")
}

fn nan(x: Option<f64>) -> f64 {
    x.unwrap_or(f64::NAN)
}

fn opt(x: f64) -> Option<f64> {
    (!x.is_nan()).then_some(x)
}

// ---- the product page ----

/// pg_trgm's trigrams of a text: each word of letters and digits, in lower case, padded with two spaces before and
/// one after; each trigram packed in a u64 (21 bits a char), sorted, once each, into `out`. The product page scores
/// every product key of the item's type in the state against the item's (tens of thousands for flower): as hash sets
/// of char triples that took about 50 ms of each page's 50 on a fast PC (2026-11-20).
fn trigrams_into(s: &str, out: &mut Vec<u64>) {
    out.clear();
    let lower = s.to_lowercase();
    for word in lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let (mut a, mut b) = (' ', ' ');
        for c in word.chars().chain(std::iter::once(' ')) {
            out.push((a as u64) << 42 | (b as u64) << 21 | c as u64);
            (a, b) = (b, c);
        }
    }
    out.sort_unstable();
    out.dedup();
}

fn trigrams(s: &str) -> Vec<u64> {
    let mut out = Vec::new();
    trigrams_into(s, &mut out);
    out
}

/// The most trigrams a text can have: one a char of each word and one more a word (`trigrams_into` makes no more).
fn most_trigrams(s: &str) -> usize {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.chars().count() + 1).sum()
}

/// pg_trgm's `similarity` of two sorted trigram lists: shared trigrams over all of them.
pub fn similarity(a: &[u64], b: &[u64]) -> f64 {
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    let all = a.len() + b.len() - shared;
    if all == 0 { 0.0 } else { shared as f64 / all as f64 }
}

/// A product key's dose part (the fourth `|` part), which look-alike edibles and drinks must share.
fn dose(key: &str) -> &str {
    key.split('|').nth(3).unwrap_or("")
}

/// Look-alikes start at this similarity (`SIMILAR` in the product route).
const SIMILAR: f64 = 0.72;

impl Phone {
    /// `Core.product`: the request is an item id. The answer: the item (name, brand, type, subtype, form, strain, THC,
    /// store, city, its link and photo); which offer is the cheapest and which the closest at the item's own size
    /// (u32::MAX for none); every store's price for the same product at any size (count, then each one's
    /// item id, tier, store id, store, city, miles, size, weight, price, price before a sale, price per gram, data
    /// problems, when it was first seen, the 30-day low and high, and when its sale started), smallest size and
    /// cheapest first; then products that might be the same (count, then each one's key, name, brand, score, reason
    /// and how many items carry it); then the item's price history (count of sizes, then each one's size and points:
    /// count, then time, price and on sale as 0, 1 or 2).
    pub fn product(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let id = In::new(request).i64()?;
        let f = self.file().ok_or("No state is downloaded yet")?;
        let (s, it, p, strings) = (&f.stores, &f.items, &f.prices, &f.strings);
        let row = (0..it.id.len()).find(|&i| it.id[i].to_native() as i64 == id).ok_or("That item isn't in this state's file")?;
        let text = |id: u32| strings.get(id).to_owned();
        let store_row = it.store[row].to_native() as usize;
        let ty = ProductType::from_code(it.kind[row]);
        let thc = opt(it.thc[row].to_native()).map_or(String::new(), |t| {
            let unit = model::PotencyUnit::from_code(it.thc_unit[row]).map_or("", model::PotencyUnit::text);
            format!("THC {}{}", normalize::js::num_text(t), if unit == "percent" { "%".to_owned() } else { format!(" {unit}") })
        });
        let mut o = Out::ok();
        o.text(&text(it.name[row].to_native())).text(&text(it.brand[row].to_native())).text(ty.map_or("", ProductType::text));
        o.text(&text(it.subtype[row].to_native())).text(model::Form::from_code(it.form[row]).map_or("", model::Form::text));
        o.text(model::StrainType::from_code(it.strain[row]).map_or("", model::StrainType::text)).text(&thc);
        o.text(&text(s.name[store_row].to_native())).text(&text(s.city[store_row].to_native()));
        o.text(&f.item_url(row).unwrap_or_default()).text(&f.image_url(row).unwrap_or_default());

        // Every store's live price for the same product, any size.
        let key = it.product_key[row].to_native();
        let centre = self.centre();
        let mut offers: Vec<(usize, usize)> = Vec::new();
        for j in 0..it.id.len() {
            if j == row || (key != NONE && it.product_key[j].to_native() == key) {
                let r = &it.prices[j];
                for pr in r.start.to_native()..r.start.to_native() + r.len.to_native() {
                    offers.push((j, pr as usize));
                }
            }
        }
        offers.sort_by(|a, b| {
            let (wa, wb) = (opt(p.weight_g(a.1)), opt(p.weight_g(b.1)));
            let w = match (wa, wb) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            w.then(p.price(a.1).total_cmp(&p.price(b.1)))
        });
        // For Add the cheapest and Add the closest: the opened item's (first) size at every store.
        let own_w = { let r = &it.prices[row]; (r.len.to_native() > 0).then(|| p.weight_g(r.start.to_native() as usize).to_bits()) };
        let miles_of = |j: usize| {
            let sr = it.store[j].to_native() as usize;
            centre.map_or(f64::NAN, |(lat, lon)| normalize::pg::round_f(search::metres(s.lat[sr].to_native(), s.lon[sr].to_native(), lat, lon) / search::MILES, 1))
        };
        let same_size: Vec<usize> = (0..offers.len()).filter(|&k| Some(p.weight_g(offers[k].1).to_bits()) == own_w).collect();
        let cheapest = same_size.iter().copied().min_by(|&a, &b| p.price(offers[a].1).total_cmp(&p.price(offers[b].1)));
        let closest = same_size.iter().copied().filter(|&k| !miles_of(offers[k].0).is_nan()).min_by(|&a, &b| miles_of(offers[a].0).total_cmp(&miles_of(offers[b].0)));
        o.u32(cheapest.map_or(u32::MAX, |k| k as u32)).u32(closest.map_or(u32::MAX, |k| k as u32));
        o.u32(offers.len() as u32);
        for (j, pr) in offers {
            let sr = it.store[j].to_native() as usize;
            let miles = centre.map_or(f64::NAN, |(lat, lon)| {
                normalize::pg::round_f(search::metres(s.lat[sr].to_native(), s.lon[sr].to_native(), lat, lon) / search::MILES, 1)
            });
            let w = p.weight_g(pr);
            let label = strings.opt(p.label[pr].to_native()).map(str::to_owned);
            let size = label.unwrap_or_else(|| if w.is_nan() { String::new() } else { format!("{} g", normalize::js::num_text(w)) });
            o.i64(it.id[j].to_native() as i64).u32(u32::from(p.tier[pr])).u32(s.id[sr].to_native());
            o.text(&text(s.name[sr].to_native())).text(&text(s.city[sr].to_native())).f64(miles).text(&size).f64(w);
            o.f64(p.price(pr)).f64(p.original(pr)).f64(p.price_per_g(pr));
            o.u32(p.flags[pr].len.to_native() + p.auto_flags[pr].len.to_native());
            o.i64(p.tracked_since(pr)).f64(p.min30(pr)).f64(p.max30(pr));
            let sale = if tri_of(p.on_sale[pr]) == Some(true) { p.sale_since(pr) } else { NO_TIME };
            o.i64(sale);
        }

        // Look-alikes not merged yet: a similar key (same type, same dose when it has one), or the same photo, unless
        // a store uses that photo for two different products (then it's the brand's generic photo).
        let mut similar: Vec<(String, u32, u32, f64, &str, u32)> = Vec::new();
        if key != NONE {
            let own = strings.get(key);
            let mine = trigrams(own);
            let mut theirs: Vec<u64> = Vec::new();
            let mut seen: HashMap<u32, usize> = HashMap::new();
            for j in 0..it.id.len() {
                let k = it.product_key[j].to_native();
                if k == NONE || k == key || it.product_type[j] != it.product_type[row] {
                    continue;
                }
                // A key looked at already: count its items when it's a look-alike (usize::MAX marks one that isn't).
                if let Some(&at) = seen.get(&k) {
                    if at != usize::MAX {
                        similar[at].5 += 1;
                    }
                    continue;
                }
                let other = strings.get(k);
                if !(dose(own).is_empty() || dose(other).is_empty() || dose(own) == dose(other)) {
                    seen.insert(k, usize::MAX);
                    continue;
                }
                // Fewer trigrams than SIMILAR of the item's can't reach it (shared ≤ theirs, all ≥ mine): not built.
                // (ASCII only: lower case can lengthen other text.)
                if other.is_ascii() && (most_trigrams(other) as f64) < SIMILAR * mine.len() as f64 {
                    seen.insert(k, usize::MAX);
                    continue;
                }
                trigrams_into(other, &mut theirs);
                let score = similarity(&mine, &theirs);
                if score >= SIMILAR {
                    seen.insert(k, similar.len());
                    similar.push((other.to_owned(), it.name[j].to_native(), it.brand[j].to_native(), score, "similar name", 1));
                } else {
                    seen.insert(k, usize::MAX);
                }
            }
            similar.retain(|x| x.5 > 0);
            let image = (it.image_url_head[row].to_native(), it.image_url[row].to_native());
            if image.1 != NONE {
                let with_photo: Vec<usize> =
                    (0..it.id.len()).filter(|&j| (it.image_url_head[j].to_native(), it.image_url[j].to_native()) == image).collect();
                let mut keys_by_store: HashMap<u32, HashSet<u32>> = HashMap::new();
                for &j in &with_photo {
                    keys_by_store.entry(it.store[j].to_native()).or_default().insert(it.product_key[j].to_native());
                }
                if keys_by_store.values().all(|k| k.len() < 2) {
                    let mut done: HashSet<u32> = HashSet::new();
                    for &j in &with_photo {
                        let k = it.product_key[j].to_native();
                        if k == NONE || k == key || !done.insert(k) || similar.iter().any(|x| x.0 == strings.get(k)) {
                            continue;
                        }
                        let n = with_photo.iter().filter(|&&x| it.product_key[x].to_native() == k).count() as u32;
                        let score = similarity(&mine, &trigrams(strings.get(k)));
                        similar.push((strings.get(k).to_owned(), it.name[j].to_native(), it.brand[j].to_native(), score, "same photo", n));
                    }
                }
            }
        }
        similar.sort_by(|a, b| b.3.total_cmp(&a.3));
        similar.truncate(10);
        o.u32(similar.len() as u32);
        for (k, name, brand, score, reason, n) in &similar {
            o.text(k).text(&text(*name)).text(&text(*brand)).f64(*score).text(reason).u32(*n);
        }
        // The item's price history at its store, one series per size.
        let run = &it.prices[row];
        o.u32(run.len.to_native());
        for pr in run.start.to_native()..run.start.to_native() + run.len.to_native() {
            let pr = pr as usize;
            let w = p.weight_g(pr);
            let size = strings.opt(p.label[pr].to_native()).map(str::to_owned).unwrap_or_else(|| if w.is_nan() { String::new() } else { format!("{} g", normalize::js::num_text(w)) });
            let h = &p.history[pr];
            let (start, len) = (h.start.to_native() as usize, h.len.to_native() as usize);
            o.text(&size).u32(len as u32);
            for k in start..start + len {
                o.i64(f.history_at(k)).f64(f.history_price(k)).u8(f.history_sale[k]);
            }
        }
        Ok(o.finish())
    }

    /// `Core.layers`: what the map draws from the state file: the state's outline (count of rings, then each one's
    /// points as count and longitude, latitude pairs), OpenStreetMap's cameras (count, then latitude, longitude, 1 for a
    /// plate reader, maker, operator) and Flock Finder's suspected spots (count, then latitude, longitude, confidence).
    pub fn layers(&self) -> Result<Vec<u8>, String> {
        let f = self.file().ok_or("No state is downloaded yet")?;
        let s = &f.strings;
        let mut o = Out::ok();
        let rings: Vec<_> = f.outline.iter().flat_map(|p| p.iter()).collect();
        o.u32(rings.len() as u32);
        for r in rings {
            o.u32(r.len() as u32);
            for pt in r.iter() {
                o.f64(pt[0].to_native()).f64(pt[1].to_native());
            }
        }
        o.u32(f.cameras.len() as u32);
        for c in f.cameras.iter() {
            o.f64(c.lat.to_native()).f64(c.lon.to_native()).u8(u8::from(c.alpr));
            o.text(s.opt(c.manufacturer.to_native()).unwrap_or("")).text(s.opt(c.operator.to_native()).unwrap_or(""));
        }
        o.u32(f.suspected.len() as u32);
        for c in f.suspected.iter() {
            o.f64(c.lat.to_native()).f64(c.lon.to_native()).text(s.get(c.confidence.to_native()));
        }
        Ok(o.finish())
    }

    // ---- the store deals list ----

    /// `Core.deals`: every deal the last search's stores offer, nearest store first (`DealsList`). The request: words
    /// the title must hold, the kinds to keep (count, then each; none for all), and 1 to keep only deals open to
    /// everyone. The answer: how many deals in all and at how many stores, then the rows (count, then each one's store,
    /// city, miles, latitude, longitude, title, kind, label, its full text, who it's for, when, how soon it ends and
    /// its source).
    pub fn deals(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let mut r = In::new(request);
        let words: Vec<String> = r.text()?.to_lowercase().split_whitespace().map(str::to_owned).collect();
        let kinds: Vec<String> = (0..r.u32()?).map(|_| r.text().map(str::to_owned)).collect::<Result<_, _>>()?;
        let no_cards = r.u8()? == 1;
        let last = self.last.as_ref().ok_or("Search first: the deals are the searched stores'")?;
        let stores = &last.result.stores;
        // Each searched store's deals, read from its state's file now: the search's own list leaves them out, since
        // only this screen reads them (`search::store_deals`).
        let now = now_ms();
        let file = self.file().ok_or("No state is downloaded yet")?;
        let row_of: std::collections::HashMap<u32, usize> = (0..file.stores.id.len()).map(|i| (file.stores.id[i].to_native(), i)).collect();
        let deals_of: Vec<(&search::LeanStore, Vec<Value>)> =
            stores.iter().map(|s| (s, row_of.get(&s.id).map_or_else(Vec::new, |row| search::store_deals(file, *row, now)))).collect();
        let total: usize = deals_of.iter().map(|(_, d)| d.len()).sum();
        let with_deals = deals_of.iter().filter(|(_, d)| !d.is_empty()).count();
        let mut rows: Vec<(&search::LeanStore, &Value)> = deals_of
            .iter()
            .flat_map(|(s, deals)| deals.iter().map(move |d| (*s, d)))
            .filter(|(_, d)| kinds.is_empty() || d["kind"].as_str().is_some_and(|k| kinds.iter().any(|x| x == k)))
            .filter(|(_, d)| !no_cards || d["eligibility"].as_array().is_none_or(Vec::is_empty))
            .filter(|(_, d)| {
                let t = d["title"].as_str().unwrap_or("").to_lowercase();
                words.iter().all(|w| t.contains(w.as_str()))
            })
            .collect();
        let miles = |s: &search::LeanStore| if s.miles.is_finite() { s.miles } else { f64::INFINITY };
        rows.sort_by(|a, b| (miles(a.0) * 2.0).total_cmp(&(miles(b.0) * 2.0)).then_with(|| a.0.name.cmp(&b.0.name)));
        let mut o = Out::ok();
        o.u32(total as u32).u32(with_deals as u32).u32(rows.len() as u32);
        for (s, d) in rows {
            let t = |v: &Value| v.as_str().unwrap_or("").to_owned();
            let ends = d["endsAt"].as_str().and_then(|e| e.parse::<jiff::Timestamp>().ok()).map(|t| t.as_millisecond());
            let source = t(&d["source"]);
            // The full text: a deal's detail, or a long discount label.
            let label = t(&d["discountLabel"]);
            let more = d["detail"].as_str().map(str::to_owned).or_else(|| (label.chars().count() > 30).then(|| label.clone())).unwrap_or_default();
            let who: Vec<String> = d["eligibility"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e.as_str())
                .map(|e| Eligibility::from_text(e).map_or_else(|| e.to_owned(), |x| eligibility_label(x).to_owned()))
                .collect();
            o.text(&s.name).text(s.city.as_deref().unwrap_or("")).f64(miles(s)).f64(s.lat).f64(s.lon);
            o.text(&t(&d["title"])).text(d["kind"].as_str().map_or("", kind_label)).text(if more.is_empty() { &label } else { "" });
            o.text(&more).text(&who.join(", ")).text(&when(d, ends, now)).text(&ending_soon(ends, &source, now));
            o.text(source_name(&source));
        }
        Ok(o.finish())
    }

    // ---- the Reports screen ----

    /// `Core.reports`: the request is 0 for the downloaded state's numbers, 1 for the whole US's trend. The answer:
    /// the state; the trend's start, then each category (count, then its name, prices, the change over 7 and 30
    /// days and since the start, the regular price's change since the start, prices up and down in the last 7 days,
    /// and its points: count, then day, paid index and regular index); the medians (count, then each one's city, "" for
    /// the state, type, size, median price per gram, prices and stores); potHole's median eighth against WeedBuddy's
    /// (count, then city, theirs, their sample (-1 when none), their date, ours, prices, stores); the day-of-week
    /// patterns (count, then day, drops, rises, sales started, average change); price history's start and changes;
    /// every state's program (count, then code, name, program, note, stores); and the newest store events (count,
    /// then kind, detail, time, store, city).
    pub fn reports(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let us = In::new(request).u8()? == 1;
        let f = self.file().ok_or("No state is downloaded yet")?;
        let st = State::from_code(f.state).map_or("", State::usps);
        let r = &f.reports;
        let strings = &f.strings;
        let mut o = Out::ok();
        o.text(if us { "US" } else { st });
        // The trend: each category's days chained into an index, 100 on the day before the first.
        let mut cats: Vec<(u8, Vec<&pack::ArchivedTrendRow>)> = Vec::new();
        for t in r.trend.iter().filter(|t| t.us == us) {
            match cats.iter_mut().find(|c| c.0 == t.category) {
                Some(c) => c.1.push(t),
                None => cats.push((t.category, vec![t])),
            }
        }
        for c in &mut cats {
            c.1.sort_by_key(|t| t.day.to_native());
        }
        cats.sort_by(|a, b| (a.0 != 0).cmp(&(b.0 != 0)).then(b.1.last().map_or(0, |t| t.items.to_native()).cmp(&a.1.last().map_or(0, |t| t.items.to_native()))));
        let start = cats.iter().filter_map(|c| c.1.first()).map(|t| t.day.to_native()).min();
        o.text(&start.map_or(String::new(), |d| date_of(d - 1).to_string()));
        o.u32(cats.len() as u32);
        let pct = |log: f64| normalize::js::round((log.exp() - 1.0) * 1000.0) / 10.0;
        for (cat, days) in &cats {
            let sum = |ds: &[&pack::ArchivedTrendRow], shelf: bool| ds.iter().map(|t| if shelf { t.log_shelf.to_native() } else { t.log_paid.to_native() }).sum::<f64>();
            let last7 = &days[days.len().saturating_sub(7)..];
            let last30 = &days[days.len().saturating_sub(30)..];
            o.text(CATEGORIES.get(*cat as usize).copied().unwrap_or(""));
            o.u32(days.last().map_or(0, |t| t.items.to_native()));
            o.f64(pct(sum(last7, false))).f64(pct(sum(last30, false))).f64(pct(sum(days, false))).f64(pct(sum(days, true)));
            o.u32(last7.iter().map(|t| t.up.to_native()).sum()).u32(last7.iter().map(|t| t.down.to_native()).sum());
            o.u32(days.len() as u32 + 1);
            o.text(&date_of(days[0].day.to_native() - 1).to_string()).f64(100.0).f64(100.0);
            let (mut paid, mut shelf) = (0.0, 0.0);
            for t in days {
                paid += t.log_paid.to_native();
                shelf += t.log_shelf.to_native();
                let index = |l: f64| normalize::js::round(10000.0 * l.exp()) / 100.0;
                o.text(&date_of(t.day.to_native()).to_string()).f64(index(paid)).f64(index(shelf));
            }
        }
        o.u32(r.medians.len() as u32);
        for m in r.medians.iter() {
            let ty = ProductType::from_code(m.product_type).map_or("", ProductType::text);
            o.text(strings.opt(m.city.to_native()).unwrap_or("")).text(ty).f64(m.weight_g.to_native()).f64(m.median_ppg.to_native());
            o.u32(m.prices.to_native()).u32(m.stores.to_native());
        }
        o.u32(r.compare.len() as u32);
        for c in r.compare.iter() {
            let as_of = jiff::Timestamp::from_millisecond(c.as_of.to_native()).map(|t| t.to_string()[..10].to_owned()).unwrap_or_default();
            o.text(strings.opt(c.city.to_native()).unwrap_or("")).f64(c.theirs.to_native()).i64(c.sample.to_native()).text(&as_of);
            o.f64(c.ours.to_native()).u32(c.prices.to_native()).u32(c.stores.to_native());
        }
        o.u32(r.weekdays.len() as u32);
        for d in r.weekdays.iter() {
            o.u32(u32::from(d.dow)).u32(d.drops.to_native()).u32(d.rises.to_native()).u32(d.sales_started.to_native()).f64(d.avg_change_pct.to_native());
        }
        o.i64(r.tracked_since.to_native()).i64(r.changes.to_native() as i64);
        let counts: HashMap<u8, u32> = r.store_counts.iter().map(|x| (x.0, x.1.to_native())).collect();
        let all: Vec<State> = State::all().collect();
        o.text(trip::programs::PROGRAMS_AS_OF).u32(all.len() as u32);
        for s in all {
            let (program, note) = trip::programs::program_of(s.usps());
            o.text(s.usps()).text(s.name()).text(program).text(note.unwrap_or("")).u32(counts.get(&s.code()).copied().unwrap_or(0));
        }
        o.u32(r.events.len() as u32);
        for e in r.events.iter() {
            o.text(strings.get(e.kind.to_native())).text(strings.opt(e.detail.to_native()).unwrap_or("")).i64(e.at.to_native());
            o.text(strings.opt(e.store_name.to_native()).unwrap_or("")).text(strings.opt(e.city.to_native()).unwrap_or(""));
        }
        Ok(o.finish())
    }

    // ---- the phone's own data ----

    /// `Core.profile`: one operation on the phone's own data, its first byte saying which:
    /// - 1 settings: the price basis, the deals you qualify for (count, then each), your discounts (count, then each
    ///   one's store id (0 for any), brand ("" for any) and percent). 2 sets them, in the same layout.
    /// - 3 add to the cart (item id, tier), from the last search's row or the state file; 4 remove a line (index);
    ///   5 tick or untick one; 6 empty the cart; 7 the cart (`cart_answer`); 20 what was paid at a store (store id,
    ///   amount, or NaN to clear).
    /// - 8 save the search (name, its request bytes as a count then each, alert kind, drop percent); 9 the saved
    ///   searches (count, then id, name, alert, drop percent, last best, created); 10 remove one (id); 11 one's request.
    /// - 12 check the alerts now; 13 the alerts (count, then kind, title, body, time); 14 clear them.
    /// - 19 the digest: 0 for the day, 1 for the week (`digest`).
    /// - 21 the state updates' server and when they ran (`updates_answer`); 22 set the server (empty for minime's); 23 set
    ///   the miles the phone's own refresh covers (0 for the whole state); 27 remove a state from the phone (its code;
    ///   answers as `states`).
    /// - 24 a store's address for handing a stop to a map app (store id, or 0 and its latitude and longitude;
    ///   `store_address`).
    /// - 15 finish the trip (the cart becomes a trip); 16 the trips (`trips_answer`); 17 set what was paid at a stop
    ///   (trip, stop, amount, or NaN to clear); 18 add a receipt photo to a trip (trip, its file's path).
    pub fn profile_op(&mut self, request: &[u8]) -> Result<Vec<u8>, String> {
        let mut r = In::new(request);
        let op = r.u8()?;
        let answer = match op {
            1 => self.settings_answer(),
            2 => {
                let basis = r.text()?.to_owned();
                let elig: Vec<String> = (0..r.u32()?).map(|_| r.text().map(str::to_owned)).collect::<Result<_, _>>()?;
                let mut discounts = Vec::new();
                for _ in 0..r.u32()? {
                    let (store, brand, pct) = (r.u32()?, r.text()?.to_owned(), r.f64()?);
                    discounts.push(Discount { store_id: (store != 0).then_some(store), brand: (!brand.is_empty()).then_some(brand), pct });
                }
                self.profile.settings.price_basis = if ["best", "sale", "regular"].contains(&basis.as_str()) { basis } else { "best".into() };
                self.profile.settings.eligibility = elig;
                self.profile.settings.discounts = discounts;
                self.save_profile()?;
                self.settings_answer()
            }
            3 => {
                let (id, tier) = (r.i64()?, r.u32()?);
                let line = self.cart_line(id, tier)?;
                if !self.profile.cart.iter().any(|l| l.item_id == id && l.tier == tier) {
                    self.profile.cart.push(line);
                }
                self.save_profile()?;
                self.cart_answer()
            }
            4..=5 => {
                let i = r.u32()? as usize;
                if i < self.profile.cart.len() {
                    if op == 4 {
                        self.profile.cart.remove(i);
                        // A store with nothing left in the cart has nothing paid there either.
                        let cart = &self.profile.cart;
                        self.profile.cart_paid.retain(|id, _| cart.iter().any(|l| l.store_id == *id));
                    } else {
                        self.profile.cart[i].done = !self.profile.cart[i].done;
                    }
                }
                self.save_profile()?;
                self.cart_answer()
            }
            6 => {
                self.profile.cart.clear();
                self.profile.cart_paid.clear();
                self.profile.cart_order.clear();
                self.save_profile()?;
                self.cart_answer()
            }
            7 => self.cart_answer(),
            20 => {
                let (store, amount) = (r.u32()?, r.f64()?);
                if amount.is_nan() || amount < 0.0 {
                    self.profile.cart_paid.remove(&store);
                } else {
                    self.profile.cart_paid.insert(store, trip::bill::cents(amount));
                }
                self.save_profile()?;
                self.cart_answer()
            }
            8 => {
                let name = r.text()?.to_owned();
                let req: Vec<u8> = (0..r.u32()?).map(|_| r.u8()).collect::<Result<_, _>>()?;
                let (alert, drop_pct) = (r.text()?.to_owned(), r.f64()?);
                self.profile.next_id += 1;
                let saved = Saved { id: self.profile.next_id, name, request: req, alert, drop_pct, created_at: now_ms(), ..Default::default() };
                self.profile.saved.push(saved);
                self.save_profile()?;
                self.saved_answer()
            }
            9 => self.saved_answer(),
            10 => {
                let id = r.u32()?;
                self.profile.saved.retain(|s| s.id != id);
                self.profile.alerts.retain(|a| a.saved_id != id);
                self.save_profile()?;
                self.saved_answer()
            }
            11 => {
                let id = r.u32()?;
                let s = self.profile.saved.iter().find(|s| s.id == id).ok_or("That saved search is gone")?;
                let mut o = Out::ok();
                o.u32(s.request.len() as u32);
                for b in &s.request {
                    o.u8(*b);
                }
                o.finish()
            }
            12 => {
                let results = ran(self.saved_runs(false));
                self.alerts_checked(&results)?
            }
            13 => self.alerts_answer(),
            14 => {
                self.profile.alerts.clear();
                self.save_profile()?;
                self.alerts_answer()
            }
            15 => {
                if self.profile.cart.is_empty() {
                    return Err("The cart is empty".into());
                }
                // The trip keeps the bill: each store's subtotal, estimated tax and what was paid, in the cart's order.
                let bill = self.cart_bill();
                let stops: Vec<TripStop> = self
                    .cart_stores()
                    .iter()
                    .filter_map(|id| bill.stores.iter().find(|b| b.store_id == *id))
                    .map(|b| TripStop {
                        store: b.store_name.clone(),
                        city: b.city.clone().unwrap_or_default(),
                        items: self.profile.cart.iter().filter(|l| l.store_id == b.store_id).map(|l| format!("{} {}", l.name, l.size).trim().to_owned()).collect(),
                        subtotal: b.subtotal,
                        tax: b.tax,
                        paid: b.paid,
                    })
                    .collect();
                let saved: f64 = self
                    .profile
                    .cart
                    .iter()
                    .filter_map(|l| l.typical_price.or(l.original_price).filter(|t| t.is_finite() && *t > l.price).map(|t| t - l.price))
                    .sum();
                self.profile.trips.push(Trip { at: now_ms(), stops, photos: vec![], saved: (saved * 100.0).round() / 100.0 });
                self.profile.cart.clear();
                self.profile.cart_paid.clear();
                self.profile.cart_order.clear();
                self.save_profile()?;
                self.trips_answer()
            }
            16 => self.trips_answer(),
            17 => {
                let (t, s, paid) = (r.u32()? as usize, r.u32()? as usize, r.f64()?);
                if let Some(stop) = self.profile.trips.get_mut(t).and_then(|t| t.stops.get_mut(s)) {
                    stop.paid = opt(paid);
                }
                self.save_profile()?;
                self.trips_answer()
            }
            18 => {
                let (t, path) = (r.u32()? as usize, r.text()?.to_owned());
                if let Some(trip) = self.profile.trips.get_mut(t) {
                    trip.photos.push(path);
                }
                self.save_profile()?;
                self.trips_answer()
            }
            21 => self.updates_answer(),
            27 => {
                let code = r.text()?;
                let st = State::parse(code).ok_or_else(|| format!("{code} isn't a state"))?;
                self.remove(st)?;
                self.states()
            }
            23 => {
                let miles = r.f64()?;
                self.profile.updates.backup_miles = (miles.is_finite() && miles >= 0.0).then_some(miles);
                self.save_profile()?;
                self.updates_answer()
            }
            22 => {
                self.profile.updates.url = r.text()?.trim().to_owned();
                self.save_profile()?;
                self.updates_answer()
            }
            24 => {
                let (id, lat, lon) = (r.u32()?, r.f64()?, r.f64()?);
                self.store_address(id, lat, lon)
            }
            // Mark one alert read (its place in the list as shown, newest first), or all of them (25 with u32::MAX).
            25 => {
                let i = r.u32()?;
                let n = self.profile.alerts.len();
                for (k, a) in self.profile.alerts.iter_mut().enumerate() {
                    if i == u32::MAX || n - 1 - k == i as usize {
                        a.read = true;
                    }
                }
                self.save_profile()?;
                self.alerts_answer()
            }
            // Remove a finished trip (its index as `trips_answer` gives it).
            26 => {
                let i = r.u32()? as usize;
                if i < self.profile.trips.len() {
                    self.profile.trips.remove(i);
                }
                self.save_profile()?;
                self.trips_answer()
            }
            19 => {
                let weekly = r.u8()? == 1;
                self.digest(weekly, &ran(self.saved_runs(true)))
            }
            _ => return Err(format!("unknown profile operation {op}")),
        };
        Ok(answer)
    }

    /// The daily or weekly digest (`buildDigest`): for each saved search, its best deals now (deal score, each product
    /// once, five) and its alerts in the day or week. Count of searches, then each one's name, its deals (count, then
    /// each described with its first two reasons) and its alerts (count, then each one's title).
    pub fn digest(&self, weekly: bool, results: &HashMap<u32, Value>) -> Vec<u8> {
        let since = now_ms() - if weekly { 7 } else { 1 } * DAY_MS;
        let mut o = Out::ok();
        o.u32(self.profile.saved.len() as u32);
        for s in &self.profile.saved {
            o.text(&s.name);
            let items = results.get(&s.id).and_then(|r| r["items"].as_array().cloned()).unwrap_or_default();
            o.u32(items.len() as u32);
            for i in &items {
                let w = i["weightG"].as_f64().map_or(String::new(), |w| format!(" ({} g)", normalize::js::num_text(w)));
                let per = i["effPricePerG"].as_f64().map_or(String::new(), |p| format!(" ({}/g)", money(p)));
                let reasons: Vec<&str> = i["dealReasons"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).take(2).collect();
                let why = if reasons.is_empty() { String::new() } else { format!(" ({})", reasons.join(", ")) };
                o.text(&format!("{}{w} at {}: {}{per}{why}", i["name"].as_str().unwrap_or(""), i["storeName"].as_str().unwrap_or(""),
                    money(i["effPrice"].as_f64().unwrap_or(0.0))));
            }
            let alerts: Vec<&Alert> = self.profile.alerts.iter().filter(|a| a.saved_id == s.id && a.at > since).collect();
            o.u32(alerts.len() as u32);
            for a in alerts {
                o.text(&a.title);
            }
        }
        o.finish()
    }

    /// A store's address from the phone's state files, for handing it to a map app that takes addresses rather than
    /// a place (MapQuest's links, the address copied for DeFlock or FlockHopper): its street, city, state code, state
    /// name and ZIP, each "" when the file doesn't say (all "" when no file on the phone has the store).
    fn store_address(&self, id: u32, lat: f64, lon: f64) -> Vec<u8> {
        let mut o = Out::ok();
        for f in self.files() {
            let s = &f.stores;
            // Store rows are sorted by id; a row with no id (a deal) is found by its place.
            let found = if id != 0 {
                s.id.binary_search_by(|x| x.to_native().cmp(&id)).ok()
            } else {
                (0..s.id.len()).find(|&i| (s.lat[i].to_native() - lat).abs() < 1e-6 && (s.lon[i].to_native() - lon).abs() < 1e-6)
            };
            let Some(i) = found else { continue };
            let t = |k: u32| f.strings.opt(k).unwrap_or("").to_owned();
            let st = State::from_code(f.state);
            o.text(&t(s.address[i].to_native())).text(&t(s.city[i].to_native()));
            o.text(st.map_or("", State::usps)).text(st.map_or("", State::name)).text(&t(s.zip[i].to_native()));
            return o.finish();
        }
        for _ in 0..5 {
            o.text("");
        }
        o.finish()
    }

    fn settings_answer(&self) -> Vec<u8> {
        let s = &self.profile.settings;
        let mut o = Out::ok();
        o.text(&s.price_basis).u32(s.eligibility.len() as u32);
        for e in &s.eligibility {
            o.text(e);
        }
        o.u32(s.discounts.len() as u32);
        for d in &s.discounts {
            o.u32(d.store_id.unwrap_or(0)).text(d.brand.as_deref().unwrap_or("")).f64(d.pct);
        }
        o.finish()
    }

    /// A cart line for an item at a store: the last search's row when it has it (with the price that counts and after
    /// tax), else the state file's price.
    fn cart_line(&self, id: i64, tier: u32) -> Result<CartLine, String> {
        let st = self.last.as_ref().map(|l| l.state).or_else(|| self.first_state()).map_or("", State::usps).to_owned();
        if let Some(last) = &self.last {
            if let Some(it) = last.result.rows.iter().find(|i| i.id as i64 == id && u32::from(i.tier) == tier) {
                // A number that isn't one counts as none, as the search's JSON has it.
                let num = |v: Option<f64>| v.filter(|x| x.is_finite());
                let store = last.result.stores.iter().find(|s| s.id == it.store_id);
                let w = num(it.weight_g);
                let label = it.label.clone().unwrap_or_default();
                let size = if label.is_empty() { w.map_or(String::new(), |w| format!("{} g", normalize::js::num_text(w))) } else { label };
                // For the bill, as the results table adds them (`ResultsTable`).
                let typical = num(it.typical_ppg).zip(w.filter(|w| *w != 0.0)).map(|(p, w)| trip::bill::cents(p * w));
                return Ok(CartLine {
                    item_id: id, tier, store_id: it.store_id, store: it.store_name.clone(), city: it.city.clone().unwrap_or_default(), state: st,
                    lat: store.and_then(|s| num(Some(s.lat))).unwrap_or(f64::NAN), lon: store.and_then(|s| num(Some(s.lon))).unwrap_or(f64::NAN),
                    name: it.name.clone(), size, weight_g: w,
                    thc_mg: (it.thc_unit == Some("mg")).then(|| num(it.thc)).flatten(),
                    product_type: it.product_type.map(str::to_owned), license: it.license.map(str::to_owned),
                    price: num(Some(it.eff)).unwrap_or(0.0), after_tax: num(Some(it.after_tax)), done: false,
                    original_price: if it.on_sale == Some(true) { num(it.original) } else { None },
                    tax_rate: num(Some(it.tax_rate)), tax_included: it.tax_included, typical_price: typical,
                });
            }
        }
        let f = self.file().ok_or("No state is downloaded yet")?;
        let (s, it, p, strings) = (&f.stores, &f.items, &f.prices, &f.strings);
        let row = (0..it.id.len()).find(|&i| it.id[i].to_native() as i64 == id).ok_or("That item isn't in this state's file")?;
        let run = &it.prices[row];
        let pr = (run.start.to_native()..run.start.to_native() + run.len.to_native())
            .find(|&x| u32::from(p.tier[x as usize]) == tier)
            .ok_or("That size isn't on the menu any more")? as usize;
        let sr = it.store[row].to_native() as usize;
        let w = opt(p.weight_g(pr));
        let size = strings.opt(p.label[pr].to_native()).map(str::to_owned).unwrap_or_else(|| w.map_or(String::new(), |w| format!("{} g", normalize::js::num_text(w))));
        let unit_mg = model::PotencyUnit::from_code(it.thc_unit[row]) == Some(model::PotencyUnit::Mg);
        Ok(CartLine {
            item_id: id, tier, store_id: s.id[sr].to_native(), store: strings.get(s.name[sr].to_native()).to_owned(),
            city: strings.get(s.city[sr].to_native()).to_owned(), state: st, lat: s.lat[sr].to_native(), lon: s.lon[sr].to_native(),
            name: strings.get(it.name[row].to_native()).to_owned(), size, weight_g: w,
            thc_mg: if unit_mg { opt(it.thc[row].to_native()) } else { opt(it.thc_mg[row].to_native()) },
            product_type: ProductType::from_code(it.product_type[row]).map(|t| t.text().to_owned()),
            license: License::from_code(it.license[row]).map(|l| l.text().to_owned()),
            price: p.price(pr), after_tax: None, done: false,
            // As the product page adds them: the regular price when on sale; the store's tax comes from the state file.
            original_price: if tri_of(p.on_sale[pr]) == Some(true) { opt(p.original(pr)) } else { None },
            ..Default::default()
        })
    }

    /// The cart by store with its bill (`billFor`), the stores in the planned order (`Core.trip`), else the order they
    /// were added: count of stores, then each one's id, name, city, latitude, longitude, subtotal, estimated tax, tax
    /// rate (NaN when none), 1 when its prices include tax, 1 when its tax is unknown, total, paid (NaN when not
    /// entered), sale savings, savings against typical prices, and its lines (count, then each one's index, name,
    /// size, price, done); then the whole cart's subtotal, tax, total, paid and the difference (NaN unless every store
    /// has paid), sale savings, typical savings, 1 when some store's tax is unknown, and where the cart goes over a
    /// state's purchase limits (count, then each).
    fn cart_answer(&self) -> Vec<u8> {
        let cart = &self.profile.cart;
        let bill = self.cart_bill();
        let order = self.cart_stores();
        let mut o = Out::ok();
        o.u32(order.len() as u32);
        for id in &order {
            let lines: Vec<(usize, &CartLine)> = cart.iter().enumerate().filter(|(_, l)| l.store_id == *id).collect();
            let Some(b) = bill.stores.iter().find(|b| b.store_id == *id) else { continue };
            let first = lines[0].1;
            o.u32(*id).text(&first.store).text(&first.city).f64(first.lat).f64(first.lon);
            o.f64(b.subtotal).f64(b.tax).f64(nan(b.tax_rate)).u8(u8::from(b.tax_included)).u8(u8::from(b.tax_unknown));
            o.f64(b.total).f64(nan(b.paid)).f64(b.sale_savings).f64(b.typical_savings).u32(lines.len() as u32);
            for (i, l) in lines {
                o.u32(i as u32).text(&l.name).text(&l.size).f64(l.price).u8(u8::from(l.done));
            }
        }
        o.f64(bill.subtotal).f64(bill.tax).f64(bill.total).f64(nan(bill.paid)).f64(nan(bill.difference));
        o.f64(bill.sale_savings).f64(bill.typical_savings).u8(u8::from(bill.tax_unknown));
        let items: Vec<trip::limits::LimitItem> = cart
            .iter()
            .map(|l| trip::limits::LimitItem {
                store_id: l.store_id, store_name: l.store.clone(), state: Some(l.state.clone()),
                product_type: l.product_type.as_deref().and_then(ProductType::from_text), weight_g: l.weight_g, thc_mg: l.thc_mg,
                license: l.license.as_deref().and_then(License::from_text),
            })
            .collect();
        let warnings = trip::limits::cart_warnings(&self.limits(), &items);
        o.u32(warnings.len() as u32);
        for w in &warnings {
            o.text(w);
        }
        o.finish()
    }

    /// The purchase limits: each downloaded state's own (from its file), and the built-in ones for the rest.
    fn limits(&self) -> Vec<trip::limits::Limit> {
        let mut out: Vec<trip::limits::Limit> = Vec::new();
        let mut from_files: HashSet<String> = HashSet::new();
        for f in self.files() {
            let l = trip::limits::limits_in(f);
            if let Some(st) = State::from_code(f.state) {
                from_files.insert(st.usps().to_owned());
            }
            out.extend(l);
        }
        out.extend(trip::limits::LIMITS.iter().filter(|l| !from_files.contains(l.state.as_ref())).cloned());
        out
    }

    fn saved_answer(&self) -> Vec<u8> {
        let mut o = Out::ok();
        o.u32(self.profile.saved.len() as u32);
        for s in &self.profile.saved {
            o.u32(s.id).text(&s.name).text(&s.alert).f64(s.drop_pct).f64(nan(s.last_best)).i64(s.created_at);
        }
        o.finish()
    }

    fn alerts_answer(&self) -> Vec<u8> {
        let mut o = Out::ok();
        o.u32(self.profile.alerts.len() as u32);
        for a in self.profile.alerts.iter().rev() {
            o.text(&a.kind).text(&a.title).text(&a.body).i64(a.at).u8(u8::from(a.read));
        }
        o.finish()
    }

    /// The saved searches to run again, ready to run without the lock (`Phone::prepare`): each with an alert, with
    /// the sort and row limit it wants, or for the digest every one, its five best deals.
    pub fn saved_runs(&self, digest: bool) -> Vec<(u32, Prepared)> {
        self.profile
            .saved
            .iter()
            .filter(|s| digest || !s.alert.is_empty())
            .filter_map(|s| {
                let over = if digest {
                    ("deal_score", 5, true)
                } else {
                    (if s.alert == "new_match" { "distance" } else { "price_per_g" }, 200, false)
                };
                Some((s.id, self.prepare(&s.request, Some(over)).ok()?))
            })
            .collect()
    }

    /// Op 12's answer once the saved searches have run (`ran`): the alerts raised, kept with the profile; gives how
    /// many.
    pub fn alerts_checked(&mut self, results: &HashMap<u32, Value>) -> Result<Vec<u8>, String> {
        let n = self.alerts_checked_count(results)?;
        let mut o = Out::ok();
        o.u32(n);
        Ok(o.finish())
    }

    /// `alerts_checked` as a count, for after an update.
    pub fn alerts_checked_count(&mut self, results: &HashMap<u32, Value>) -> Result<u32, String> {
        let n = self.check_alerts(results);
        self.save_profile()?;
        Ok(n)
    }

    /// Each saved search with an alert, run again (`checkAlerts`): a new low, a drop of its percent, new matches, or
    /// a new cheapest store. Gives how many alerts were raised. One that didn't run is left as it was.
    fn check_alerts(&mut self, results: &HashMap<u32, Value>) -> u32 {
        let value = |i: &Value| i["effPricePerG"].as_f64().or_else(|| i["effPrice"].as_f64()).unwrap_or(f64::INFINITY);
        let unit = |i: &Value| if i["effPricePerG"].is_f64() { "/g" } else { "" };
        let describe = |i: &Value| {
            let w = i["weightG"].as_f64().map_or(String::new(), |w| format!(" ({} g)", normalize::js::num_text(w)));
            let city = i["city"].as_str().map_or(String::new(), |c| format!(", {c}"));
            let per = i["effPricePerG"].as_f64().map_or(String::new(), |p| format!(" ({}/g)", money(p)));
            format!("{}{w} at {}{city}: {}{per}", i["name"].as_str().unwrap_or(""), i["storeName"].as_str().unwrap_or(""), money(i["effPrice"].as_f64().unwrap_or(0.0)))
        };
        let mut raised = 0;
        let now = now_ms();
        for k in 0..self.profile.saved.len() {
            let s = self.profile.saved[k].clone();
            if s.alert.is_empty() {
                continue;
            }
            let Some(result) = results.get(&s.id) else { continue };
            let items = result["items"].as_array().cloned().unwrap_or_default();
            let best = items.iter().min_by(|a, b| value(a).total_cmp(&value(b)));
            let last = s.last_best;
            let (mut new_best, mut new_label, mut seen) = (last, s.last_best_label.clone(), s.seen_keys.clone());
            let mut add = |kind: &str, title: String, body: String| {
                self.profile.alerts.push(Alert { saved_id: s.id, kind: kind.into(), title, body, at: now, read: false });
                raised += 1;
            };
            match (s.alert.as_str(), best) {
                ("new_low", Some(b)) => {
                    if let Some(l) = last
                        && value(b) < l - 0.005
                    {
                        add("new_low", format!("New low for \"{}\": {}{}", s.name, money(value(b)), unit(b)),
                            format!("{}. The lowest before was {}{}.", describe(b), money(l), unit(b)));
                    }
                    if last.is_none_or(|l| value(b) < l) {
                        new_best = Some(value(b));
                    }
                }
                ("drop", Some(b)) => {
                    let pct = if s.drop_pct > 0.0 { s.drop_pct } else { 10.0 };
                    if let Some(l) = last
                        && value(b) <= l * (1.0 - pct / 100.0)
                    {
                        add("drop", format!("\"{}\" dropped {}%", s.name, normalize::js::num_text(normalize::js::round((1.0 - value(b) / l) * 100.0))),
                            format!("{}. It was {}{}.", describe(b), money(l), unit(b)));
                    }
                    new_best = Some(value(b));
                }
                ("new_match", _) => {
                    let keys: Vec<String> = items.iter().map(|i| format!("{}:{}", i["source"].as_str().unwrap_or(""), i["id"])).collect();
                    if !seen.is_empty() {
                        let known: HashSet<&String> = seen.iter().collect();
                        let mut ids = HashSet::new();
                        let fresh: Vec<&Value> = items.iter().zip(&keys).filter(|(_, k)| !known.contains(k)).map(|(i, _)| i).filter(|i| ids.insert(i["id"].to_string())).collect();
                        if !fresh.is_empty() {
                            let mut body: Vec<String> = fresh.iter().take(5).map(|i| describe(i)).collect();
                            if fresh.len() > 5 {
                                body.push(format!("…and {} more", fresh.len() - 5));
                            }
                            add("new_match", format!("{} new for \"{}\"", fresh.len(), s.name), body.join("\n"));
                        }
                    }
                    let mut all = keys;
                    all.extend(seen.iter().cloned());
                    let mut uniq = HashSet::new();
                    seen = all.into_iter().filter(|k| uniq.insert(k.clone())).take(5000).collect();
                }
                ("follow_cheapest", Some(b)) => {
                    let label = b["storeName"].as_str().unwrap_or("").to_owned();
                    if let Some(before) = &s.last_best_label
                        && *before != label
                    {
                        let was = last.map_or(String::new(), |l| format!(" at {}{}", money(l), unit(b)));
                        add("follow_cheapest", format!("Cheapest for \"{}\" is now {label}", s.name), format!("{}. Before it was {before}{was}.", describe(b)));
                    }
                    new_best = Some(value(b));
                    new_label = Some(label);
                }
                _ => {}
            }
            let saved = &mut self.profile.saved[k];
            saved.last_best = new_best;
            saved.last_best_label = new_label;
            saved.seen_keys = seen;
        }
        raised
    }

    /// The trips, newest first: count, then each one's index, time, total, tax, paid (NaN when nothing entered), its
    /// stops (count, then store, city, items joined with "; ", subtotal, tax, paid) and photos (count, then each path);
    /// then each month's spending (count, then month, trips, total, paid).
    fn trips_answer(&self) -> Vec<u8> {
        let mut o = Out::ok();
        let trips = &self.profile.trips;
        o.u32(trips.len() as u32);
        let paid_of = |t: &Trip| {
            let paid: Vec<f64> = t.stops.iter().filter_map(|s| s.paid).collect();
            if paid.is_empty() { f64::NAN } else { paid.iter().sum() }
        };
        for (i, t) in trips.iter().enumerate().rev() {
            let total: f64 = t.stops.iter().map(|s| s.subtotal).sum();
            let tax: f64 = t.stops.iter().map(|s| s.tax).sum();
            o.u32(i as u32).i64(t.at).f64(total).f64(tax).f64(paid_of(t)).u32(t.stops.len() as u32);
            for s in &t.stops {
                o.text(&s.store).text(&s.city).text(&s.items.join("; ")).f64(s.subtotal).f64(s.tax).f64(nan(s.paid));
            }
            o.u32(t.photos.len() as u32);
            for p in &t.photos {
                o.text(p);
            }
        }
        let mut months: Vec<(String, u32, f64, f64, f64)> = Vec::new();
        for t in trips {
            let month = jiff::Timestamp::from_millisecond(t.at).map(|x| x.to_string()[..7].to_owned()).unwrap_or_default();
            let total: f64 = t.stops.iter().map(|s| s.subtotal + s.tax).sum();
            let paid = paid_of(t);
            match months.iter_mut().find(|m| m.0 == month) {
                Some(m) => {
                    m.1 += 1;
                    m.2 += total;
                    m.3 += if paid.is_nan() { 0.0 } else { paid };
                    m.4 += t.saved;
                }
                None => months.push((month, 1, total, if paid.is_nan() { 0.0 } else { paid }, t.saved)),
            }
        }
        months.sort_by(|a, b| b.0.cmp(&a.0));
        o.u32(months.len() as u32);
        for (m, n, total, paid, saved) in &months {
            o.text(m).u32(*n).f64(*total).f64(*paid).f64(*saved);
        }
        o.finish()
    }
}

/// Runs saved searches got ready by `Phone::saved_runs`, with no lock held: each one's result by its id (one that
/// fails is left out).
pub fn ran(runs: Vec<(u32, Prepared)>) -> HashMap<u32, Value> {
    runs.into_iter().filter_map(|(id, p)| Some((id, p.run().ok()?.result.json()))).collect()
}

fn eligibility_label(e: Eligibility) -> &'static str {
    match e.text() {
        "veteran" => "veterans and military",
        "senior" => "seniors",
        "first_time" => "first-time patients",
        "industry" => "industry workers",
        "student" => "students",
        "medical" => "medical card holders",
        other => other,
    }
}

impl Phone {
    /// `Core.suggest`: the request is the typed text. The answer: up to 8 suggestions (count, then each).
    pub fn suggest(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let typed = In::new(request).text()?.to_owned();
        let found = self.kept_now().map_or_else(Vec::new, |k| search::suggest_with(k.file(), k.suggest_index(), &typed, 8));
        let mut o = Out::ok();
        o.u32(found.len() as u32);
        for s in &found {
            o.text(s);
        }
        Ok(o.finish())
    }
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

impl Phone {
    /// `Core.store`: the request is a store id. The answer: name, address line, phone, website, open now (0 closed,
    /// 1 open, 2 unknown), the hours status line, the week's hours (count, lines), license line, services line, flags
    /// (count, lines), sources (count, then source, name, menu link, menu fetched at in ms or i64::MIN, status, note),
    /// deals (count, then title, kind, label, detail, who it's for, days, ends at in ms or i64::MIN), events (count,
    /// then kind, detail, at in ms), latitude, longitude and live menu items.
    pub fn store_page(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let id = In::new(request).u32()?;
        let f = self.file().ok_or("No state is downloaded yet")?;
        let v = search::store_page(f, id, now_ms()).ok_or("That store isn't in this state's file")?;
        let t = |x: &Value| x.as_str().unwrap_or("").to_owned();
        // Times as ms, i64::MIN for none (the file's NO_TIME is the same).
        let ms = |x: &Value| x.as_i64().filter(|&t| t != NO_TIME).unwrap_or(i64::MIN);
        let mut o = Out::ok();
        o.text(&t(&v["name"]));
        let place = [t(&v["address"]), t(&v["city"]), t(&v["zip"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
        o.text(&place).text(&t(&v["phone"])).text(&t(&v["website"]));
        o.u8(match v["openNow"].as_bool() { Some(false) => 0, Some(true) => 1, None => 2 }).text(&t(&v["status"]));
        let week = v["week"].as_array().cloned().unwrap_or_default();
        o.u32(week.len() as u32);
        for w in &week {
            o.text(&t(w));
        }
        let license = [t(&v["licenseType"]), t(&v["licenseNumber"]).chars().take(40).collect()]
            .into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        o.text(&license);
        let services = v["services"].as_array().map(|a| a.iter().map(t).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        o.text(&services);
        let flags = v["flags"].as_array().cloned().unwrap_or_default();
        o.u32(flags.len() as u32);
        for x in &flags {
            o.text(&t(x));
        }
        let sources = v["sources"].as_array().cloned().unwrap_or_default();
        o.u32(sources.len() as u32);
        for x in &sources {
            o.text(&t(&x["source"])).text(&t(&x["name"])).text(&t(&x["url"])).i64(ms(&x["menuFetchedMs"]));
            o.text(&t(&x["menuStatus"])).text(&t(&x["menuNote"]));
        }
        let deals = v["deals"].as_array().cloned().unwrap_or_default();
        o.u32(deals.len() as u32);
        for d in &deals {
            let who: Vec<String> = d["eligibility"].as_array().into_iter().flatten()
                .filter_map(|e| e.as_str())
                .map(|e| Eligibility::from_text(e).map_or_else(|| e.to_owned(), |x| eligibility_label(x).to_owned()))
                .collect();
            let days: Vec<&str> = d["weekdays"].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).filter_map(|x| WEEKDAYS.get(x as usize).copied()).collect();
            o.text(&t(&d["title"])).text(d["kind"].as_str().map_or("", kind_label)).text(&t(&d["discountLabel"])).text(&t(&d["detail"]));
            o.text(&who.join(", ")).text(&days.join(", ")).i64(ms(&d["endsMs"]));
        }
        let events = v["events"].as_array().cloned().unwrap_or_default();
        o.u32(events.len() as u32);
        for e in &events {
            o.text(&t(&e["kind"])).text(&t(&e["detail"])).i64(ms(&e["atMs"]));
        }
        o.f64(v["lat"].as_f64().unwrap_or(f64::NAN)).f64(v["lon"].as_f64().unwrap_or(f64::NAN)).u32(v["menuItems"].as_u64().unwrap_or(0) as u32);
        Ok(o.finish())
    }
}

/// `DEAL_KIND_LABELS`.
fn kind_label(k: &str) -> &str {
    match k {
        "bogo" => "BOGO",
        "bundle" => "Bundle",
        "pct_off" => "% off",
        "dollar_off" => "$ off",
        "loyalty" => "Loyalty",
        "sale" => "Sale",
        other => other,
    }
}

fn source_name(s: &str) -> &str {
    match s {
        "weedmaps" => "Weedmaps",
        "dutchie" => "Dutchie",
        "jane" => "Jane",
        "leafly" => "Leafly",
        "website" => "Store website",
        other => other,
    }
}

/// When a deal runs (`when` in `DealsList`): its days, and "today" or "until Oct 28"; "ongoing" for neither.
fn when(d: &Value, ends: Option<i64>, now: i64) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let mut parts: Vec<String> = Vec::new();
    let days: Vec<usize> = d["weekdays"].as_array().into_iter().flatten().filter_map(|w| w.as_u64()).map(|w| w as usize).collect();
    if !days.is_empty() && days.len() < 7 {
        parts.push(days.iter().filter_map(|&w| DAYS.get(w)).copied().collect::<Vec<_>>().join(", "));
    }
    if let Some(end) = ends {
        // Weedmaps' feed lists the deals running today, each ending at the end of the day.
        if end - now > 36 * 3_600_000 {
            let date = jiff::Timestamp::from_millisecond(end).ok().map(|t| t.to_zoned(jiff::tz::TimeZone::get("America/Chicago").unwrap_or(jiff::tz::TimeZone::UTC)));
            parts.push(date.map_or(String::new(), |z| format!("until {}", z.strftime("%b %-d"))));
        } else {
            parts.push("today".into());
        }
    }
    if parts.is_empty() { "ongoing".into() } else { parts.join(" · ") }
}

/// `endingSoon`: "Ends today", "Ends tomorrow" or "Ends in 3 days" within 3 days (never for Weedmaps' daily feed).
fn ending_soon(ends: Option<i64>, source: &str, now: i64) -> String {
    let Some(end) = ends else { return String::new() };
    let ms = end - now;
    if source == "weedmaps" || ms <= 0 || ms > 3 * DAY_MS {
        return String::new();
    }
    match ms / DAY_MS {
        0 => "Ends today".into(),
        1 => "Ends tomorrow".into(),
        n => format!("Ends in {n} days"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigram_similarity() {
        // pg_trgm: similarity('word', 'words') is 4 shared of 7 trigrams.
        assert!((similarity(&trigrams("word"), &trigrams("words")) - 4.0 / 7.0).abs() < 1e-12);
        assert_eq!(similarity(&trigrams("Blue Dream"), &trigrams("blue dream")), 1.0);
        assert_eq!(dose("Edibles|wyld|gummies|100mg"), "100mg");
    }

    #[test]
    fn deal_words() {
        assert_eq!(ending_soon(Some(DAY_MS + 5), "dutchie", 0), "Ends tomorrow");
        assert_eq!(ending_soon(Some(5), "weedmaps", 0), "");
        assert_eq!(when(&serde_json::json!({ "weekdays": [1, 3] }), None, 0), "Mon, Wed");
        assert_eq!(when(&serde_json::json!({}), None, 0), "ongoing");
    }
}
