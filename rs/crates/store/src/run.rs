//! One refresh of an area from one source (`src/ingest/run.ts`): list the stores, keep the ones inside the area, and
//! save each one's listing, deals and menu. A write transaction never stays open across a fetch, so other writers wait
//! only for the writes themselves.

use futures_util::StreamExt;
use crate::save::{self, MenuResult, Saved};
use crate::{Result as StoreResult, Store, View};
use model::{Source, State, Time};
use net::Net;
use normalize::products::BrandFinder;
use sources::Bbox;
use std::collections::HashMap;

/// What a refresh is asked to do (`IngestArgs` and the scheduler's options).
pub struct Args {
    pub bbox: Bbox,
    /// Keep only stores inside this state's outline.
    pub in_state: Option<State>,
    pub no_menus: bool,
    /// Stores this source finished within this many hours are skipped.
    pub skip_got_within_hours: Option<f64>,
    /// Scheduled refreshes also leave stable menus alone for longer (`STABLE_AFTER`); a request asks every store.
    pub stable_skip: bool,
    /// This source has refreshed the area before, so a new listing is a newly opened store.
    pub known_area: bool,
    /// The stores fetched are spread over this many minutes (0: one after another).
    pub spread_minutes: f64,
}

/// Stores of one area read at once (`POTHOLE_STORES_AT_ONCE`, 3). `Net` still spaces every request to the site, so
/// this only uses up the time a store spent waiting on answers and saving.
pub(crate) fn stores_at_once() -> usize {
    std::env::var("POTHOLE_STORES_AT_ONCE").ok().and_then(|v| v.parse().ok()).unwrap_or(3).max(1)
}

/// The time each store gets when an area's stores are spread out (`spreadMs`).
fn spread_each(minutes: f64, stores: usize, skipping: usize) -> std::time::Duration {
    std::time::Duration::from_secs_f64(minutes.max(0.0) * 60.0 / stores.saturating_sub(skipping).max(1) as f64)
}

/// Waits out the rest of a store's share of the spread, counted from when it started.
async fn wait_spread(each: std::time::Duration, started: std::time::Instant) {
    if !each.is_zero() {
        tokio::time::sleep(each.saturating_sub(started.elapsed())).await;
    }
}

#[derive(Debug, Default)]
pub struct Summary {
    pub stores_total: usize,
    pub stores_ok: usize,
    pub stores_kept: usize,
    pub stores_failed: usize,
    /// Stores whose menu came back the same as last time (not written again).
    pub stores_same: usize,
    pub items: usize,
    pub closed: u32,
    pub failures: Vec<(String, String)>,
    pub log: Vec<String>,
}

impl Summary {
    fn say(&mut self, line: impl Into<String>) {
        self.log.push(line.into());
    }

    /// Counts one store's result (`tally`).
    fn tally(&mut self, name: &str, menu: Option<&MenuResult>, what: &Saved) {
        match (menu, what) {
            (Some(MenuResult::Failed(e)), Saved::Kept(..) | Saved::None(_)) => {
                self.failures.push((name.into(), e.clone()));
                if matches!(what, Saved::Kept(..)) {
                    self.stores_kept += 1;
                } else {
                    self.stores_failed += 1;
                }
            }
            (_, Saved::Kept(..)) => self.stores_kept += 1,
            _ => self.stores_ok += 1,
        }
        match what {
            Saved::Fresh(n) => self.items += n,
            Saved::Same(n) => {
                self.items += n;
                self.stores_same += 1;
            }
            _ => {}
        }
    }

    /// Adds one store's counts and lines (stores read at once each keep their own).
    fn absorb(&mut self, o: Summary) {
        self.stores_ok += o.stores_ok;
        self.stores_kept += o.stores_kept;
        self.stores_failed += o.stores_failed;
        self.stores_same += o.stores_same;
        self.items += o.items;
        self.failures.extend(o.failures);
        self.log.extend(o.log);
    }

    pub fn status(&self) -> &'static str {
        if self.stores_failed == 0 {
            "ok"
        } else if self.stores_ok + self.stores_kept > 0 {
            "partial"
        } else {
            "failed"
        }
    }
}

fn now() -> Time {
    Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64)
}

fn year(t: Time) -> i64 {
    normalize::deals::iso(t.0)[..4].parse().unwrap_or(2026)
}

/// The brand list is worked out again after this long. Working it out reads every item in the store (6.3 GB of pages
/// on minime, 2026-11-20), which every refresh run did, about eight an hour; a brand that reaches a second store now
/// is found inside names from the next hour on.
const BRANDS_EVERY: std::time::Duration = std::time::Duration::from_secs(3600);

/// Brands other menus list (at two or more stores), for finding a brand inside names that come with none: worked out
/// at most every `BRANDS_EVERY` and shared by the runs in between (a run that comes while it's being worked out waits
/// for it rather than reading the items too).
pub fn known_brands(store: &Store, v: &impl View) -> StoreResult<std::sync::Arc<BrandFinder>> {
    let mut kept = store.brands.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, brands)) = kept.as_ref()
        && at.elapsed() < BRANDS_EVERY
    {
        return Ok(brands.clone());
    }
    let brands = std::sync::Arc::new(brands_now(v)?);
    *kept = Some((std::time::Instant::now(), brands.clone()));
    Ok(brands)
}

fn brands_now(v: &impl View) -> StoreResult<BrandFinder> {
    // Items come grouped by store, so a brand's stores are counted by noting when its store changes.
    let mut stores_of: HashMap<model::StrId, (u32, u32)> = HashMap::new();
    v.each_item(&mut |_, it| {
        if let (None, Some(b)) = (it.removed_at, it.brand) {
            let (last, n) = stores_of.entry(b).or_insert((it.store_id, 0));
            if *n == 0 || *last != it.store_id {
                *n += 1;
                *last = it.store_id;
            }
        }
        Ok(())
    })?;
    let mut names = Vec::new();
    for (b, (_, n)) in stores_of {
        if n >= 2
            && let Some(t) = v.text(b)?
        {
            names.push(t);
        }
    }
    names.sort();
    Ok(BrandFinder::new(names))
}

/// Hours a stable store's menu is left alone (HANDOFF.md C2, poll by volatility): after this many refreshes in a row
/// found it the same, it's asked at most this often. Scheduled refreshes only; a search's own request asks every store.
/// None since 2026-11-22 (was 30 unchanged: 48 h, 10: 24 h): Joseph, a menu shown over a business day old does no one
/// any good, and a stable menu still changes prices and deals.
const STABLE_AFTER: [(u32, f64); 0] = [];

fn stable_hours(unchanged: u32) -> f64 {
    STABLE_AFTER.iter().find(|(n, _)| unchanged >= *n).map_or(0.0, |(_, h)| *h)
}

/// The stores this source finished within `hours`, or within their stable window (`STABLE_AFTER`), by source store
/// id, with how many minutes ago.
fn got_recently(v: &impl View, source: Source, hours: Option<f64>, stable: bool, now: Time) -> StoreResult<HashMap<String, i64>> {
    let Some(hours) = hours.filter(|h| *h > 0.0) else { return Ok(HashMap::new()) };
    // Refresh by demand (POTHOLE_DEMAND=on): stores outside every cell a phone checked in for wait longer, by source
    // (`outside_hours`).
    let outside = crate::outside_hours(source);
    let wanted = if stable && crate::demand_on() && v.demand_any()? {
        Some(v.demand_cells()?)
    } else {
        None
    };
    let mut out = HashMap::new();
    for (sid, l) in v.listings_of(source)? {
        let Some(t) = l.got_at else { continue };
        let mut window = match v.menu_hash(source, &sid)? {
            Some(m) if stable => hours.max(stable_hours(m.unchanged)),
            _ => hours,
        };
        if let (Some(cells), Some(lat), Some(lon)) = (&wanted, l.lat, l.lon) {
            if !cells.contains(&crate::demand_cell(lat, lon)) {
                window = window.max(outside);
            }
        }
        if t.0 > now.0 - (window * 3_600_000.0) as i64 {
            out.insert(sid, (now.0 - t.0) / 60_000);
        }
    }
    Ok(out)
}

/// Notes that this source finished the store, unless its menu fetch failed (then the next refresh tries again).
fn mark_got(store: &Store, source: Source, sid: &str, menu: Option<&MenuResult>, now: Time) -> StoreResult<()> {
    if matches!(menu, Some(MenuResult::Failed(_))) {
        return Ok(());
    }
    let mut w = store.write()?;
    if let Some(mut l) = w.store_source(source, sid)? {
        l.got_at = Some(now);
        w.put_store_source(sid, &l)?;
    }
    w.commit()
}

