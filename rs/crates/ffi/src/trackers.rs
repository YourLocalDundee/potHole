//! Price trackers (PLAN-REWRITE.md "Price trackers (Reports)"): an area, a list of stores, a product or a brand,
//! watched for every price in it. After every update each category's typical (median) and cheapest unit price, items
//! listed and in stock, and items on sale split into real and fake sales are kept for the day, for the whole tracker
//! and each store, and compared with the baseline (the tracker's first day until Reset baseline). A new tracker
//! doesn't start empty: its last 30 days come from the state file's price history.
//!
//! A tracker is the search requests that cover it, one per state, so it takes in a store that opens inside its area
//! on the next update and keeps the history of one that closes. Counting runs with the lock let go, as searches do:
//! `tracker_runs` (lock), `measure` (none), `tracked` (lock).

use crate::phone::{Kept, Phone, Prepared};
use crate::profile::{TrackDay, TrackLine, Tracker};
use crate::wire::{In, Out};
use model::ProductType;
use pack::{tri_of, NONE};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const DAY_MS: i64 = 86_400_000;
/// Days of price history a new tracker starts with.
const BACKFILL_DAYS: i32 = 30;
/// The fake-sale flag (`store::flags`).
const FAKE_SALE: &str = "the \"was\" price";

/// Whether a price row has a flag starting with any of `starts` (`store::flags`' wording).
fn flagged(f: &pack::ArchivedStateFile, pr: usize, starts: &[&str]) -> bool {
    let run = &f.prices.auto_flags[pr];
    (run.start.to_native()..run.start.to_native() + run.len.to_native()).any(|x| {
        let t = f.strings.get(f.flags[x as usize].to_native());
        starts.iter().any(|s| t.starts_with(s))
    })
}

/// Prices far from the state's median ($0.01 placeholders, typos): counted as listed, left out of the prices.
fn outlier(f: &pack::ArchivedStateFile, pr: usize) -> bool {
    flagged(f, pr, &["price per gram is", "price per 100 mg THC is"])
}

fn day_of(ms: i64) -> i32 {
    ms.div_euclid(DAY_MS) as i32
}

/// A day as a time for the screen: noon UTC, so it reads as that date in any US time zone.
fn day_ms(day: i32) -> i64 {
    i64::from(day) * DAY_MS + DAY_MS / 2
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

fn pct(now: f64, then: f64) -> f64 {
    if then > 0.0 && now.is_finite() { (now / then - 1.0) * 100.0 } else { f64::NAN }
}

/// A category's unit: per gram, per 100 mg THC, or each.
fn unit_of(category: &str) -> &'static str {
    match ProductType::from_text(category) {
        Some(ProductType::Flower | ProductType::PreRolls | ProductType::InfusedPreRolls | ProductType::Concentrates | ProductType::VapePens) => "/g",
        Some(ProductType::Edibles | ProductType::Drinks) => "/100 mg",
        _ => " each",
    }
}

fn category(f: &pack::ArchivedStateFile, item: usize) -> String {
    ProductType::from_code(f.items.kind[item]).map_or("Other", ProductType::text).to_owned()
}

/// A matching offer's unit price now: per gram, per 100 mg THC, else the price.
fn unit(h: &search::Hit) -> f64 {
    h.eff_ppg.or(h.eff_per100).unwrap_or(h.eff)
}

/// The price row's price at the end of `day` from its history, as a unit price (scaled as today's is); None before
/// it was first seen.
fn unit_on(f: &pack::ArchivedStateFile, h: &search::Hit, day: i32) -> Option<(f64, bool)> {
    let pr = h.price as usize;
    let now = f.prices.price[pr].to_native();
    if now <= 0.0 {
        return None;
    }
    let run = &f.prices.history[pr];
    let (start, len) = (run.start.to_native() as usize, run.len.to_native() as usize);
    let end = (i64::from(day) + 1) * DAY_MS;
    let i = (start..start + len).rev().find(|&i| f.history_at[i].to_native() < end)?;
    Some((f.history_price[i].to_native() * unit(h) / now, f.history_sale[i] == 2))
}

#[derive(Default)]
struct Acc {
    units: Vec<f64>,
    listed: u32,
    in_stock: u32,
    on_sale: u32,
    fake_sales: u32,
}

