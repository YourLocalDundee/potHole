//! Random accuracy checks (`src/server/accuracy.ts`): once a day, 10 random stores (mostly in Joseph's states), each menu
//! fetched fresh from its source and compared item by item with potHole's copy; and 1 random town, the stores Weedmaps
//! lists there against the ones potHole has. An item the source changed after potHole's copy isn't counted against it.

use crate::schedule::CORE_STATES;
use crate::{Store, View};
use futures_util::StreamExt;
use model::{AccuracyCheck, License, Source, Time};
use net::Net;
use normalize::js::num_text;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const STORES_PER_DAY: usize = 10;
/// Mismatches kept per check, for the Data screen.
const SAMPLES: usize = 12;
/// Fewer comparable items than this and the store isn't scored.
const MIN_COMPARED: u32 = 20;

/// A small random number source (xorshift), seeded from the clock: the checks only need to be spread out.
struct Random(u64);

impl Random {
    fn new(seed: i64) -> Random {
        Random((seed as u64) | 1)
    }

    /// A number in [0, 1).
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The raw store a source's menu fetch needs, from what the store keeps of its listing.
fn raw_store(source: Source, sid: &str, slug: &str, license: Option<License>) -> Value {
    let med = matches!(license, Some(License::Medical | License::Hybrid));
    let rec = matches!(license, Some(License::Recreational | License::Hybrid));
    match source {
        Source::Dutchie => json!({ "id": sid, "cName": slug, "medicalDispensary": med, "recDispensary": rec }),
        Source::Jane => json!({ "objectID": sid, "url_slug": slug, "medical": med, "recreational": rec }),
        _ => json!({ "id": sid, "slug": slug }),
    }
}

async fn fresh_menu(net: &Net, source: Source, slug: &str, raw: &Value) -> Result<Vec<sources::NormalizedItem>, String> {
    match source {
        Source::Weedmaps => {
            let (items, _) = sources::weedmaps::fetch_menu(net, slug).await.map_err(|e| e.to_string())?;
            Ok(items.iter().map(|i| sources::weedmaps::normalize_item(i, slug, None)).collect())
        }
        Source::Dutchie => {
            let products = sources::dutchie::fetch_menu(net, raw, None).await.map_err(|e| e.to_string())?;
            Ok(products.iter().flat_map(|p| sources::dutchie::normalize_item(p, raw, None)).collect())
        }
        Source::Leafly => {
            let items = sources::leafly::fetch_menu_items(net, slug, 0.0).await.map_err(|e| e.to_string())?;
            Ok(items.iter().map(|i| sources::leafly::normalize_item(i, slug, None)).collect())
        }
        _ => {
            let search = sources::jane::settings(net).await.map_err(|e| e.to_string())?;
            let products = sources::jane::fetch_menu(net, &search, raw).await.map_err(|e| e.to_string())?;
            Ok(products.iter().map(|p| sources::jane::normalize_item(p, raw, None)).collect())
        }
    }
}

struct Ours {
    name: String,
    price: f64,
    original: Option<f64>,
    weight: Option<f64>,
    label: Option<String>,
}

fn size(w: Option<f64>, label: Option<&str>) -> String {
    match w.filter(|w| *w != 0.0) {
        Some(w) => format!("{} g", num_text(w)),
        None => label.unwrap_or("").to_owned(),
    }
}

/// One store: potHole's menu against a fresh copy from the same source.
pub async fn check_store(net: &Net, store: &Store, store_id: u32, source: Source, sid: &str, now: Time) -> Result<String, String> {
    let e = |e: crate::Error| e.to_string();
    let (ours, fetched_at, slug, raw, label) = {
        let r = store.read().map_err(e)?;
        let l = r.store_source(source, sid).map_err(e)?.ok_or("listing is gone")?;
        let slug = r.opt_text(l.slug).map_err(e)?.unwrap_or_default();
        let mut ours = HashMap::new();
        for (key, it) in r.items_of_source(store_id, source).map_err(e)? {
            if it.removed_at.is_some() {
                continue;
            }
            let item_sid = crate::item_key_parts(&key).map(|p| p.2).unwrap_or_default();
            let name = r.text(it.name).map_err(e)?.unwrap_or_default();
            for p in r.prices_of(&key).map_err(e)? {
                ours.insert(format!("{item_sid}|{}", p.tier), Ours {
                    name: name.clone(), price: p.price, original: p.original_price, weight: p.weight_g, label: r.opt_text(p.label).map_err(e)?,
                });
            }
        }
        let st = r.store(store_id).map_err(e)?.ok_or("store is gone")?;
        let label = format!("{}{}", r.text(st.name).map_err(e)?.unwrap_or_default(), st.state.map_or(String::new(), |s| format!(", {s}")));
        (ours, l.menu_fetched_at.unwrap_or(Time(0)), slug.clone(), raw_store(source, sid, &slug, l.license), label)
    };
    let theirs = fresh_menu(net, source, &slug, &raw).await?;
    let (mut matched, mut changed) = (0u32, 0u32);
    let (mut missing, mut extra, mut price, mut sales) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    // Against the live menu now, whatever changed when: the price a shopper sees at the store against potHole's.
    let (mut same_now, mut differ_now) = (0u32, 0u32);
    let mut differ_samples = Vec::new();
    let regular = |price: f64, original: Option<f64>| original.filter(|o| *o > price).unwrap_or(price);
    for it in &theirs {
        // Changed at the source after potHole's copy: not potHole's mistake.
        let later = it.source_updated_at.as_str().and_then(crate::save::parse_time).is_some_and(|t| t.0 > fetched_at.0);
        for p in &it.prices {
            let key = format!("{}|{}", it.source_item_id, p.tier);
            seen.insert(key.clone());
            let label = p.label.as_str();
            if let Some(o) = ours.get(&key) {
                if (o.price - p.price).abs() <= 0.01 {
                    same_now += 1;
                } else {
                    differ_now += 1;
                    if differ_samples.len() < 3 {
                        differ_samples.push(format!("{} {}: potHole ${} live ${}", it.name, size(p.weight_g, label), num_text(o.price), num_text(p.price)));
                    }
                }
            }
            if later {
                changed += 1;
                continue;
            }
            let Some(o) = ours.get(&key) else {
                extra.push(format!("{} {} ${}", it.name, size(p.weight_g, label), num_text(p.price)));
                continue;
            };
            // Same regular price, only the sale differs: a sale started or ended since potHole's copy.
            let differs = (o.price - p.price).abs() > 0.01 || (o.original.unwrap_or(0.0) - p.original_price.unwrap_or(0.0)).abs() > 0.01;
            if differs && (regular(o.price, o.original) - regular(p.price, p.original_price)).abs() <= 0.01 {
                changed += 1;
                sales.push(format!(
                    "{} {}: potHole ${}, {} ${} (regular ${})",
                    it.name, size(p.weight_g, label), num_text(o.price), source.text(), num_text(p.price), num_text(regular(p.price, p.original_price))
                ));
            } else if differs {
                let was = |x: Option<f64>| x.filter(|v| *v != 0.0).map_or(String::new(), |v| format!(" (was ${})", num_text(v)));
                price.push(format!(
                    "{} {}: potHole ${}{}, {} ${}{}",
                    it.name, size(p.weight_g, label), num_text(o.price), was(o.original), source.text(), num_text(p.price), was(p.original_price)
                ));
            } else {
                matched += 1;
            }
        }
    }
    for (key, o) in &ours {
        if !seen.contains(key) {
            missing.push(format!("{} {} ${}", o.name, size(o.weight, o.label.as_deref()), num_text(o.price)));
        }
    }
    // A store that changed most of its menu since potHole's copy also took items off in that time, so items gone from
    // it are its change too.
    let mostly_changed = f64::from(changed) > 0.5 * seen.len() as f64;
    let mismatches = if mostly_changed { 0 } else { missing.len() as u32 } + extra.len() as u32 + price.len() as u32;
    let score = (matched + mismatches >= MIN_COMPARED).then(|| normalize::js::round(1000.0 * f64::from(matched) / f64::from(matched + mismatches)) / 10.0);
    let take = |v: &[String]| v.iter().take(SAMPLES).cloned().collect::<Vec<_>>();
    let samples = json!({
        "missing": take(&missing), "extra": take(&extra), "price": take(&price), "sales": take(&sales),
        "salesChanged": sales.len(), "mostlyChanged": mostly_changed,
        "menuAgeHours": normalize::js::round((now.0 - fetched_at.0) as f64 / 360_000.0) / 10.0,
    });
    let mut w = store.write().map_err(e)?;
    let check = AccuracyCheck {
        checked_at: now, kind: w.string("store").map_err(e)?, source, store_id: Some(store_id), label: w.string(&label).map_err(e)?,
        matched, missing: missing.len() as u32, extra: extra.len() as u32, price_diff: price.len() as u32, changed, score,
        samples: w.string(&samples.to_string()).map_err(e)?,
    };
    w.add_accuracy_check(&check).map_err(e)?;
    w.commit().map_err(e)?;
    let live = theirs.iter().map(|i| i.prices.len()).sum::<usize>();
    Ok(format!(
        "{label} ({}): {matched} match, {} gone, {} new, {} price, {changed} changed since | now: {same_now} same, {differ_now} differ, {} live not in potHole, {} in potHole not live, {live} live, menu {:.1} h old | {}",
        source.text(), missing.len(), extra.len(), price.len(),
        live - (same_now + differ_now) as usize, missing.len(),
        (now.0 - fetched_at.0) as f64 / 3_600_000.0, differ_samples.join("; ")
    ))
}

/// One town: the stores Weedmaps lists within about 4 miles of a random town against the ones potHole has there. The
/// town is in Joseph's states, or in `states` when given.
pub async fn check_town(net: &Net, store: &Store, rnd_seed: i64, now: Time, states: Option<&[model::State]>) -> Result<Option<String>, String> {
    let e = |e: crate::Error| e.to_string();
    let (town, have) = {
        let r = store.read().map_err(e)?;
        let mut towns: HashMap<(String, String), (f64, f64, usize)> = HashMap::new();
        let list: Vec<model::State> = states.map_or_else(|| CORE_STATES.iter().filter_map(|c| model::State::parse(c)).collect(), <[_]>::to_vec);
        for st in list {
            let code = st.usps();
            for id in r.stores_in(st).map_err(e)? {
                let Some(s) = r.store(id).map_err(e)? else { continue };
                if !r.sources_of(id).map_err(e)?.iter().any(|(_, l)| l.source == Source::Weedmaps) {
                    continue;
                }
                let Some(city) = r.opt_text(s.city).map_err(e)? else { continue };
                let t = towns.entry((city, code.to_owned())).or_insert((0.0, 0.0, 0));
                t.0 += f64::from(s.lat_e6) / 1e6;
                t.1 += f64::from(s.lon_e6) / 1e6;
                t.2 += 1;
            }
        }
        let mut list: Vec<_> = towns.into_iter().collect();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        if list.is_empty() {
            return Ok(None);
        }
        let pick = (Random::new(rnd_seed).next() * list.len() as f64) as usize;
        let ((city, st), (lat, lon, n)) = list.swap_remove(pick.min(list.len() - 1));
        let (lat, lon) = (lat / n as f64, lon / n as f64);
        let d = 0.06;
        let bbox = sources::Bbox { min_lat: lat - d, min_lon: lon - d, max_lat: lat + d, max_lon: lon + d };
        let have: Vec<(String, String)> = r
            .listings_of(Source::Weedmaps)
            .map_err(e)?
            .into_iter()
            .filter(|(_, l)| l.missing_count == 0 && l.lat.zip(l.lon).is_some_and(|(a, o)| a >= bbox.min_lat && a <= bbox.max_lat && o >= bbox.min_lon && o <= bbox.max_lon))
            .map(|(sid, l)| (sid, r.opt_text(l.name).ok().flatten().unwrap_or_default()))
            .collect();
        ((city, st, bbox), have)
    };
    let (city, st, bbox) = town;
    let listed = sources::weedmaps::list_stores(net, &bbox).await.map_err(|e| e.to_string())?;
    let inside: Vec<&Value> = listed
        .iter()
        .filter(|l| {
            let (a, o) = (normalize::js::number_of(l.get("latitude")), normalize::js::number_of(l.get("longitude")));
            a >= bbox.min_lat && a <= bbox.max_lat && o >= bbox.min_lon && o <= bbox.max_lon
        })
        .collect();
    let have_ids: HashSet<&str> = have.iter().map(|(id, _)| id.as_str()).collect();
    let listed_ids: HashSet<String> = inside.iter().map(|l| normalize::js::string_of(l.get("id"))).collect();
    let missing_stores: Vec<String> = inside.iter().filter(|l| !have_ids.contains(normalize::js::string_of(l.get("id")).as_str())).map(|l| normalize::js::string_of(l.get("name"))).collect();
    let extra_stores: Vec<String> = have.iter().filter(|(id, _)| !listed_ids.contains(id)).map(|(_, n)| n.clone()).collect();
    let matched = (inside.len() - missing_stores.len()) as u32;
    let total = matched + missing_stores.len() as u32 + extra_stores.len() as u32;
    let label = format!("{city}, {st}");
    let mut w = store.write().map_err(e)?;
    let check = AccuracyCheck {
        checked_at: now, kind: w.string("town").map_err(e)?, source: Source::Weedmaps, store_id: None, label: w.string(&label).map_err(e)?,
        matched, missing: extra_stores.len() as u32, extra: missing_stores.len() as u32, price_diff: 0, changed: 0,
        score: (total > 0).then(|| normalize::js::round(1000.0 * f64::from(matched) / f64::from(total)) / 10.0),
        samples: w.string(&json!({
            "missing": extra_stores.iter().take(SAMPLES).collect::<Vec<_>>(),
            "extra": missing_stores.iter().take(SAMPLES).collect::<Vec<_>>(), "price": [],
        }).to_string()).map_err(e)?,
    };
    w.add_accuracy_check(&check).map_err(e)?;
    w.commit().map_err(e)?;
    Ok(Some(format!(
        "{label}: {matched} stores match, {} listed on Weedmaps but not in potHole, {} in potHole but no longer listed",
        missing_stores.len(), extra_stores.len()
    )))
}

/// Today's checks: stores with a fresh menu from Dutchie, Weedmaps or Jane (Joseph's states four times as likely), then
/// a town. With `states`, only stores in those states.
pub async fn run_checks(net: &Net, store: &Store, now: Time, states: Option<&[model::State]>, log: &(dyn Fn(&str) + Sync)) -> Result<(), String> {
    let e = |e: crate::Error| e.to_string();
    let mut rnd = Random::new(now.0);
    let picks: Vec<(f64, u32, Source, String)> = {
        let r = store.read().map_err(e)?;
        let mut out = Vec::new();
        for source in [Source::Weedmaps, Source::Dutchie] {
            for (sid, l) in r.listings_of(source).map_err(e)? {
                if r.opt_text(l.menu_status).map_err(e)?.as_deref() != Some("fresh") {
                    continue;
                }
                if !r.items_of_source(l.store_id, source).map_err(e)?.iter().any(|(_, i)| i.removed_at.is_none()) {
                    continue;
                }
                let state = r.store(l.store_id).map_err(e)?.and_then(|s| s.state);
                if states.is_some_and(|list| !state.is_some_and(|st| list.contains(&st))) {
                    continue;
                }
                let core = state.is_some_and(|s| CORE_STATES.contains(&s.usps()));
                out.push((rnd.next() * if core { 1.0 } else { 4.0 }, l.store_id, source, sid));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.truncate(STORES_PER_DAY);
        out
    };
    for (_, store_id, source, sid) in picks {
        match check_store(net, store, store_id, source, &sid, now).await {
            Ok(line) => log(&format!("accuracy: {line}")),
            Err(err) => log(&format!("accuracy: store {store_id} ({}) couldn't be fetched: {err}", source.text())),
        }
    }
    match check_town(net, store, now.0 ^ 0x5DEECE66D, now, states).await {
        Ok(Some(line)) => log(&format!("accuracy: {line}")),
        Ok(None) => {}
        Err(err) => log(&format!("accuracy: town check failed: {err}")),
    }
    Ok(())
}

/// The county a spot is in, from the Census Bureau's geocoder (free, no key): "Tulsa County".
async fn county_of(net: &Net, lat: f64, lon: f64) -> Result<String, String> {
    let url = format!(
        "https://geocoding.geo.census.gov/geocoder/geographies/coordinates?x={lon:.5}&y={lat:.5}&benchmark=Public_AR_Current&vintage=Current_Current&layers=Counties&format=json"
    );
    let v = net.get(&url, std::time::Duration::from_millis(300)).await.map_err(|e| e.to_string())?.json().map_err(|e| e.to_string())?;
    v.pointer("/result/geographies/Counties/0/NAME").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| "no county".to_owned())
}

/// Random stores across the country (`pothole-cli county-check`): in each lower-48 state with stores, one random store
/// in each of `counties` random counties, its menu fetched fresh from its source and compared with potHole's copy as
/// the daily checks do (`check_store`, saved with them). Returns one line a store, tab separated: state, county,
/// source, then check_store's line or the error.
pub async fn county_check(net: &Net, store: &Store, counties: usize, all_states: bool, seed: i64, now: Time, log: &(dyn Fn(&str) + Sync)) -> Result<(), String> {
    let e = |e: crate::Error| e.to_string();
    let mut rnd = Random::new(seed);
    // Per state: (random key, store id, source, source's store id, lat, lon), one listing a store.
    let mut by_state: std::collections::BTreeMap<String, Vec<(f64, u32, Source, String, f64, f64)>> = Default::default();
    {
        let r = store.read().map_err(e)?;
        let mut taken = HashSet::new();
        let mut all = Vec::new();
        for source in [Source::Dutchie, Source::Weedmaps, Source::Leafly] {
            for (sid, l) in r.listings_of(source).map_err(e)? {
                if r.opt_text(l.menu_status).map_err(e)?.as_deref() != Some("fresh") {
                    continue;
                }
                if !r.items_of_source(l.store_id, source).map_err(e)?.iter().any(|(_, i)| i.removed_at.is_none()) {
                    continue;
                }
                all.push((rnd.next(), l.store_id, source, sid));
            }
        }
        // A store listed by several sources is checked once, against a random one of them.
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (k, id, source, sid) in all {
            if !taken.insert(id) {
                continue;
            }
            let Some(st) = r.store(id).map_err(e)? else { continue };
            let Some(state) = st.state else { continue };
            // Alaska and Hawaii with `all_states`; DC isn't a state.
            if state.usps() == "DC" || (!all_states && ["AK", "HI"].contains(&state.usps())) {
                continue;
            }
            by_state.entry(state.usps().to_owned()).or_default().push((k, id, source, sid, f64::from(st.lat_e6) / 1e6, f64::from(st.lon_e6) / 1e6));
        }
    }
    for (state, mut list) in by_state {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut seen_counties = HashSet::new();
        let mut looked = 0;
        for (_, id, source, sid, lat, lon) in list {
            if seen_counties.len() >= counties || looked >= 60 {
                break;
            }
            looked += 1;
            let county = match county_of(net, lat, lon).await {
                Ok(c) => c,
                Err(_) => continue,
            };
            if !seen_counties.insert(county.clone()) {
                continue;
            }
            let line = match check_store(net, store, id, source, &sid, now).await {
                Ok(l) => l,
                Err(err) => format!("store {id}: couldn't be fetched: {err}"),
            };
            log(&format!("{state}	{county}	{}	{id}	{line}", source.text()));
        }
    }
    Ok(())
}

/// Pace test (`pothole-cli pace`): `per` random stores of `source` with a fresh menu, anywhere, read at each pace in
/// turn (ms between requests), `POTHOLE_STORES_AT_ONCE` at a time as a refresh does; one line a pace: stores, ok,
/// failed, items, seconds a store, requests, requests asked again after a 429 or 5xx, the first failures.
pub async fn pace_test(net: &Net, store: &Store, source: Source, per: usize, paces: &[u64], seed: i64, log: &(dyn Fn(&str) + Sync)) -> Result<(), String> {
    let e = |e: crate::Error| e.to_string();
    let mut rnd = Random::new(seed);
    let mut list = Vec::new();
    {
        let r = store.read().map_err(e)?;
        for (sid, l) in r.listings_of(source).map_err(e)? {
            if r.opt_text(l.menu_status).map_err(e)?.as_deref() != Some("fresh") {
                continue;
            }
            let slug = r.opt_text(l.slug).map_err(e)?.unwrap_or_default();
            list.push((rnd.next(), raw_store(source, &sid, &slug, l.license), slug));
        }
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    log(&format!("{} {} stores with a fresh menu", list.len(), source.text()));
    let mut next = list.into_iter();
    for &ms in paces {
        match source {
            Source::Dutchie => sources::dutchie::set_pace_ms(ms),
            Source::Weedmaps => sources::weedmaps::set_pace_ms(ms),
            Source::Leafly => sources::leafly::set_pace_ms(ms),
            _ => return Err(format!("no pace test for {}", source.text())),
        }
        let t = std::time::Instant::now();
        let before: (u64, f64) = net.answer_times().values().fold((0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        let retried_before = net.retried();
        let (mut ok, mut failed, mut items) = (0usize, Vec::new(), 0usize);
        let batch: Vec<_> = next.by_ref().take(per).collect();
        // Each store on one lane of its site, as a refresh reads it (only Leafly can have two).
        let site = match source {
            Source::Leafly => "https://leafly.com/",
            Source::Weedmaps => "https://weedmaps.com/",
            _ => "https://dutchie.com/",
        };
        let reads: Vec<_> = batch.iter().map(|(_, raw, slug)| async move { (slug, net.on_lane(site, fresh_menu(net, source, slug, raw)).await) }).collect();
        let at_once = crate::run::stores_at_once();
        let mut each = futures_util::stream::iter(reads).buffered(at_once);
        while let Some((slug, got)) = each.next().await {
            match got {
                Ok(m) => {
                    ok += 1;
                    items += m.len();
                }
                Err(err) => failed.push(format!("{slug}: {err}")),
            }
        }
        drop(each);
        let done = ok + failed.len();
        let after: (u64, f64) = net.answer_times().values().fold((0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        let (reqs, answer_s) = (after.0 - before.0, after.1 - before.1);
        let all_s = t.elapsed().as_secs_f64();
        log(&format!(
            "{ms} ms, {at_once} at once: {done} stores, {ok} ok, {} failed, {items} items, {:.1} s a store; {reqs} requests in {all_s:.0} s, {} asked again after a 429 or 5xx, {:.2} s an answer",
            failed.len(), all_s / done.max(1) as f64, net.retried() - retried_before, answer_s / reqs.max(1) as f64
        ));
        for f in failed.iter().take(5) {
            log(&format!("   {}", f.chars().take(200).collect::<String>()));
        }
        for line in net.lane_report() {
            log(&format!("   {line}"));
        }
    }
    Ok(())
}