fn ago(mins: i64) -> String {
    if mins < 90 { format!("{mins} min") } else { format!("{} h", (mins as f64 / 60.0).round()) }
}

fn inside(store: &Store, args: &Args) -> StoreResult<impl Fn(f64, f64) -> bool> {
    let outline = match args.in_state {
        Some(st) => Some(store.read()?.outline(st)?.ok_or_else(|| crate::Error::Value(format!("{st}'s outline isn't loaded")))?),
        None => None,
    };
    Ok(move |lon: f64, lat: f64| outline.as_ref().is_none_or(|o| o.contains(lon, lat)))
}

/// A Dutchie refresh of an area: every store's specials, listing and menu (unless a higher source has the menu).
pub async fn dutchie(net: &Net, store: &Store, args: &Args) -> Result<Summary, String> {
    let mut sum = Summary::default();
    let started = now();
    let all = sources::dutchie::list_stores(net, &args.bbox).await.map_err(|e| e.to_string())?;
    let keep = inside(store, args).map_err(|e| e.to_string())?;
    let lon_lat = |s: &serde_json::Value| {
        let c = s.pointer("/location/geometry/coordinates");
        (c.and_then(|c| c.get(0)).and_then(serde_json::Value::as_f64), c.and_then(|c| c.get(1)).and_then(serde_json::Value::as_f64))
    };
    let stores: Vec<&serde_json::Value> = all.iter().filter(|s| matches!(lon_lat(s), (Some(lon), Some(lat)) if keep(lon, lat))).collect();
    sum.stores_total = stores.len();
    sum.say(format!("dutchie: {} stores in box, {} inside the area", all.len(), stores.len()));
    let (brands, got) = {
        let r = store.read().map_err(|e| e.to_string())?;
        (known_brands(store, &r).map_err(|e| e.to_string())?, got_recently(&r, Source::Dutchie, args.skip_got_within_hours, args.stable_skip, started).map_err(|e| e.to_string())?)
    };
    let skipping = stores.iter().filter(|s| got.contains_key(&normalize::js::string_of(s.get("id")))).count();
    if skipping > 0 {
        sum.say(format!("dutchie: {skipping} stores were got in the last {} h or have a stable menu, skipped", args.skip_got_within_hours.unwrap_or(0.0)));
    }
    let each = spread_each(args.spread_minutes, stores.len(), skipping);
    // A few stores at once, as Weedmaps (2026-11-19): the log keeps the stores' order.
    let (got, brands, total) = (&got, &brands, stores.len());
    // Collected first: a stream mapping a closure over borrows isn't Send in fetcherd's spawned task.
    let reads: Vec<_> = stores
        .iter()
        .enumerate()
        .map(|(n, s)| async move {
            let mut out = Summary::default();
            let store_started = std::time::Instant::now();
            let sid = normalize::js::string_of(s.get("id"));
            let name = normalize::js::string_of(s.get("name"));
            let tag = format!("[{}/{}] {name}", n + 1, total);
            net.check_open("https://dutchie.com/").map_err(|e| e.to_string())?;
            if let Some(mins) = got.get(&sid) {
                out.stores_ok += 1;
                out.say(format!("  {tag} (got {} ago, skipped)", ago(*mins)));
                return Ok(out);
            }
            match save_dutchie_store(net, store, s, args, brands, None, &mut out).await {
                Ok((menu, what)) => {
                    out.tally(&name, menu.as_ref(), &what);
                    mark_got(store, Source::Dutchie, &sid, menu.as_ref(), now()).map_err(|e| e.to_string())?;
                    let text = match &what {
                        Saved::Fresh(n) => format!("{n} items"),
                        Saved::Same(n) => format!("{n} items, unchanged"),
                        Saved::Kept(t, _) | Saved::None(t) => t.clone(),
                    };
                    out.say(format!("  {tag} ({text})"));
                }
                Err(e) => {
                    out.stores_failed += 1;
                    out.failures.push((name.clone(), e.clone()));
                    out.say(format!("  {tag} FAILED: {e}"));
                }
            }
            wait_spread(each, store_started).await;
            Ok::<Summary, String>(out)
        })
        .collect();
    let mut each_store = futures_util::stream::iter(reads).buffered(stores_at_once());
    while let Some(one) = each_store.next().await {
        sum.absorb(one?);
    }
    drop(each_store);
    let seen: Vec<String> = all.iter().map(|s| normalize::js::string_of(s.get("id"))).collect();
    let mut w = store.write().map_err(|e| e.to_string())?;
    sum.closed = save::mark_missing(&mut w, Source::Dutchie, &seen, &args.bbox, now()).map_err(|e| e.to_string())?;
    w.commit().map_err(|e| e.to_string())?;
    if sum.closed > 0 {
        sum.say(format!("dutchie: {} stores no longer listed (closed)", sum.closed));
    }
    Ok(sum)
}

/// A store's Leafly details are asked for again after this long: its license and website seldom change, and the
/// menu's last update is only used to leave out a menu Leafly hasn't seen updated in 30 days.
const LEAFLY_DETAILS_HOURS: f64 = 72.0;
/// Within this many days of that 30-day line the details are asked for every time, so the line is judged on today's
/// answer.
const LEAFLY_STALE_NEAR_DAYS: f64 = 5.0;

/// What `fetch_menu_page` gives, with fewer requests (each store's two were a quarter of a Leafly refresh,
/// 2026-11-23): the deals only when the listing doesn't say the store has none, and the details only every
/// `LEAFLY_DETAILS_HOURS` (kept in `meta` as `leafly_details:<id>`: when asked, and the menu's last update). Returns
/// the details (empty when not asked: the saved license and website stay), the deals, and the days since the menu's
/// last update.
async fn leafly_menu_page(net: &Net, store: &Store, listing: &serde_json::Value, sid: &str, slug: &str) -> Result<(serde_json::Value, Vec<serde_json::Value>, Option<f64>), sources::Error> {
    let key = format!("leafly_details:{sid}");
    let t = now().0;
    let kept = store.read().ok().and_then(|r| r.meta_text(&key).ok().flatten()).and_then(|text| {
        let (asked, updated) = text.split_once(',')?;
        Some((asked.parse::<i64>().ok()?, updated.parse::<i64>().ok()))
    });
    let days = |ms: i64| (t - ms) as f64 / 86_400_000.0;
    let reuse = kept.filter(|(asked, updated)| {
        days(*asked) * 24.0 < LEAFLY_DETAILS_HOURS && updated.is_some_and(|u| days(u) < sources::leafly::STALE_MENU_DAYS - LEAFLY_STALE_NEAR_DAYS)
    });
    let (dispensary, age) = match reuse {
        Some((_, updated)) => (serde_json::json!({}), updated.map(days)),
        None => {
            let d = sources::leafly::fetch_details(net, slug).await?;
            let updated = d.get("lastMenuUpdate").and_then(serde_json::Value::as_str).and_then(|x| x.parse::<jiff::Timestamp>().ok()).map(|x| x.as_millisecond());
            if let Ok(mut w) = store.write() {
                let _ = w.put_meta_text(&key, &format!("{t},{}", updated.map_or(String::new(), |u| u.to_string())));
                let _ = w.commit();
            }
            let age = sources::leafly::menu_age_days(&d, t);
            (d, age)
        }
    };
    let deals = if sources::leafly::lists_no_deals(listing) { Vec::new() } else { sources::leafly::fetch_deals(net, slug).await? };
    Ok((dispensary, deals, age))
}