fn lines(acc: BTreeMap<(u32, String), Acc>) -> Vec<TrackLine> {
    acc.into_iter()
        .map(|((store_id, category), mut a)| TrackLine {
            store_id,
            category,
            cheapest: a.units.iter().copied().reduce(f64::min).unwrap_or(f64::NAN),
            typical: median(&mut a.units),
            listed: a.listed,
            in_stock: a.in_stock,
            on_sale: a.on_sale,
            fake_sales: a.fake_sales,
        })
        .collect()
}

/// What a tracker's searches matched, counted (`measure`).
pub struct Measured {
    id: u32,
    whole: Vec<TrackLine>,
    stores: Vec<TrackLine>,
    fakes: Vec<String>,
    /// The days before today from price history, for a new tracker.
    past: Vec<TrackDay>,
}

/// A tracker's searches, ready to run without the lock, and whether it's new (its past comes from history).
pub struct Runs {
    id: u32,
    categories: Vec<String>,
    searches: Vec<Prepared>,
    backfill: bool,
}

/// Runs the trackers' searches and counts them, with no lock held. A tracker whose searches all fail is left out.
pub fn measure(runs: Vec<Runs>) -> Vec<Measured> {
    let today = day_of(crate::screens::now_ms());
    runs.into_iter()
        .filter_map(|r| {
            let sets: Vec<(Arc<Kept>, Vec<search::Hit>)> = r.searches.iter().filter_map(|p| p.matches().ok()).collect();
            if sets.is_empty() && !r.searches.is_empty() {
                return None;
            }
            let wanted = |c: &str| r.categories.is_empty() || r.categories.iter().any(|x| x == c);
            let mut acc: BTreeMap<(u32, String), Acc> = BTreeMap::new();
            let mut fakes = Vec::new();
            for (kept, hits) in &sets {
                let f = kept.file();
                let (it, p, s, strings) = (&f.items, &f.prices, &f.stores, &f.strings);
                for h in hits {
                    let (cat, pr) = (category(f, h.item as usize), h.price as usize);
                    if !wanted(&cat) {
                        continue;
                    }
                    let fake = flagged(f, pr, &[FAKE_SALE]);
                    let odd = outlier(f, pr);
                    let sale = tri_of(p.on_sale[pr]) == Some(true);
                    let store_id = s.id[h.store as usize].to_native();
                    for key in [(0, cat.clone()), (store_id, cat.clone())] {
                        let a = acc.entry(key).or_default();
                        if !odd {
                            a.units.push(unit(h));
                        }
                        a.listed += 1;
                        a.in_stock += u32::from(p.stock[pr].to_native() != 0);
                        a.on_sale += u32::from(sale);
                        a.fake_sales += u32::from(fake);
                    }
                    if fake && fakes.len() < 50 {
                        fakes.push(format!(
                            "{} at {}: ${:.2}, \"was\" ${:.2}",
                            strings.get(it.name[h.item as usize].to_native()),
                            strings.get(s.name[h.store as usize].to_native()),
                            p.price[pr].to_native(),
                            p.original[pr].to_native()
                        ));
                    }
                }
            }
            let all = lines(acc);
            let (whole, stores): (Vec<TrackLine>, Vec<TrackLine>) = all.into_iter().partition(|l| l.store_id == 0);
            let mut past = Vec::new();
            if r.backfill {
                for day in today - BACKFILL_DAYS..today {
                    let mut acc: BTreeMap<(u32, String), Acc> = BTreeMap::new();
                    for (kept, hits) in &sets {
                        let f = kept.file();
                        for h in hits {
                            let cat = category(f, h.item as usize);
                            if !wanted(&cat) {
                                continue;
                            }
                            let Some((u, sale)) = unit_on(f, h, day) else { continue };
                            let a = acc.entry((0, cat)).or_default();
                            if !outlier(f, h.price as usize) {
                                a.units.push(u);
                            }
                            a.listed += 1;
                            a.on_sale += u32::from(sale);
                        }
                    }
                    if !acc.is_empty() {
                        past.push(TrackDay { day, lines: lines(acc) });
                    }
                }
            }
            Some(Measured { id: r.id, whole, stores, fakes, past })
        })
        .collect()
}