/// One Dutchie store, as `saveDutchieStore`: its specials (the saved ones kept when they can't be read), its listing,
/// then its menu.
async fn save_dutchie_store(
    net: &Net, store: &Store, raw: &serde_json::Value, args: &Args, brands: &BrandFinder, link_to: Option<u32>, sum: &mut Summary,
) -> Result<(Option<MenuResult>, Saved), String> {
    let t = now();
    let specials = match sources::dutchie::fetch_specials(net, raw).await {
        Ok(s) => Some(sources::dutchie::specials_to_deals(&s, raw, t.0, year(t))),
        Err(e) => {
            sum.say(format!("  {}: specials failed, keeping the last ones: {e}", normalize::js::string_of(raw.get("name"))));
            None
        }
    };
    let mut src = sources::dutchie::to_source_store(raw, specials.clone().unwrap_or_default());
    // An empty prefix keeps every saved special when they couldn't be read.
    src.keep_deals_prefix = Some(if specials.is_some() { None } else { Some(String::new()) });
    let (store_id, higher, count) = {
        let mut w = store.write().map_err(|e| e.to_string())?;
        let id = save::upsert_linked(&mut w, &src, Source::Dutchie, args.known_area, link_to, t).map_err(|e| e.to_string())?;
        let higher = if args.no_menus { None } else { save::menu_from_higher(&w, id, Source::Dutchie, now()).map_err(|e| e.to_string())? };
        // The last read's item count says how many pages the first request asks for.
        let count = w.menu_hash(Source::Dutchie, &src.source_store_id).map_err(|e| e.to_string())?.map(|m| m.items).filter(|n| *n > 0);
        w.commit().map_err(|e| e.to_string())?;
        (id, higher, count)
    };
    let menu = if !args.no_menus && higher.is_none() {
        Some(match sources::dutchie::fetch_menu(net, raw, count).await {
            Ok(products) => MenuResult::Ok(products.iter().flat_map(|p| sources::dutchie::normalize_item(p, raw, Some(brands))).collect()),
            Err(e) => MenuResult::Failed(e.to_string()),
        })
    } else {
        None
    };
    let t = now();
    let mut w = store.write().map_err(|e| e.to_string())?;
    let what = if let Some(h) = higher {
        let note = format!("menu taken from {}", save::source_name(h));
        save::drop_menu(&mut w, store_id, Source::Dutchie, "elsewhere", &note, t).map_err(|e| e.to_string())?;
        Saved::None(note)
    } else if let Some(m) = &menu {
        let what = save::save_menu(&mut w, store_id, Source::Dutchie, &src.source_store_id, m, t).map_err(|e| e.to_string())?;
        if matches!(what, Saved::Fresh(n) | Saved::Same(n) if n > 0) {
            save::drop_other_menus(&mut w, store_id, Source::Dutchie, t).map_err(|e| e.to_string())?;
        }
        what
    } else {
        Saved::None("no menu".into())
    };
    w.commit().map_err(|e| e.to_string())?;
    Ok((menu, what))
}

/// A Weedmaps refresh of an area: the deals feed once, then every store's detail, listing and menu (unless a higher
/// source has the menu).
pub async fn weedmaps(net: &Net, store: &Store, args: &Args) -> Result<Summary, String> {
    use serde_json::Value;
    let mut sum = Summary::default();
    let started = now();
    let all = sources::weedmaps::list_stores(net, &args.bbox).await.map_err(|e| e.to_string())?;
    let keep = inside(store, args).map_err(|e| e.to_string())?;
    let listings: Vec<&Value> = all
        .iter()
        .filter(|l| match (l.get("longitude").and_then(Value::as_f64), l.get("latitude").and_then(Value::as_f64)) {
            (Some(lon), Some(lat)) => keep(lon, lat),
            _ => false,
        })
        .collect();
    sum.stores_total = listings.len();
    sum.say(format!("weedmaps: {} stores in box, {} inside the area", all.len(), listings.len()));
    let (brands, got) = {
        let r = store.read().map_err(|e| e.to_string())?;
        (known_brands(store, &r).map_err(|e| e.to_string())?, got_recently(&r, Source::Weedmaps, args.skip_got_within_hours, args.stable_skip, started).map_err(|e| e.to_string())?)
    };
    let skipping = listings.iter().filter(|l| got.contains_key(&normalize::js::string_of(l.get("id")))).count();
    if skipping > 0 {
        sum.say(format!("weedmaps: {skipping} stores were got in the last {} h or have a stable menu, skipped", args.skip_got_within_hours.unwrap_or(0.0)));
    }
    let each = spread_each(args.spread_minutes, listings.len(), skipping);
    // Weedmaps' own deals, by store. When the feed can't be read, stores keep their last feed deals.
    let feed: Option<HashMap<String, Vec<sources::SourceDeal>>> = match sources::weedmaps::fetch_deals(net, &args.bbox).await {
        Ok(deals) => {
            let mut by: HashMap<String, Vec<sources::SourceDeal>> = HashMap::new();
            for d in &deals {
                if let Some(id) = d.pointer("/listing/id").filter(|v| !v.is_null()) {
                    by.entry(normalize::js::string_of(Some(id))).or_default().extend(sources::weedmaps::feed_deals(d, started.0, year(started)));
                }
            }
            let here = listings.iter().filter(|l| by.contains_key(&normalize::js::string_of(l.get("id")))).count();
            sum.say(format!("weedmaps: {} deals in the feed, {here} of the area's stores have some", deals.len()));
            Some(by)
        }
        Err(e) => {
            sum.say(format!("weedmaps: deals feed failed, keeping the last deals: {e}"));
            None
        }
    };
    // A few stores at once: Weedmaps answers in about 0.5 s, twice its pace, so one store at a time left the pace
    // unused (2026-11-19). `Net` still spaces every request to the site; the log keeps the stores' order.
    let (got, feed, brands, total) = (&got, &feed, &brands, listings.len());
    // Collected first: a stream mapping a closure over borrows isn't Send in fetcherd's spawned task.
    let stores: Vec<_> = listings
        .iter()
        .enumerate()
        .map(|(n, l)| async move {
            let mut out = Summary::default();
            let store_started = std::time::Instant::now();
            net.check_open("https://weedmaps.com/").map_err(|e| e.to_string())?;
            let sid = normalize::js::string_of(l.get("id"));
            let name = normalize::js::string_of(l.get("name"));
            let tag = format!("[{}/{}] {name}", n + 1, total);
            if let Some(mins) = got.get(&sid) {
                out.stores_ok += 1;
                out.say(format!("  {tag} (got {} ago, skipped)", ago(*mins)));
                return Ok(out);
            }
            let slug = normalize::js::string_of(l.get("slug"));
            // Fetch first (outside any write), then save. A failed menu fetch keeps the last good menu.
            let detail = match sources::weedmaps::fetch_detail(net, &slug).await {
                Ok(d) => Some(d),
                Err(e) => {
                    out.say(format!("  {tag}: store details failed: {e}"));
                    None
                }
            };
            // A store that already has a menu from a higher source (Dutchie) isn't fetched again here.
            let higher_before = {
                let r = store.read().map_err(|e| e.to_string())?;
                match r.store_source(Source::Weedmaps, &sid).map_err(|e| e.to_string())? {
                    Some(linked) => save::menu_from_higher(&r, linked.store_id, Source::Weedmaps, now()).map_err(|e| e.to_string())?,
                    None => None,
                }
            };
            let mut menu = None;
            let mut taxes_included = Value::Null;
            let has_items = l.get("menu_items_count").and_then(Value::as_f64).unwrap_or(0.0) > 0.0;
            // Read whole every time. Until 2026-11-22 a menu with the same count and no item dated newer than potHole's copy
            // wasn't read (`weedmaps::menu_changes`), but Weedmaps doesn't date an item when its price or deal changes:
            // 10 items of one store kept an ended sale (HANDOFF.md, 2026-11-22). Joseph: accurate before fast.
            let unchanged = false;
            if !args.no_menus && higher_before.is_none() && has_items && !unchanged {
                menu = Some(match sources::weedmaps::fetch_menu(net, &slug).await {
                    Ok((items, meta)) => {
                        taxes_included = sources::coalesce(&[meta.get("has_taxes_included")]);
                        MenuResult::Ok(items.iter().map(|i| sources::weedmaps::normalize_item(i, &slug, Some(&brands))).collect())
                    }
                    Err(e) => MenuResult::Failed(e.to_string()),
                });
            }
            let t = now();
            let extra = sources::weedmaps::Extra {
                taxes_included_flag: taxes_included,
                says_out_the_door: detail.as_ref().map(sources::weedmaps::says_out_the_door),
                detail: detail.as_ref(),
                feed_deals: feed.as_ref().map(|f| f.get(&sid).cloned().unwrap_or_default()),
            };
            let src = sources::weedmaps::to_source_store(l, extra, t.0, year(t));
            let saved: Result<Saved, String> = (|| {
                let mut w = store.write().map_err(|e| e.to_string())?;
                let id = save::upsert_source_store(&mut w, &src, Source::Weedmaps, args.known_area, t).map_err(|e| e.to_string())?;
                let higher = if args.no_menus { None } else { save::menu_from_higher(&w, id, Source::Weedmaps, now()).map_err(|e| e.to_string())? };
                let what = if let Some(h) = higher {
                    let note = format!("menu taken from {}", save::source_name(h));
                    save::drop_menu(&mut w, id, Source::Weedmaps, "elsewhere", &note, t).map_err(|e| e.to_string())?;
                    menu = None;
                    Saved::None(note)
                } else if unchanged {
                    save::menu_unchanged(&mut w, id, Source::Weedmaps, &sid, t).map_err(|e| e.to_string())?
                } else if let Some(m) = &menu {
                    let what = save::save_menu(&mut w, id, Source::Weedmaps, &sid, m, t).map_err(|e| e.to_string())?;
                    // A store with a Weedmaps menu doesn't also list its menu from lower sources.
                    if matches!(what, Saved::Fresh(n) | Saved::Same(n) if n > 0) {
                        save::drop_other_menus(&mut w, id, Source::Weedmaps, t).map_err(|e| e.to_string())?;
                    }
                    what
                } else {
                    Saved::None("no menu".into())
                };
                w.commit().map_err(|e| e.to_string())?;
                Ok(what)
            })();
            match saved {
                Ok(what) => {
                    out.tally(&name, menu.as_ref(), &what);
                    mark_got(store, Source::Weedmaps, &sid, menu.as_ref(), now()).map_err(|e| e.to_string())?;
                    let text = match &what {
                        Saved::Fresh(n) => format!("{n} items"),
                        Saved::Same(n) => format!("{n} items, unchanged"),
                        Saved::Kept(t, _) | Saved::None(t) => t.clone(),
                    };
                    // Checked with one request instead of read (`save::can_skip_read`).
                    let text = if unchanged { format!("{text}, not read") } else { text };
                    out.say(format!("  {tag} ({text})"));
                }
                Err(e) => {
                    out.stores_failed += 1;
                    out.failures.push((name.clone(), e.clone()));
                    out.say(format!("  {tag} FAILED: {e}"));
                }
            }
            wait_spread(each, store_started).await;
            Ok::<Summary, String>(out)
        })
        .collect();
    let mut each_store = futures_util::stream::iter(stores).buffered(stores_at_once());
    while let Some(one) = each_store.next().await {
        sum.absorb(one?);
    }
    // Stores listed here before but not now: count toward "closed".
    let seen: Vec<String> = all.iter().map(|l| normalize::js::string_of(l.get("id"))).collect();
    let mut w = store.write().map_err(|e| e.to_string())?;
    sum.closed = save::mark_missing(&mut w, Source::Weedmaps, &seen, &args.bbox, now()).map_err(|e| e.to_string())?;
    w.commit().map_err(|e| e.to_string())?;
    if sum.closed > 0 {
        sum.say(format!("weedmaps: {} stores no longer listed (closed)", sum.closed));
    }
    Ok(sum)
}

/// Writes a menu result for one store, as every source's refresh does: the menu taken down when a higher source has
/// one, else saved (or the last one kept), and lower sources' menus taken down after a fresh one.
fn save_store_menu(
    w: &mut crate::Writer, store_id: u32, source: Source, sid: &str, higher: Option<Source>, menu: &mut Option<MenuResult>, t: Time,
) -> Result<Saved, String> {
    let e = |e: crate::Error| e.to_string();
    if let Some(h) = higher {
        let note = format!("menu taken from {}", save::source_name(h));
        save::drop_menu(w, store_id, source, "elsewhere", &note, t).map_err(e)?;
        *menu = None;
        return Ok(Saved::None(note));
    }
    let Some(m) = menu.as_ref() else { return Ok(Saved::None("no menu".into())) };
    let what = save::save_menu(w, store_id, source, sid, m, t).map_err(e)?;
    if matches!(what, Saved::Fresh(n) | Saved::Same(n) if n > 0) {
        save::drop_other_menus(w, store_id, source, t).map_err(e)?;
    }
    Ok(what)
}

fn saved_text(what: &Saved) -> String {
    match what {
        Saved::Fresh(n) => format!("{n} items"),
        Saved::Same(n) => format!("{n} items, unchanged"),
        Saved::Kept(t, _) | Saved::None(t) => t.clone(),
    }
}

/// A Jane refresh of an area: every store's listing, then its menu (unless a higher source has it) and the specials
/// that menu carries.
pub async fn jane(net: &Net, store: &Store, args: &Args) -> Result<Summary, String> {
    use serde_json::Value;
    let e = |e: crate::Error| e.to_string();
    let mut sum = Summary::default();
    let started = now();
    let search = sources::jane::settings(net).await.map_err(|e| e.to_string())?;
    let all = sources::jane::list_stores(net, &search, &args.bbox).await.map_err(|e| e.to_string())?;
    let keep = inside(store, args).map_err(e)?;
    let stores: Vec<&Value> = all
        .iter()
        .filter(|s| match (s.pointer("/_geoloc/lng").and_then(Value::as_f64), s.pointer("/_geoloc/lat").and_then(Value::as_f64)) {
            (Some(lon), Some(lat)) => keep(lon, lat),
            _ => false,
        })
        .collect();
    sum.stores_total = stores.len();
    sum.say(format!("jane: {} stores in box, {} inside the area", all.len(), stores.len()));
    let (brands, got) = {
        let r = store.read().map_err(e)?;
        (known_brands(store, &r).map_err(e)?, got_recently(&r, Source::Jane, args.skip_got_within_hours, args.stable_skip, started).map_err(e)?)
    };
    for (n, s) in stores.iter().enumerate() {
        net.check_open("https://iheartjane.com/").map_err(|e| e.to_string())?;
        let sid = normalize::js::string_of(s.get("objectID"));
        let name = normalize::js::string_of(s.get("name"));
        let tag = format!("[{}/{}] {name}", n + 1, stores.len());
        if let Some(mins) = got.get(&sid) {
            sum.stores_ok += 1;
            sum.say(format!("  {tag} (got {} ago, skipped)", ago(*mins)));
            continue;
        }
        // The store first (its saved specials kept), so it's matched before the menu check.
        let t = now();
        let mut first = sources::jane::to_source_store(s, vec![]);
        first.keep_deals_prefix = Some(Some(String::new()));
        let (store_id, higher) = {
            let mut w = store.write().map_err(e)?;
            let id = save::upsert_source_store(&mut w, &first, Source::Jane, args.known_area, t).map_err(e)?;
            let higher = if args.no_menus { None } else { save::menu_from_higher(&w, id, Source::Jane, now()).map_err(e)? };
            w.commit().map_err(e)?;
            (id, higher)
        };
        let mut menu = None;
        let mut deals = None;
        if !args.no_menus && higher.is_none() && s.get("product_count").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 {
            menu = Some(match sources::jane::fetch_menu(net, &search, s).await {
                Ok(raw) => {
                    let t = now();
                    deals = Some(sources::jane::specials_from(&raw, t.0, year(t)));
                    MenuResult::Ok(raw.iter().map(|p| sources::jane::normalize_item(p, s, Some(&brands))).collect())
                }
                Err(err) => MenuResult::Failed(err.to_string()),
            });
        }
        let t = now();
        let mut src = sources::jane::to_source_store(s, deals.clone().unwrap_or_default());
        src.keep_deals_prefix = Some(if deals.is_some() { None } else { Some(String::new()) });
        let saved = (|| {
            let mut w = store.write().map_err(e)?;
            save::upsert_source_store(&mut w, &src, Source::Jane, args.known_area, t).map_err(e)?;
            let what = save_store_menu(&mut w, store_id, Source::Jane, &sid, higher, &mut menu, t)?;
            w.commit().map_err(e)?;
            Ok::<_, String>(what)
        })();
        match saved {
            Ok(what) => {
                sum.tally(&name, menu.as_ref(), &what);
                mark_got(store, Source::Jane, &sid, menu.as_ref(), now()).map_err(e)?;
                let specials = deals.as_ref().filter(|d| !d.is_empty()).map_or(String::new(), |d| format!(", {} specials", d.len()));
                sum.say(format!("  {tag} ({}{specials})", saved_text(&what)));
            }
            Err(err) => {
                sum.stores_failed += 1;
                sum.failures.push((name.clone(), err.clone()));
                sum.say(format!("  {tag} FAILED: {err}"));
            }
        }
    }
    let seen: Vec<String> = all.iter().map(|s| normalize::js::string_of(s.get("objectID"))).collect();
    let mut w = store.write().map_err(e)?;
    sum.closed = save::mark_missing(&mut w, Source::Jane, &seen, &args.bbox, now()).map_err(e)?;
    w.commit().map_err(e)?;
    if sum.closed > 0 {
        sum.say(format!("jane: {} stores no longer listed (closed)", sum.closed));
    }
    Ok(sum)
}