/// The search request (`Phone::search`'s) for a whole state with these filters.
fn whole_state(state: &str, filter: impl FnOnce(&mut Out)) -> Vec<u8> {
    let mut o = Out::default();
    o.text(state).u8(2).f64(0.0).u32(0).u8(0).u32(0).text("").text("").u32(1);
    filter(&mut o);
    o.finish()
}

impl Phone {
    /// The trackers' searches to run (all of them for `ids` empty), ready to run without the lock.
    pub fn tracker_runs(&self, ids: &[u32]) -> Vec<Runs> {
        self.trackers
            .list
            .iter()
            .filter(|t| ids.is_empty() || ids.contains(&t.id))
            .map(|t| Runs {
                id: t.id,
                categories: t.categories.clone(),
                searches: t.requests.iter().filter_map(|r| self.prepare(r, None).ok()).collect(),
                backfill: t.days.is_empty(),
            })
            .collect()
    }

    /// Keeps the counted numbers as today's (`measure`).
    pub fn tracked(&mut self, measured: Vec<Measured>) -> Result<(), String> {
        let today = day_of(crate::screens::now_ms());
        for m in measured {
            let Some(t) = self.trackers.list.iter_mut().find(|t| t.id == m.id) else { continue };
            if t.days.is_empty() {
                t.days = m.past;
            }
            t.days.retain(|d| d.day != today);
            t.days.push(TrackDay { day: today, lines: m.whole });
            if t.baseline_stores.is_empty() || t.baseline_day == today {
                t.baseline_stores = m.stores.clone();
            }
            t.latest_stores = m.stores;
            t.fakes = m.fakes;
        }
        self.save_trackers()
    }

    /// `Core.trackers` in one go (tests; the phone's call lets go of the lock while it counts). See `trackers_op`.
    pub fn trackers(&mut self, request: &[u8]) -> Result<Vec<u8>, String> {
        match request.first() {
            Some(op @ (2 | 8)) => {
                let id = if *op == 2 { self.tracker_new(request)? } else { self.tracker_add_store(request)? };
                let m = measure(self.tracker_runs(&[id]));
                self.tracked(m)?;
                Ok(self.trackers_answer())
            }
            Some(6) => {
                let m = measure(self.tracker_runs(&[]));
                self.tracked(m)?;
                Ok(self.trackers_answer())
            }
            Some(7) => {
                let (runs, baseline) = self.tracker_items_ask(request)?;
                Ok(tracker_items(runs, baseline))
            }
            _ => self.trackers_op(request),
        }
    }

    /// The ops that don't count anything:
    /// - 1 the trackers (`trackers_answer`);
    /// - 3 one tracker's page (`tracker_page`): its id;
    /// - 4 remove one, 5 reset its baseline to today: its id.
    ///
    /// The ones that count (run by `trackers`, or by the phone's call in steps): 2 make one (`tracker_new`), 6 count
    /// every tracker again (after an update), 7 a tracker's items by biggest change (`tracker_items_ask`), 8 add a store
    /// to a store list (`tracker_add_store`).
    pub fn trackers_op(&mut self, request: &[u8]) -> Result<Vec<u8>, String> {
        let mut r = In::new(request);
        match r.u8()? {
            1 => Ok(self.trackers_answer()),
            3 => self.tracker_page(r.u32()?),
            4 => {
                let id = r.u32()?;
                self.trackers.list.retain(|t| t.id != id);
                self.save_trackers()?;
                Ok(self.trackers_answer())
            }
            5 => {
                let id = r.u32()?;
                let today = day_of(crate::screens::now_ms());
                if let Some(t) = self.trackers.list.iter_mut().find(|t| t.id == id) {
                    t.baseline_day = today;
                    t.baseline_stores = t.latest_stores.clone();
                }
                self.save_trackers()?;
                self.tracker_page(id)
            }
            op => Err(format!("unknown tracker operation {op}")),
        }
    }