/// What a Leafly refresh is asked to do: a state's pages (or the states under a box), or some towns' pages.
pub struct LeaflyArgs {
    /// Leafly's slug for the state ("oklahoma", "new-york").
    pub state: Option<String>,
    pub towns: Vec<String>,
    pub bbox: Option<Bbox>,
    pub in_state: Option<State>,
    pub no_menus: bool,
    pub skip_got_within_hours: Option<f64>,
    /// Scheduled refreshes also leave stable menus alone for longer (`STABLE_AFTER`); a request asks every store.
    pub stable_skip: bool,
    pub known_area: bool,
    /// Keep only the stores inside `bbox` too (a phone's own refresh of the area around it); off on minime, as in
    /// today's TypeScript, where the box only picks the states.
    pub inside_box: bool,
}

/// Leafly's slug for a state: its name in lower case with dashes.
pub fn leafly_slug(st: State) -> String {
    st.name().to_lowercase().replace(' ', "-")
}

/// The states whose outlines touch a box.
fn states_under(v: &impl View, b: &Bbox) -> StoreResult<Vec<State>> {
    let mut out = Vec::new();
    for st in State::all() {
        let Some(o) = v.outline(st)? else { continue };
        let Some((a, bmin, c, d)) = o.bounds() else { continue };
        if c < b.min_lat || a > b.max_lat || d < b.min_lon || bmin > b.max_lon {
            continue;
        }
        let corners = [(b.min_lon, b.min_lat), (b.min_lon, b.max_lat), (b.max_lon, b.min_lat), (b.max_lon, b.max_lat)];
        let vertex_inside = o.polygons.iter().flat_map(|p| p.first()).flatten()
            .any(|p| p[1] >= b.min_lat && p[1] <= b.max_lat && p[0] >= b.min_lon && p[0] <= b.max_lon);
        if vertex_inside || corners.iter().any(|(lon, lat)| o.contains(*lon, *lat)) {
            out.push(st);
        }
    }
    Ok(out)
}

/// A town's name as Leafly's town pages spell it: lower case, no dots or apostrophes, dashes for spaces.
fn town_slug(city: &str) -> String {
    let lower = city.to_lowercase();
    let bare = normalize::js_re!("[.'’]").replace_all(&lower, "");
    normalize::js_re!(r"\s+").replace_all(normalize::js::trim(&bare), "-").into_owned()
}

/// Leafly's state page stops at 300 stores, the ones nearest the middle of the state. The rest come from its town pages:
/// each town where potHole has stores, biggest first, unless a town page fetched already reached it. A town Leafly
/// doesn't know (404) is skipped.
async fn leafly_by_town(
    net: &Net, store: &Store, st: State, seen: &mut Vec<(String, serde_json::Value)>, box_: Option<&Bbox>, sum: &mut Summary,
) -> Result<(), String> {
    let e = |e: crate::Error| e.to_string();
    // Towns: stores grouped by city, with their middle and how many.
    let mut towns: Vec<(String, f64, f64, usize)> = Vec::new();
    {
        let r = store.read().map_err(e)?;
        let mut by: HashMap<String, (f64, f64, usize)> = HashMap::new();
        for id in r.stores_in(st).map_err(e)? {
            let Some(s) = r.store(id).map_err(e)? else { continue };
            let Some(city) = r.opt_text(s.city).map_err(e)? else { continue };
            let (lat, lon) = (f64::from(s.lat_e6) / 1e6, f64::from(s.lon_e6) / 1e6);
            if box_.is_some_and(|b| lat < b.min_lat || lat > b.max_lat || lon < b.min_lon || lon > b.max_lon) {
                continue;
            }
            let t = by.entry(city).or_insert((0.0, 0.0, 0));
            t.0 += lat;
            t.1 += lon;
            t.2 += 1;
        }
        towns.extend(by.into_iter().map(|(c, (lat, lon, n))| (c, lat / n as f64, lon / n as f64, n)));
    }
    towns.sort_by(|a, b| b.3.cmp(&a.3));
    towns.truncate(400);
    let miles = |a: (f64, f64), b: (f64, f64)| 69.0 * (a.0 - b.0).hypot((a.1 - b.1) * (a.0 * std::f64::consts::PI / 180.0).cos());
    let mut reached: Vec<(f64, f64, f64)> = Vec::new();
    let (mut pages, mut unknown, before) = (0, 0, seen.len());
    let state_slug = leafly_slug(st);
    for (city, lat, lon, _) in towns {
        if reached.iter().any(|c| miles((c.0, c.1), (lat, lon)) < c.2 * 0.8) {
            continue;
        }
        match sources::leafly::town_pages(net, &state_slug, &town_slug(&city), 25.0, 3).await {
            Ok(results) => {
                pages += 1;
                // How far the pages reached; everything, when the list ended before Leafly's cap.
                let (mut reach, mut ended) = (0.0, false);
                for p in &results {
                    let page = sources::leafly::stores_on_page(p);
                    reach = page.max_miles;
                    ended = page.stores.len() < 30 || page.total.is_some_and(|t| t < sources::leafly::LISTING_CAP);
                    for s in page.stores {
                        add_seen(seen, s);
                    }
                }
                reached.push((lat, lon, if ended { f64::INFINITY } else { reach }));
            }
            Err(err) if err.0.starts_with("404 ") => unknown += 1,
            Err(err) => return Err(err.to_string()),
        }
    }
    sum.say(format!(
        "leafly: {state_slug} is over Leafly's 300-store page; {pages} town pages added {} stores ({unknown} towns not on Leafly)",
        seen.len() - before
    ));
    Ok(())
}

/// `seen.set(id, s)`: a store already seen keeps its place and takes the newer listing.
fn add_seen(seen: &mut Vec<(String, serde_json::Value)>, s: serde_json::Value) {
    let id = normalize::js::string_of(s.get("id"));
    match seen.iter_mut().find(|(k, _)| *k == id) {
        Some(slot) => slot.1 = s,
        None => seen.push((id, s)),
    }
}

/// A Leafly refresh: the stores on a state's pages (town pages too past Leafly's 300-store cap), or on some towns'
/// pages; then each one's listing, menu page and (unless stale or another source has it) menu.
pub async fn leafly(net: &Net, store: &Store, args: &LeaflyArgs) -> Result<Summary, String> {
    use serde_json::Value;
    let e = |e: crate::Error| e.to_string();
    let mut sum = Summary::default();
    let started = now();
    // A box ("Load stores and menus here"): the Leafly pages of the states it touches.
    let states: Vec<String> = match (&args.state, &args.bbox) {
        (Some(s), _) => vec![s.clone()],
        (None, Some(b)) => states_under(&store.read().map_err(e)?, b).map_err(e)?.into_iter().map(leafly_slug).collect(),
        (None, None) => vec![],
    };
    if states.is_empty() {
        return Err("a state, or a box for Leafly's stores in it".into());
    }
    if args.towns.is_empty() && args.in_state.is_none() && args.bbox.is_none() {
        return Err("towns, a box, or in-state for the whole state".into());
    }
    let mut seen: Vec<(String, Value)> = Vec::new();
    if args.towns.is_empty() {
        for slug in &states {
            let mut total = None;
            let mut page = 1u32;
            loop {
                let r = match sources::leafly::city_page(net, slug, "", page).await {
                    Ok(r) => r,
                    // Past the last page Leafly answers 404.
                    Err(err) if page > 1 && err.0.starts_with("404 ") => break,
                    Err(err) => return Err(err.to_string()),
                };
                let p = sources::leafly::stores_on_page(&r);
                let n = p.stores.len();
                total = p.total.or(total);
                for s in p.stores {
                    add_seen(&mut seen, s);
                }
                if page % 10 == 0 {
                    sum.say(format!("leafly: {slug} page {page}, {} stores so far", seen.len()));
                }
                if n < 30 || total.is_some_and(|t| f64::from(page * 30) >= t) || page >= 200 {
                    break;
                }
                page += 1;
            }
            sum.say(format!("leafly: {} stores on {} pages so far", seen.len(), states.join(", ")));
            if total.is_some_and(|t| t >= sources::leafly::LISTING_CAP)
                && let Some(st) = State::all().find(|st| leafly_slug(*st) == *slug)
            {
                leafly_by_town(net, store, st, &mut seen, args.bbox.as_ref(), &mut sum).await?;
            }
        }
    }
    for town in &args.towns {
        match sources::leafly::town_pages(net, &states[0], town, 40.0, 5).await {
            Ok(results) => {
                let n: usize = results.iter().map(|p| sources::leafly::stores_on_page(p).stores.len()).sum();
                for p in &results {
                    for s in sources::leafly::stores_on_page(p).stores {
                        add_seen(&mut seen, s);
                    }
                }
                sum.say(format!("leafly: {town} -> {n} results, {} unique so far", seen.len()));
            }
            Err(err) => {
                sum.failures.push((format!("town {town}"), err.to_string()));
                sum.say(format!("leafly: {town} FAILED: {err}"));
            }
        }
    }
    // Kept to the state's outline. (The box isn't a filter here, as in today's TypeScript.)
    let outline = match args.in_state {
        Some(st) => Some(store.read().map_err(e)?.outline(st).map_err(e)?.ok_or(format!("{st}'s outline isn't loaded"))?),
        None => None,
    };
    let keep: Vec<&Value> = seen
        .iter()
        .map(|(_, s)| s)
        .filter(|s| match (s.pointer("/address/lon").and_then(Value::as_f64), s.pointer("/address/lat").and_then(Value::as_f64)) {
            (Some(lon), Some(lat)) => {
                outline.as_ref().is_none_or(|o| o.contains(lon, lat))
                    && (!args.inside_box || args.bbox.as_ref().is_none_or(|b| lat >= b.min_lat && lat <= b.max_lat && lon >= b.min_lon && lon <= b.max_lon))
            }
            _ => false,
        })
        .collect();
    sum.stores_total = keep.len();
    sum.say(format!("leafly: {} of {} stores inside the area", keep.len(), seen.len()));
    let (brands, got) = {
        let r = store.read().map_err(e)?;
        let brands = if args.no_menus { None } else { Some(known_brands(store, &r).map_err(e)?) };
        (brands, got_recently(&r, Source::Leafly, args.skip_got_within_hours, args.stable_skip, started).map_err(e)?)
    };
    // A few stores at once, as Weedmaps (2026-11-19): the log keeps the stores' order.
    let (got, brands, total) = (&got, &brands, keep.len());
    // Collected first: a stream mapping a closure over borrows isn't Send in fetcherd's spawned task.
    let reads: Vec<_> = keep
        .iter()
        .enumerate()
        // Each store on one of Leafly's lanes (`Net::on_lane`); with one lane this changes nothing.
        .map(|(n, s)| {
            net.on_lane("https://leafly.com/", async move {
            let mut out = Summary::default();
            net.check_open("https://leafly.com/").map_err(|e| e.to_string())?;
            let t = now();
            let mut src = sources::leafly::to_source_store(s, t.0, year(t));
            let name = normalize::js::string_of(Some(&src.name));
            let tag = format!("[{}/{}] {name}", n + 1, total);
            if got.contains_key(&src.source_store_id) {
                out.stores_ok += 1;
                return Ok(out);
            }
            // The store from the city page first, so it's matched to the store Weedmaps lists.
            let store_id = {
                let mut w = store.write().map_err(e)?;
                let id = save::upsert_source_store(&mut w, &src, Source::Leafly, args.known_area, t).map_err(e)?;
                w.commit().map_err(e)?;
                id
            };
            // Leafly's menu page adds deals, license and website. Its items are only pulled for stores without a menu from
            // a higher source, and a menu Leafly hasn't seen updated in 30 days is skipped (and an old copy taken down).
            let mut menu = None;
            let mut skip: Option<(String, String)> = None;
            let unchanged = false;
            let slug = normalize::js::string_of(Some(&src.slug));
            if !args.no_menus && src.has_menu == Some(true) {
                match leafly_menu_page(net, store, s, &src.source_store_id, &slug).await {
                    Ok((dispensary, deals, age)) => {
                        let t = now();
                        src = sources::leafly::with_menu_page(src, &dispensary, &deals, t.0, year(t));
                        let higher = save::menu_from_higher(&store.read().map_err(e)?, store_id, Source::Leafly, now()).map_err(e)?;
                        if let Some(h) = higher {
                            skip = Some(("elsewhere".into(), format!("menu taken from {}", save::source_name(h))));
                        } else if age.is_some_and(|a| a > sources::leafly::STALE_MENU_DAYS) {
                            let updated: String = normalize::js::string_of(dispensary.get("lastMenuUpdate")).chars().take(10).collect();
                            skip = Some(("stale".into(), format!("Leafly menu last updated {updated}")));
                        } else {
                            // Read whole every time: Leafly's lastMenuUpdate stood still on a menu with 46 items changed
                            // (2026-11-22, `pothole-cli watch-check`), so it can't stand for a read.
                            menu = Some(match sources::leafly::fetch_menu_items(net, &slug, 0.0).await {
                                Ok(raw) => MenuResult::Ok(raw.iter().map(|i| sources::leafly::normalize_item(i, &slug, brands.as_deref())).collect()),
                                Err(err) => MenuResult::Failed(err.to_string()),
                            });
                        }
                    }
                    Err(err) => menu = Some(MenuResult::Failed(err.to_string())),
                }
            }
            let t = now();
            let saved = (|| {
                let mut w = store.write().map_err(e)?;
                save::upsert_source_store(&mut w, &src, Source::Leafly, args.known_area, t).map_err(e)?;
                let what = if let Some((status, note)) = &skip {
                    save::drop_menu(&mut w, store_id, Source::Leafly, status, note, t).map_err(e)?;
                    Saved::None(note.clone())
                } else if unchanged {
                    save::menu_unchanged(&mut w, store_id, Source::Leafly, &src.source_store_id, t).map_err(e)?
                } else if let Some(m) = &menu {
                    let what = save::save_menu(&mut w, store_id, Source::Leafly, &src.source_store_id, m, t).map_err(e)?;
                    // Leafly is last in MENU_PRIORITY, so this only takes down higher menus that stopped being refreshed.
                    if matches!(what, Saved::Fresh(n) | Saved::Same(n) if n > 0) {
                        save::drop_other_menus(&mut w, store_id, Source::Leafly, t).map_err(e)?;
                    }
                    what
                } else {
                    Saved::None("no menu".into())
                };
                w.commit().map_err(e)?;
                Ok::<_, String>(what)
            })();
            match saved {
                Ok(what) => {
                    out.tally(&name, menu.as_ref(), &what);
                    mark_got(store, Source::Leafly, &src.source_store_id, menu.as_ref(), now()).map_err(e)?;
                    if src.has_menu == Some(true) || n % 10 == 0 {
                        out.say(format!("  {tag} ({}{})", saved_text(&what), if unchanged { ", not read" } else { "" }));
                    }
                }
                Err(err) => {
                    out.stores_failed += 1;
                    out.failures.push((name.clone(), err.clone()));
                    out.say(format!("  {tag} FAILED: {err}"));
                }
            }
            Ok::<Summary, String>(out)
            })
        })
        .collect();
    // A new store starts as soon as any read ends, not only the oldest: with `buffered` a store with a long menu held
    // every slot behind it until it was done, and the lanes sat part idle. The log still keeps the stores' order.
    // Collected, as `reads` is: a stream that maps with a closure isn't Send in fetcherd's spawned task.
    let numbered: Vec<_> = reads.into_iter().enumerate().map(|(i, read)| async move { (i, read.await) }).collect();
    let mut each_store = futures_util::stream::iter(numbered).buffer_unordered(stores_at_once());
    let (mut next, mut done) = (0, std::collections::BTreeMap::new());
    while let Some((i, one)) = each_store.next().await {
        done.insert(i, one?);
        while let Some(one) = done.remove(&next) {
            sum.absorb(one);
            next += 1;
        }
    }
    drop(each_store);
    for line in net.lane_report() {
        sum.say(line);
    }
    if !sum.failures.is_empty() && sum.stores_ok == 0 {
        return Err(sum.failures[0].1.clone());
    }
    Ok(sum)
}

/// "recreational", "medical" or "hybrid" from a storefront's license types, when they say.
fn registry_license(licenses: &[sources::registry::License]) -> Option<&'static str> {
    let rec = licenses.iter().any(|l| normalize::js_re!("Retailer|Microbusiness", "i").is_match(l.kind.as_deref().unwrap_or("")));
    let med = licenses.iter().any(|l| normalize::js_re!("Provisioning|^Dispensary$", "i").is_match(l.kind.as_deref().unwrap_or("")));
    match (rec, med) {
        (true, true) => Some("hybrid"),
        (true, false) => Some("recreational"),
        (false, true) => Some("medical"),
        _ => None,
    }
}