    /// Makes a tracker (op 2): its name, kind and what it covers, then the categories (count, then each; none for
    /// every one). Kinds: 0 an area (a search request, as bytes: count then each), 1 stores (count, then each id), 2 a
    /// product (an item id: every store's offers of the same product), 3 a brand (its name, in every state on the
    /// phone). Gives its id; it's counted next.
    pub fn tracker_new(&mut self, request: &[u8]) -> Result<u32, String> {
        let mut r = In::new(request);
        r.u8()?;
        let name = r.text()?.trim().to_owned();
        let mut store_ids = Vec::new();
        let (kind, requests) = match r.u8()? {
            0 => {
                let req: Vec<u8> = (0..r.u32()?).map(|_| r.u8()).collect::<Result<_, _>>()?;
                ("area", vec![req])
            }
            1 => {
                store_ids = (0..r.u32()?).map(|_| r.u32()).collect::<Result<_, _>>()?;
                ("stores", self.store_requests(&store_ids)?)
            }
            2 => {
                let id = r.i64()?;
                let (st, key) = self
                    .files()
                    .find_map(|f| {
                        let row = (0..f.items.id.len()).find(|&i| f.items.id[i].to_native() as i64 == id)?;
                        let k = f.items.product_key[row].to_native();
                        let key = if k == NONE { format!("item:{id}") } else { f.strings.get(k).to_owned() };
                        Some((model::State::from_code(f.state)?.usps().to_owned(), key))
                    })
                    .ok_or("That item isn't in a state on the phone")?;
                ("product", vec![whole_state(&st, |o| {
                    o.text("productKeys").u8(0).u32(1).text(&key);
                })])
            }
            _ => {
                let brand = r.text()?.trim().to_owned();
                let states: Vec<String> = self.files().filter_map(|f| model::State::from_code(f.state)).map(|s| s.usps().to_owned()).collect();
                ("brand", states.iter().map(|st| whole_state(st, |o| {
                    o.text("brands").u8(0).u32(1).text(&brand);
                })).collect())
            }
        };
        let categories: Vec<String> = (0..r.u32()?).map(|_| r.text().map(str::to_owned)).collect::<Result<_, _>>()?;
        if requests.is_empty() {
            return Err("No state is downloaded yet".into());
        }
        self.trackers.next_id += 1;
        let now = crate::screens::now_ms();
        let id = self.trackers.next_id;
        let name = if name.is_empty() { format!("Tracker {id}") } else { name };
        self.trackers.list.push(Tracker { id, name, kind: kind.into(), requests, store_ids, categories, created_at: now, baseline_day: day_of(now), ..Default::default() });
        self.save_trackers()?;
        Ok(id)
    }

    /// One whole-state search per state a store list's stores are in.
    fn store_requests(&self, ids: &[u32]) -> Result<Vec<Vec<u8>>, String> {
        let mut by_state: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for id in ids {
            let st = self.files().find(|f| f.stores.id.iter().any(|x| x.to_native() == *id)).and_then(|f| model::State::from_code(f.state));
            let st = st.ok_or_else(|| format!("store {id} isn't in a state on the phone"))?;
            by_state.entry(st.usps().to_owned()).or_default().push(*id);
        }
        Ok(by_state
            .iter()
            .map(|(st, ids)| {
                whole_state(st, |o| {
                    o.text("storeIds").u8(4).u32(ids.len() as u32);
                    for id in ids {
                        o.u32(*id);
                    }
                })
            })
            .collect())
    }

    /// Adds a store to a store list (op 8): the list's id (0 for a new one, "My stores"), then the store's id. Gives
    /// the list's id; it's counted next.
    pub fn tracker_add_store(&mut self, request: &[u8]) -> Result<u32, String> {
        let mut r = In::new(request);
        r.u8()?;
        let (id, store) = (r.u32()?, r.u32()?);
        if id == 0 {
            let mut make = Out::default();
            make.u8(2).text("My stores").u8(1).u32(1).u32(store).u32(0);
            return self.tracker_new(&make.finish());
        }
        let mut ids = self.trackers.list.iter().find(|t| t.id == id && t.kind == "stores").ok_or("That store list is gone")?.store_ids.clone();
        if !ids.contains(&store) {
            ids.push(store);
        }
        let requests = self.store_requests(&ids)?;
        let t = self.trackers.list.iter_mut().find(|t| t.id == id).ok_or("That store list is gone")?;
        t.store_ids = ids;
        t.requests = requests;
        self.save_trackers()?;
        Ok(id)
    }