/// A license list entry as a listing.
fn registry_listing(s: &sources::registry::RegistryStore, st: State) -> sources::SourceStore {
    use serde_json::{json, Value};
    let opt = |v: &Option<String>| v.as_ref().map_or(Value::Null, |x| json!(x));
    sources::SourceStore {
        source: "registry",
        source_store_id: s.id.clone(),
        slug: json!(s.id),
        name: json!(s.name),
        address: opt(&s.address),
        city: opt(&s.city),
        state: Some(st.usps().to_owned()),
        zip: opt(&s.zip),
        phone: opt(&s.phone),
        lat: json!(s.lat.unwrap_or(0.0)),
        lon: json!(s.lon.unwrap_or(0.0)),
        menu_url: Value::Null,
        has_menu: Some(false),
        taxes_included_flag: Value::Null,
        says_out_the_door: None,
        hours: None,
        timezone: Value::Null,
        license_type: registry_license(&s.licenses).map_or(Value::Null, |l| json!(l)),
        license_number: s.licenses.first().map_or(Value::Null, |l| json!(l.number)),
        services: Value::Null,
        paid_placement: None,
        website: opt(&s.website),
        deals: vec![],
        keep_deals_prefix: None,
        raw: Value::Null,
    }
}

/// A state's license list: every licensed storefront, matched to the stores the apps list (the same store scoring), and
/// the rest added as stores with no menu online. Map positions are kept from earlier runs, so only new or moved
/// addresses go to the geocoder.
pub async fn registry(net: &Net, store: &Store, st: State, known_area: bool) -> Result<Summary, String> {
    let e = |e: crate::Error| e.to_string();
    let mut sum = Summary::default();
    if !sources::registry::STATES.contains(&st.usps()) {
        return Err(format!("No license list for {st} yet"));
    }
    let log = std::sync::Mutex::new(Vec::new());
    let mut list = sources::registry::list_registry(net, st.usps(), &|l: &str| log.lock().unwrap().push(l.to_owned())).await.map_err(|e| e.to_string())?;
    sum.log.extend(log.lock().unwrap().drain(..));
    if list.is_empty() {
        return Err(format!("{st}'s license list came back empty"));
    }
    {
        let r = store.read().map_err(e)?;
        let mut placed: HashMap<String, (Option<String>, Option<f64>, Option<f64>)> = HashMap::new();
        for (sid, l) in r.listings_of(Source::Registry).map_err(e)? {
            if r.opt_text(l.state).map_err(e)?.as_deref() == Some(st.usps()) {
                placed.insert(sid, (r.opt_text(l.address).map_err(e)?, l.lat, l.lon));
            }
        }
        for s in &mut list {
            if let Some((address, Some(lat), lon)) = placed.get(&s.id)
                && s.lat.is_none()
                && *address == s.address
                && *lat != 0.0
            {
                s.lat = Some(*lat);
                s.lon = *lon;
            }
        }
    }
    sources::registry::geocode(net, &mut list, &|l: &str| log.lock().unwrap().push(l.to_owned())).await.map_err(|e| e.to_string())?;
    sum.log.extend(log.lock().unwrap().drain(..));
    sum.stores_total = list.len();
    let (mut added, mut matched, mut unplaced) = (0, 0, 0);
    let t = now();
    for (n, s) in list.iter().enumerate() {
        let tag = format!("[{}/{}] {}", n + 1, list.len(), s.name);
        let mut src = registry_listing(s, st);
        let result = (|| -> Result<Option<(u32, bool, bool)>, String> {
            let mut w = store.write().map_err(e)?;
            let linked = w.store_source(Source::Registry, &s.id).map_err(e)?.is_some();
            let mut link_to = None;
            if s.lat.is_none() && !linked {
                // No map position: only link it to a store an app lists at the same address, never add it on its own.
                let Some((c, _, _)) = save::find_match(&w, &src, Source::Registry).map_err(e)? else { return Ok(None) };
                let at = w.store(c.id).map_err(e)?.ok_or("matched store is gone")?;
                src.lat = serde_json::json!(f64::from(at.lat_e6) / 1e6);
                src.lon = serde_json::json!(f64::from(at.lon_e6) / 1e6);
                link_to = Some(c.id);
            }
            let id = save::upsert_linked(&mut w, &src, Source::Registry, known_area, link_to, t).map_err(e)?;
            // New to potHole when no app lists the store it landed on.
            let others = w.sources_of(id).map_err(e)?.iter().any(|(_, l)| l.source != Source::Registry);
            w.commit().map_err(e)?;
            Ok(Some((id, linked, others)))
        })();
        match result {
            Ok(None) => {
                unplaced += 1;
                sum.stores_ok += 1;
                sum.say(format!(
                    "  {tag}: the geocoder couldn't place \"{}, {}\", not added",
                    s.address.as_deref().unwrap_or(""), s.city.as_deref().unwrap_or("")
                ));
            }
            Ok(Some((id, linked, others))) => {
                let is_new = !linked && !others;
                if is_new {
                    added += 1;
                } else if !linked {
                    matched += 1;
                }
                sum.stores_ok += 1;
                if !linked {
                    sum.say(format!("  {tag} ({})", if is_new { "added, no menu online".into() } else { format!("matched store {id}") }));
                }
            }
            Err(err) => {
                sum.stores_failed += 1;
                sum.failures.push((s.name.clone(), err.clone()));
                sum.say(format!("  {tag} FAILED: {err}"));
            }
        }
    }
    sum.say(format!(
        "registry {st}: {} licensed storefronts; {matched} newly matched to app stores, {added} added with no menu online, {unplaced} without a map position",
        list.len()
    ));
    // Storefronts no longer on the list: after two lists in a row without them, the store is noted as closed.
    let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
    let mut w = store.write().map_err(e)?;
    for (sid, mut l) in w.listings_of(Source::Registry).map_err(e)? {
        if ids.contains(&sid.as_str()) || w.opt_text(l.state).map_err(e)?.as_deref() != Some(st.usps()) {
            continue;
        }
        l.missing_count += 1;
        w.put_store_source(&sid, &l).map_err(e)?;
        if l.missing_count == save::MISSING_RUNS_FOR_CLOSED {
            let name = w.opt_text(l.name).map_err(e)?.unwrap_or_default();
            w.add_event(l.store_id, t, Some(Source::Registry), "closed", &format!("{name} is no longer on {st}'s license list")).map_err(e)?;
            sum.closed += 1;
        }
    }
    w.commit().map_err(e)?;
    Ok(sum)
}

/// Miles between two points on a sphere, as the TypeScript's `milesBetween` measures them (websites' Dutchie search).
fn haversine_miles(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = std::f64::consts::PI / 180.0;
    let a = (((lat2 - lat1) * r) / 2.0).sin().powi(2) + (lat1 * r).cos() * (lat2 * r).cos() * (((lon2 - lon1) * r) / 2.0).sin().powi(2);
    7917.5 * a.sqrt().asin()
}

/// A store's websites refresh: what each site in the area runs its menu on, the Dutchie store behind it when the
/// Dutchie refresh hasn't linked one, and the site's own menu (Dutchie storefront, Sweed or Shopify) for a store with no
/// menu from a higher source.
pub async fn websites(net: &Net, store: &Store, args: &Args) -> Result<Summary, String> {
    use serde_json::json;
    let e = |e: crate::Error| e.to_string();
    let mut sum = Summary::default();
    let keep = inside(store, args).map_err(e)?;
    struct Here {
        id: u32,
        name: String,
        address: Option<String>,
        city: Option<String>,
        state: Option<String>,
        zip: Option<String>,
        phone: Option<String>,
        license: Option<&'static str>,
        lat: f64,
        lon: f64,
        website: Option<String>,
        on_dutchie: bool,
    }
    let (rows, brands) = {
        let r = store.read().map_err(e)?;
        let b = &args.bbox;
        let mut rows = Vec::new();
        for id in r.stores_in_box(b.min_lat, b.min_lon, b.max_lat, b.max_lon).map_err(e)? {
            let Some(s) = r.store(id).map_err(e)? else { continue };
            let listings = r.sources_of(id).map_err(e)?;
            // The website the first of Weedmaps, Dutchie and Leafly gives (any other source after them).
            let rank = |src: Source| [Source::Weedmaps, Source::Dutchie, Source::Leafly].iter().position(|x| *x == src).unwrap_or(9);
            let mut with_site: Vec<_> = listings.iter().filter(|(_, l)| l.website.is_some() && l.source != Source::Website).collect();
            with_site.sort_by_key(|(_, l)| rank(l.source));
            rows.push(Here {
                id,
                name: r.text(s.name).map_err(e)?.unwrap_or_default(),
                address: r.opt_text(s.address).map_err(e)?,
                city: r.opt_text(s.city).map_err(e)?,
                state: s.state.map(|st| st.usps().to_owned()),
                zip: r.opt_text(s.zip).map_err(e)?,
                phone: r.opt_text(s.phone).map_err(e)?,
                license: s.license.map(|l| l.text()),
                lat: f64::from(s.lat_e6) / 1e6,
                lon: f64::from(s.lon_e6) / 1e6,
                website: match with_site.first() {
                    Some((_, l)) => r.opt_text(l.website).map_err(e)?,
                    None => None,
                },
                on_dutchie: listings.iter().any(|(_, l)| l.source == Source::Dutchie),
            });
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        (rows, known_brands(store, &r).map_err(e)?)
    };
    let total = rows.len();
    let stores: Vec<Here> = rows.into_iter().filter(|r| r.website.is_some() && keep(r.lon, r.lat)).collect();
    sum.stores_total = stores.len();
    sum.say(format!("websites: {} stores in the area have a website ({total} stores in the box)", stores.len()));
    for (n, st) in stores.iter().enumerate() {
        let tag = format!("[{}/{}] {}", n + 1, stores.len(), st.name);
        let site = st.website.clone().unwrap();
        let url = if normalize::js_re!(r"^https?:\/\/", "i").is_match(&site) { site } else { format!("https://{site}") };
        let check = match sources::websites::check_site(net, &url).await {
            Ok(c) => c,
            Err(err) => sources::websites::SiteCheck {
                url: url.clone(), platform: "unreachable".into(), dutchie_id: None, storefront_url: None,
                note: Some(err.to_string().chars().take(200).collect()),
            },
        };
        let mut text = check.platform.clone();
        let mut menu: Option<MenuResult> = None;
        let mut what = Saved::None("no menu".into());
        let mut dutchie_id = check.dutchie_id.clone();
        let result: Result<(), String> = async {
            if !st.on_dutchie && (dutchie_id.is_some() || normalize::js_re!("dutchie", "i").is_match(&check.platform)) {
                // The Dutchie store behind the site, when the Dutchie refresh hasn't linked one.
                let mut raw = match &dutchie_id {
                    Some(id) => sources::dutchie::store_by_id(net, id).await.map_err(|e| e.to_string())?,
                    None => None,
                };
                if raw.is_none() {
                    let mut best: Option<(serde_json::Value, f64)> = None;
                    for d in sources::dutchie::stores_near(net, st.lat, st.lon, 1.0).await.map_err(|e| e.to_string())? {
                        let c = d.pointer("/location/geometry/coordinates");
                        let (lon, lat) = (c.and_then(|c| c.get(0)).and_then(serde_json::Value::as_f64).unwrap_or(0.0), c.and_then(|c| c.get(1)).and_then(serde_json::Value::as_f64).unwrap_or(0.0));
                        let ds = sources::dutchie::to_source_store(&d, vec![]);
                        let name = normalize::js::string_of(Some(&ds.name));
                        let (address, city, phone) = (save_text(&ds.address), save_text(&ds.city), save_text(&ds.phone));
                        let listing = save::Listing { source: Source::Dutchie, name: &name, address: address.as_deref(), city: city.as_deref(), phone: phone.as_deref() };
                        let here = save::Candidate {
                            id: st.id, name: st.name.clone(), address: st.address.clone(), city: st.city.clone(), phone: st.phone.clone(),
                            miles: haversine_miles(st.lat, st.lon, lat, lon), sources: vec![],
                        };
                        let (score, _) = save::match_score(&listing, &here);
                        if score >= save::MATCH_THRESHOLD && best.as_ref().is_none_or(|b| score > b.1) {
                            best = Some((d, score));
                        }
                    }
                    raw = best.map(|b| b.0);
                }
                match raw {
                    Some(raw) => {
                        dutchie_id = Some(normalize::js::string_of(raw.get("id")));
                        let (m, w) = save_dutchie_store(net, store, &raw, args, &brands, Some(st.id), &mut sum).await?;
                        text.push_str(&format!(", Dutchie store {}: {}", normalize::js::string_of(raw.get("name")), saved_text(&w)));
                        menu = m;
                        what = w;
                    }
                    None => text.push_str(", no Dutchie store found"),
                }
            } else if (check.storefront_url.is_some() || check.platform == "Sweed" || check.platform == "Shopify") && !args.no_menus {
                // The site's own menu, for a store with no menu from a higher source.
                let higher = save::menu_from_higher(&store.read().map_err(e)?, st.id, Source::Website, now()).map_err(e)?;
                if let Some(h) = higher {
                    text.push_str(&format!(", menu taken from {}", save::source_name(h)));
                } else {
                    let mut menu_url = check.storefront_url.clone().unwrap_or(check.url.clone());
                    let m = match sources::websites::read_menu(net, &check, st.license, Some(&brands)).await {
                        Ok(Some((items, u))) => {
                            menu_url = u;
                            MenuResult::Ok(items)
                        }
                        Ok(None) => MenuResult::Failed(format!("no {} menu items on the site", check.platform)),
                        Err(err) => MenuResult::Failed(err.to_string()),
                    };
                    let site = url::Url::parse(&menu_url).map_err(|e| e.to_string())?;
                    let opt = |v: &Option<String>| v.as_ref().map_or(serde_json::Value::Null, |x| json!(x));
                    let src = sources::SourceStore {
                        source: "website", source_store_id: menu_url.clone(), slug: json!(site.host_str().unwrap_or("")),
                        name: json!(st.name), address: opt(&st.address), city: opt(&st.city), state: st.state.clone(),
                        zip: opt(&st.zip), phone: opt(&st.phone), lat: json!(st.lat), lon: json!(st.lon), menu_url: json!(menu_url),
                        has_menu: Some(true), taxes_included_flag: serde_json::Value::Null, says_out_the_door: None, hours: None,
                        timezone: serde_json::Value::Null, license_type: serde_json::Value::Null, license_number: serde_json::Value::Null,
                        services: serde_json::Value::Null, paid_placement: None, website: json!(site.origin().ascii_serialization()),
                        deals: vec![], keep_deals_prefix: None, raw: serde_json::Value::Null,
                    };
                    let t = now();
                    let mut w = store.write().map_err(e)?;
                    save::upsert_linked(&mut w, &src, Source::Website, args.known_area, Some(st.id), t).map_err(e)?;
                    what = save::save_menu(&mut w, st.id, Source::Website, &src.source_store_id, &m, t).map_err(e)?;
                    if matches!(what, Saved::Fresh(n) | Saved::Same(n) if n > 0) {
                        save::drop_other_menus(&mut w, st.id, Source::Website, t).map_err(e)?;
                    }
                    w.commit().map_err(e)?;
                    text.push_str(&format!(", menu from the site: {}", saved_text(&what)));
                    menu = Some(m);
                }
            }
            let t = now();
            let mut w = store.write().map_err(e)?;
            let site = model::Website {
                url: w.string(&check.url).map_err(e)?,
                platform: w.string(&check.platform).map_err(e)?,
                dutchie_id: w.opt_string(dutchie_id.as_deref()).map_err(e)?,
                storefront_url: w.opt_string(check.storefront_url.as_deref()).map_err(e)?,
                note: w.opt_string(check.note.as_deref()).map_err(e)?,
                checked_at: t,
            };
            w.put_website(st.id, &site).map_err(e)?;
            w.commit().map_err(e)?;
            Ok(())
        }
        .await;
        match result {
            Ok(()) => {
                sum.tally(&st.name, menu.as_ref(), &what);
                let note = check.note.as_ref().map_or(String::new(), |n| format!(" ({n})"));
                sum.say(format!("  {tag}: {text}{note}"));
            }
            Err(err) => {
                sum.stores_failed += 1;
                sum.failures.push((st.name.clone(), err.clone()));
                sum.say(format!("  {tag} FAILED: {err}"));
            }
        }
    }
    Ok(sum)
}

/// A listing field's text (`String(v)`), or None for null.
fn save_text(v: &serde_json::Value) -> Option<String> {
    (!v.is_null()).then(|| normalize::js::string_of(Some(v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_windows() {
        assert_eq!(stable_hours(0), 0.0);
        assert_eq!(stable_hours(9), 0.0);
        assert_eq!(stable_hours(10), 0.0);
        assert_eq!(stable_hours(30), 0.0);
    }

    #[test]
    fn spread() {
        assert_eq!(spread_each(30.0, 70, 10), std::time::Duration::from_secs(30));
        assert_eq!(spread_each(30.0, 5, 5), std::time::Duration::from_secs(1800));
        assert!(spread_each(0.0, 70, 0).is_zero());
    }

    #[test]
    fn leafly_slugs() {
        assert_eq!(town_slug("St. Mary's"), "st-marys");
        assert_eq!(town_slug("O’Fallon"), "ofallon");
        assert_eq!(town_slug(" New  Buffalo "), "new-buffalo");
        assert_eq!(leafly_slug(State::parse("NY").unwrap()), "new-york");
    }
}