    /// The trackers, newest first: count, then each one's id, name, kind, the day it was last counted (ms; 0 for
    /// never), offers in it, and its biggest category move since the baseline (category, percent; "" and NaN for none).
    pub fn trackers_answer(&self) -> Vec<u8> {
        let mut o = Out::ok();
        o.u32(self.trackers.list.len() as u32);
        for t in self.trackers.list.iter().rev() {
            let latest = t.days.last();
            let listed: u32 = latest.map_or(0, |d| d.lines.iter().map(|l| l.listed).sum());
            let moves = self.moves(t);
            // None on the baseline's own day: nothing has moved yet.
            let biggest = moves.iter().filter(|m| m.2.is_finite() && latest.is_some_and(|d| d.day > t.baseline_day)).max_by(|a, b| a.2.abs().total_cmp(&b.2.abs()));
            o.u32(t.id).text(&t.name).text(&t.kind).i64(latest.map_or(0, |d| day_ms(d.day))).u32(listed);
            o.text(biggest.map_or("", |m| m.0.as_str())).f64(biggest.map_or(f64::NAN, |m| m.2));
        }
        o.finish()
    }

    /// Each category's (name, line now, change since the baseline in percent).
    fn moves<'t>(&self, t: &'t Tracker) -> Vec<(String, &'t TrackLine, f64)> {
        let Some(latest) = t.days.last() else { return vec![] };
        let base = t.days.iter().find(|d| d.day >= t.baseline_day).unwrap_or(latest);
        latest
            .lines
            .iter()
            .map(|l| {
                let then = base.lines.iter().find(|b| b.category == l.category).map_or(f64::NAN, |b| b.typical);
                (l.category.clone(), l, pct(l.typical, then))
            })
            .collect()
    }

    /// A store's name and city from the state files.
    fn store_name(&self, id: u32) -> (String, String) {
        for f in self.files() {
            if let Some(i) = (0..f.stores.id.len()).find(|&i| f.stores.id[i].to_native() == id) {
                return (f.strings.get(f.stores.name[i].to_native()).to_owned(), f.strings.get(f.stores.city[i].to_native()).to_owned());
            }
        }
        (format!("Store {id}"), String::new())
    }

    /// A tracker's page (op 3): its name, kind, when it was made, its baseline's day and the last day counted (ms);
    /// the categories, most offers first (count, then each one's name, unit, typical now, typical at the baseline,
    /// change in percent, cheapest, listed, in stock, on sale, fake sales, then its typical price by day: count, then
    /// day (ms) and price); the stores, the biggest rise first (count, then each one's id, name, city, change in
    /// percent, offers); then the fake sales found (count, then each).
    pub fn tracker_page(&self, id: u32) -> Result<Vec<u8>, String> {
        let t = self.trackers.list.iter().find(|t| t.id == id).ok_or("That tracker is gone")?;
        let mut o = Out::ok();
        o.text(&t.name).text(&t.kind).i64(t.created_at).i64(day_ms(t.baseline_day));
        o.i64(t.days.last().map_or(0, |d| day_ms(d.day)));
        let base = t.days.iter().find(|d| d.day >= t.baseline_day);
        let mut moves = self.moves(t);
        moves.sort_by_key(|m| std::cmp::Reverse(m.1.listed));
        o.u32(moves.len() as u32);
        for (cat, l, change) in &moves {
            let then = base.and_then(|b| b.lines.iter().find(|x| &x.category == cat)).map_or(f64::NAN, |x| x.typical);
            o.text(cat).text(unit_of(cat)).f64(l.typical).f64(then).f64(*change).f64(l.cheapest);
            o.u32(l.listed).u32(l.in_stock).u32(l.on_sale).u32(l.fake_sales);
            let series: Vec<(i64, f64)> =
                t.days.iter().filter_map(|d| d.lines.iter().find(|x| &x.category == cat).map(|x| (day_ms(d.day), x.typical))).collect();
            o.u32(series.len() as u32);
            for (day, v) in series {
                o.i64(day).f64(v);
            }
        }
        // Each store's change: its categories' changes, weighted by how many offers each has now.
        let mut stores: HashMap<u32, (f64, f64, u32)> = HashMap::new();
        for l in &t.latest_stores {
            let e = stores.entry(l.store_id).or_insert((0.0, 0.0, 0));
            e.2 += l.listed;
            let then = t.baseline_stores.iter().find(|b| b.store_id == l.store_id && b.category == l.category).map_or(f64::NAN, |b| b.typical);
            let c = pct(l.typical, then);
            if c.is_finite() {
                e.0 += c * f64::from(l.listed);
                e.1 += f64::from(l.listed);
            }
        }
        let mut ranked: Vec<(u32, f64, u32)> = stores.into_iter().map(|(id, (sum, w, n))| (id, if w > 0.0 { sum / w } else { f64::NAN }, n)).collect();
        // The biggest rise first; stores with no baseline yet last.
        ranked.sort_by(|a, b| a.1.is_nan().cmp(&b.1.is_nan()).then(b.1.total_cmp(&a.1)).then(a.0.cmp(&b.0)));
        o.u32(ranked.len() as u32);
        for (sid, change, n) in ranked {
            let (name, city) = self.store_name(sid);
            o.u32(sid).text(&name).text(&city).f64(change).u32(n);
        }
        o.u32(t.fakes.len() as u32);
        for f in &t.fakes {
            o.text(f);
        }
        Ok(o.finish())
    }

    /// Op 7's first step: a tracker's searches and its baseline's day. The request: the tracker's id, a store id (0 for
    /// every store) and a category ("" for every one).
    pub fn tracker_items_ask(&self, request: &[u8]) -> Result<(ItemsAsk, i32), String> {
        let mut r = In::new(request);
        r.u8()?;
        let (id, store, cat) = (r.u32()?, r.u32()?, r.text()?.to_owned());
        let t = self.trackers.list.iter().find(|t| t.id == id).ok_or("That tracker is gone")?;
        let runs = self.tracker_runs(&[id]).pop().ok_or("That tracker is gone")?;
        Ok((ItemsAsk { runs, store, category: cat }, t.baseline_day))
    }
}

/// A tracker's items to list (`tracker_items_ask`).
pub struct ItemsAsk {
    runs: Runs,
    store: u32,
    category: String,
}

/// Op 7's answer, worked out with no lock: the tracker's items in a store or category, the biggest change since the
/// baseline first (count, then each one's name, store, category, unit, unit price now, then (NaN when it wasn't
/// listed yet) and change in percent); up to 300.
pub fn tracker_items(ask: ItemsAsk, baseline: i32) -> Vec<u8> {
    let wanted = |c: &str| (ask.category.is_empty() || ask.category == c) && (ask.runs.categories.is_empty() || ask.runs.categories.iter().any(|x| x == c));
    let mut rows: Vec<(String, String, String, f64, f64, f64)> = Vec::new();
    for p in &ask.runs.searches {
        let Ok((kept, hits)) = p.matches() else { continue };
        let f = kept.file();
        for h in &hits {
            let cat = category(f, h.item as usize);
            if !wanted(&cat) || (ask.store != 0 && f.stores.id[h.store as usize].to_native() != ask.store) || outlier(f, h.price as usize) {
                continue;
            }
            let then = unit_on(f, h, baseline).map_or(f64::NAN, |x| x.0);
            let now = unit(h);
            rows.push((
                f.strings.get(f.items.name[h.item as usize].to_native()).to_owned(),
                f.strings.get(f.stores.name[h.store as usize].to_native()).to_owned(),
                cat,
                now,
                then,
                pct(now, then),
            ));
        }
    }
    // The biggest change either way first; new ones (no baseline price) last.
    rows.sort_by(|a, b| a.5.is_nan().cmp(&b.5.is_nan()).then(b.5.abs().total_cmp(&a.5.abs())));
    let mut o = Out::ok();
    let shown = rows.len().min(300);
    o.u32(shown as u32);
    for (name, store, cat, now, then, change) in rows.into_iter().take(shown) {
        o.text(&name).text(&store).text(&cat).text(unit_of(&cat)).f64(now).f64(then).f64(change);
    }
    o.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn tulsa_request() -> Vec<u8> {
        let mut req = Out::default();
        req.text("").u8(0).f64(36.154).f64(-95.9928).f64(10.0).u32(0).u8(0).u32(50).text("").text("").u32(0);
        req.finish()
    }

    /// Price trackers on a real state file (`POTHOLE_TEST_PACK`): an area around Tulsa, one product and one brand; each
    /// starts with its past days from the price history; after the prices fall 10% (the file swapped as an update
    /// would) the area shows each category about 10% down from a baseline set the day before, every store ranked,
    /// and its items by biggest change.
    #[test]
    fn trackers_on_a_real_file() {
        let Some(file) = std::env::var_os("POTHOLE_TEST_PACK") else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        phone.import(Path::new(&file)).unwrap();

        let req = tulsa_request();
        let mut make = Out::default();
        make.u8(2).text("Tulsa").u8(0).u32(req.len() as u32);
        for b in &req {
            make.u8(*b);
        }
        make.u32(0);
        let t = std::time::Instant::now();
        let list = phone.trackers(&make.finish()).unwrap();
        eprintln!("area tracker made in {:.2} s", t.elapsed().as_secs_f64());
        let mut l = In::new(&list).skip_ok();
        assert_eq!(l.u32().unwrap(), 1);
        let area = phone.trackers.list[0].clone();
        eprintln!("{} days; today: {:?}", area.days.len(), area.days.last().unwrap().lines.iter().map(|l| (&l.category, l.typical, l.listed)).collect::<Vec<_>>());
        assert!(area.days.len() > 1, "its past days come from the price history");
        let flower = area.days.last().unwrap().lines.iter().find(|l| l.category == "Flower").unwrap();
        assert!(flower.listed > 100 && flower.typical > 1.0 && flower.cheapest <= flower.typical);
        let flower_today = flower.typical;
        assert!(!area.latest_stores.is_empty());

        // A product (the first Flower item in the area) and a brand, over the whole state.
        let item = phone.prepare(&req, Some(("price_per_g", 1, false))).unwrap().run().unwrap().result.rows[0].id as i64;
        phone.trackers(&Out::default().u8(2).text("").u8(2).i64(item).u32(0).finish()).unwrap();
        phone.trackers(&Out::default().u8(2).text("Kind Love").u8(3).text("Kind Love").u32(1).text("Flower").finish()).unwrap();
        assert_eq!(phone.trackers.list.len(), 3);
        for t in &phone.trackers.list {
            let listed: u32 = t.days.last().map_or(0, |d| d.lines.iter().map(|l| l.listed).sum());
            eprintln!("{} ({}): {listed} offers, categories {:?}", t.name, t.kind, t.days.last().map(|d| d.lines.iter().map(|l| l.category.clone()).collect::<Vec<_>>()));
            assert!(listed > 0, "{} counts something", t.name);
        }
        let brand = &phone.trackers.list[2];
        assert!(brand.days.last().unwrap().lines.iter().all(|l| l.category == "Flower"), "only the categories asked for");

        // Prices fall 10%, and the baseline is yesterday's.
        let raw = std::fs::read(&file).unwrap();
        let base = if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) { zstd::decode_all(&raw[..]).unwrap() } else { raw };
        let bytes = pack::aligned(&base);
        let mut f: pack::StateFile = rkyv::deserialize::<_, rkyv::rancor::Error>(pack::open(&bytes).unwrap()).unwrap();
        for p in f.prices.price.iter_mut().chain(f.prices.price_per_g.iter_mut()).chain(f.prices.price_per_100mg.iter_mut()) {
            *p *= 0.9;
        }
        let cheaper = dir.path().join("cheaper.pack");
        std::fs::write(&cheaper, pack::write(&f).unwrap()).unwrap();
        phone.import(&cheaper).unwrap();
        let id = phone.trackers.list[0].id;
        let today = day_of(crate::screens::now_ms());
        let t0 = &mut phone.trackers.list[0];
        t0.baseline_day = today - 1;
        let yesterday = t0.days.iter().find(|d| d.day == today - 1).cloned().unwrap();
        let flower_yesterday = yesterday.lines.iter().find(|l| l.category == "Flower").map(|l| l.typical);
        // Yesterday's stores as the baseline's.
        t0.baseline_stores = t0.latest_stores.clone();
        assert!(!yesterday.lines.is_empty());
        phone.trackers(&[6]).unwrap();

        let page = phone.trackers(&Out::default().u8(3).u32(id).finish()).unwrap();
        let mut a = In::new(&page).skip_ok();
        let (name, kind) = (a.text().unwrap().to_owned(), a.text().unwrap().to_owned());
        let (_made, _base, _last) = (a.i64().unwrap(), a.i64().unwrap(), a.i64().unwrap());
        assert_eq!((name.as_str(), kind.as_str()), ("Tulsa", "area"));
        let n = a.u32().unwrap();
        for _ in 0..n {
            let (cat, unit) = (a.text().unwrap().to_owned(), a.text().unwrap().to_owned());
            let (now, then, change, cheapest) = (a.f64().unwrap(), a.f64().unwrap(), a.f64().unwrap(), a.f64().unwrap());
            let (listed, _stock, _sale, _fake) = (a.u32().unwrap(), a.u32().unwrap(), a.u32().unwrap(), a.u32().unwrap());
            let points = a.u32().unwrap();
            for _ in 0..points {
                a.i64().unwrap();
                a.f64().unwrap();
            }
            eprintln!("  {cat}: {now:.2}{unit} (was {then:.2}), {change:+.1}%, cheapest {cheapest:.2}, {listed} offers, {points} days");
            if cat == "Flower" {
                // Now is today's file less 10%; then is yesterday's line, from the price history (which moves day to
                // day on a real file, so the change is measured against it, not taken to be 10%).
                assert!((now / (flower_today * 0.9) - 1.0).abs() < 0.02, "flower now {now}, today before the cut {flower_today}");
                let then_was = flower_yesterday.expect("a flower line yesterday");
                assert!((then - then_was).abs() < 0.01, "flower then {then}, yesterday {then_was}");
                assert!((change - (now / then - 1.0) * 100.0).abs() < 0.1, "the change is now against then: {change}");
            }
        }
        let stores = a.u32().unwrap();
        assert!(stores > 0);
        // Every price fell 10%, so nearly every store does. Not all: an item cut below the area request's $1 floor
        // leaves the count, which can lift a store's median (a store of mostly ~$1 gear came out +2.2%).
        let mut fell = 0;
        for n in 0..stores {
            let (sid, sname, _city, schange, _offers) = (a.u32().unwrap(), a.text().unwrap().to_owned(), a.text().unwrap().to_owned(), a.f64().unwrap(), a.u32().unwrap());
            if n == 0 {
                eprintln!("{stores} stores; the biggest rise {sid} {sname} {schange:+.1}%");
            }
            fell += u32::from(schange < -5.0);
        }
        assert!(fell * 10 >= stores * 9, "{fell} of {stores} stores fell");

        let items = phone.trackers(&Out::default().u8(7).u32(id).u32(0).text("Flower").finish()).unwrap();
        let mut it = In::new(&items).skip_ok();
        let n = it.u32().unwrap();
        let (iname, istore, icat, iunit) = (it.text().unwrap().to_owned(), it.text().unwrap().to_owned(), it.text().unwrap().to_owned(), it.text().unwrap().to_owned());
        let (inow, ithen, ichange) = (it.f64().unwrap(), it.f64().unwrap(), it.f64().unwrap());
        eprintln!("{n} items; first {iname} at {istore}: {inow:.2}{iunit} was {ithen:.2} ({ichange:+.1}%)");
        assert!(n > 0 && icat == "Flower" && ichange.is_finite());

        // A store list from two stores, made one at a time as the map's pins do.
        let mut stores: Vec<u32> = phone.trackers.list[0].latest_stores.iter().map(|l| l.store_id).collect();
        stores.dedup();
        phone.trackers(&Out::default().u8(8).u32(0).u32(stores[0]).finish()).unwrap();
        let list_id = phone.trackers.list.last().unwrap().id;
        phone.trackers(&Out::default().u8(8).u32(list_id).u32(stores[1]).finish()).unwrap();
        let list = phone.trackers.list.last().unwrap();
        assert_eq!((list.kind.as_str(), list.store_ids.len()), ("stores", 2));
        let mut seen: Vec<u32> = list.latest_stores.iter().map(|l| l.store_id).collect();
        seen.dedup();
        assert_eq!(seen.len(), 2, "both stores counted");

        // Kept across a restart.
        let again = Phone::open(dir.path()).unwrap();
        assert_eq!(again.trackers.list.len(), 4);
    }
}
