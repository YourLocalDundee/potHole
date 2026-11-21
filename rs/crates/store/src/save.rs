//! Writes what the sources hand on into the store and merges the same storefront across sources (`src/ingest/save.ts`).

use crate::{MenuHash, Result, View, Writer};
use model::{
    Bits, Deal, DealKind, Eligibility, Form, Item, License, NameParts, Potency, PotencyUnit, Price, PricePoint, ProductType,
    Service, Source, State, Store as StoreRow, StoreSource, StrainSource, StrainType, Terpene, Time, Weekdays,
};
use normalize::js::string_of;
use normalize::stores::{core_name, normalize_address, phone_digits, similarity, street_number};
use serde_json::Value;
use sources::{NormalizedItem, SourceDeal, SourceStore};

/// When two sources disagree, the store's main details come from the higher one. The state's license list comes last:
/// its map positions are geocoded street addresses, the apps' are the stores' own.
pub const SOURCE_PRIORITY: [Source; 6] =
    [Source::Weedmaps, Source::Dutchie, Source::Jane, Source::Leafly, Source::Website, Source::Registry];

/// One menu per store: the first source in this order that has one, so a store isn't listed twice. Dutchie first
/// (Joseph, 2026-10-16): it hides sold-out sizes and shows stock.
pub const MENU_PRIORITY: [Source; 5] = [Source::Dutchie, Source::Weedmaps, Source::Jane, Source::Website, Source::Leafly];

pub fn source_name(s: Source) -> &'static str {
    match s {
        Source::Weedmaps => "Weedmaps",
        Source::Dutchie => "Dutchie",
        Source::Jane => "Jane",
        Source::Leafly => "Leafly",
        Source::Website => "the store's website",
        Source::Registry => "the state's license list",
    }
}

/// A candidate store is the same storefront when its score reaches this.
pub const MATCH_THRESHOLD: f64 = 0.5;
/// A store missing from this many refreshes of its area in a row counts as closed.
pub const MISSING_RUNS_FOR_CLOSED: u32 = 2;

/// A stored store a listing might be.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: u32,
    pub name: String,
    pub address: Option<String>,
    pub city: Option<String>,
    pub phone: Option<String>,
    pub miles: f64,
    pub sources: Vec<Source>,
}

/// The listing's fields that matching reads.
pub struct Listing<'a> {
    pub source: Source,
    pub name: &'a str,
    pub address: Option<&'a str>,
    pub city: Option<&'a str>,
    pub phone: Option<&'a str>,
}

/// "Suite 4", "Ste. B", "#12", "Unit 3" -> "4", "b", "12", "3".
fn unit_of(a: Option<&str>) -> Option<String> {
    normalize::js_re!(r"(?:\bsuite|\bste\.?|\bunit|\bapt\.?|\bbldg\.?|#)\s*([a-z0-9-]+)\b", "i")
        .captures(a.unwrap_or(""))
        .map(|m| m[1].to_lowercase())
}

/// How likely a listing and a stored store are the same storefront, from 0 to about 1, with the reasons. Phone, street
/// number, street name, store name, distance and city each add or take away points (the way record-linkage tools like
/// Splink weigh evidence), instead of one pass/fail rule.
pub fn match_score(s: &Listing, c: &Candidate) -> (f64, Vec<String>) {
    if c.sources.contains(&s.source) {
        return (0.0, vec!["already has a listing from this source".into()]);
    }
    let mut score = 0.0;
    let mut why = Vec::new();
    if let (Some(p1), Some(p2)) = (phone_digits(s.phone), phone_digits(c.phone.as_deref())) {
        if p1 == p2 {
            score += 0.45;
            why.push("same phone".into());
        } else {
            score -= 0.05;
        }
    }
    let (n1, n2) = (street_number(s.address), street_number(c.address.as_deref()));
    if let (Some(a), Some(b)) = (&n1, &n2) {
        if a == b {
            score += 0.2;
            why.push("same street number".into());
        } else {
            score -= 0.3;
            why.push("different street number".into());
        }
    }
    let street = similarity(&normalize_address(s.address), &normalize_address(c.address.as_deref()));
    score += 0.2 * street;
    if street > 0.6 {
        why.push(format!("address {}% alike", normalize::js::round(street * 100.0)));
    }
    let name = similarity(&core_name(s.name, s.city), &core_name(&c.name, c.city.as_deref()));
    score += 0.2 * name;
    if name > 0.6 {
        why.push(format!("name {}% alike", normalize::js::round(name * 100.0)));
    }
    let city = s.city.unwrap_or("");
    let same_city = !normalize::js::trim(city).is_empty() && city.to_lowercase() == c.city.as_deref().unwrap_or("").to_lowercase();
    if same_city {
        score += 0.05;
    }
    // The same street address in the same city outweighs map pins, which are often wrong.
    let same_address = n1.is_some() && n1 == n2 && street > 0.8 && same_city;
    if same_address {
        score += 0.15;
        why.push("same address".into());
    }
    // Two suites at one street address are two stores.
    if let (Some(u1), Some(u2)) = (unit_of(s.address), unit_of(c.address.as_deref()))
        && u1 != u2
    {
        score -= 0.4;
        why.push(format!("suite {u1} vs {u2}"));
    }
    if c.miles < 0.1 {
        score += 0.15;
    } else if c.miles < 0.5 {
        score += 0.1;
    } else if c.miles < 1.0 {
        score += 0.05;
    } else if c.miles > 3.0 && !same_address {
        score -= 0.2;
        why.push(format!("{:.1} mi apart", c.miles));
    }
    (normalize::js::round(score * 1000.0) / 1000.0, why)
}

fn text(v: &Value) -> Option<String> {
    (!v.is_null()).then(|| string_of(Some(v)))
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// Matches a listing against nearby stored stores: the best candidate at or above the threshold.
pub fn find_match(w: &Writer, s: &SourceStore, source: Source) -> Result<Option<(Candidate, f64, Vec<String>)>> {
    let (Some(lat), Some(lon)) = (number(&s.lat), number(&s.lon)) else { return Ok(None) };
    let name = text(&s.name).unwrap_or_default();
    let (address, city, phone) = (text(&s.address), text(&s.city), text(&s.phone));
    let listing = Listing { source, name: &name, address: address.as_deref(), city: city.as_deref(), phone: phone.as_deref() };
    let state = s.state.as_deref().and_then(State::parse);
    let mut best: Option<(Candidate, f64, Vec<String>)> = None;
    for (id, miles) in w.candidates(lat, lon, city.as_deref().unwrap_or(""), state, phone_digits(phone.as_deref()).as_deref())? {
        let Some(st) = w.store(id)? else { continue };
        let c = Candidate {
            id,
            name: w.text(st.name)?.unwrap_or_default(),
            address: w.opt_text(st.address)?,
            city: w.opt_text(st.city)?,
            phone: w.opt_text(st.phone)?,
            miles,
            // A listing restored from a phone's state file (`unpack`) is the store's old listing, not another storefront's:
            // the fresh one should find this store. minime has none.
            sources: w.sources_of(id)?.iter().filter(|(sid, _)| !sid.starts_with(crate::unpack::RESTORED)).map(|(_, l)| l.source).collect(),
        };
        let (score, why) = match_score(&listing, &c);
        if score >= MATCH_THRESHOLD && best.as_ref().is_none_or(|b| score > b.1) {
            best = Some((c, score, why));
        }
    }
    Ok(best)
}

/// The listing's services as bits; None when the source says nothing.
fn services(v: &Value) -> Option<Bits> {
    v.as_array().map(|list| Bits::of(list.iter().filter_map(|s| s.as_str()).filter_map(Service::from_text)))
}

/// `timezone` with the old names the sources still send made current.
fn zone(v: &Value) -> Option<String> {
    text(v).map(|z| normalize::hours::canonical_zone(&z).to_owned())
}

/// Writes a listing, matched to its store (or a new one), with the store's details refreshed from its sources and the
/// listing's deals saved. `known_area`: this source has refreshed the area before, so a new listing is a new store.
pub fn upsert_source_store(w: &mut Writer, s: &SourceStore, source: Source, known_area: bool, now: Time) -> Result<u32> {
    upsert_linked(w, s, source, known_area, None, now)
}

/// `upsert_source_store`, with a new listing linked straight to `link_to` instead of matched (a store's website, or a
/// license list entry placed by the store an app lists at its address).
pub fn upsert_linked(w: &mut Writer, s: &SourceStore, source: Source, known_area: bool, link_to: Option<u32>, now: Time) -> Result<u32> {
    let sid = s.source_store_id.as_str();
    let name = text(&s.name).unwrap_or_default();
    let before = w.store_source(source, sid)?;
    let store_id = match &before {
        Some(b) => {
            let old_name = w.opt_text(b.name)?;
            if old_name.as_deref().is_some_and(|n| n != name) {
                let detail = format!("{} name changed from \"{}\" to \"{name}\"", source.text(), old_name.unwrap());
                w.add_event(b.store_id, now, Some(source), "renamed", &detail)?;
            }
            let (old_lic, new_lic) = (w.opt_text(b.license_number)?, text(&s.license_number));
            if let (Some(o), Some(n)) = (&old_lic, &new_lic)
                && o != n
            {
                let detail = format!("license number changed from {o} to {n} (often a new owner)");
                w.add_event(b.store_id, now, Some(source), "license_changed", &detail)?;
            }
            if b.missing_count >= MISSING_RUNS_FOR_CLOSED {
                w.add_event(b.store_id, now, Some(source), "reopened", &format!("listed on {} again", source.text()))?;
            }
            b.store_id
        }
        None if link_to.is_some() => link_to.unwrap(),
        None => match find_match(w, s, source)? {
            Some((c, _, _)) => {
                if similarity(&core_name(&c.name, c.city.as_deref()), &core_name(&name, text(&s.city).as_deref())) < 0.6 {
                    w.add_flag(c.id, &format!("listed as \"{}\" and as \"{name}\" ({})", c.name, source.text()))?;
                }
                if c.miles > 0.5 {
                    w.add_flag(c.id, &format!("{} map pin is {:.1} mi from the other source's pin", source.text(), c.miles))?;
                }
                c.id
            }
            None => {
                let id = w.new_store_id();
                let row = StoreRow {
                    id,
                    name: w.string(&name)?,
                    address: w.opt_string(text(&s.address).as_deref())?,
                    city: w.opt_string(text(&s.city).as_deref())?,
                    state: s.state.as_deref().and_then(State::parse),
                    zip: w.opt_string(text(&s.zip).as_deref())?,
                    phone: w.opt_string(text(&s.phone).as_deref())?,
                    lat_e6: model::e6(number(&s.lat).unwrap_or(0.0)),
                    lon_e6: model::e6(number(&s.lon).unwrap_or(0.0)),
                    hours: None,
                    timezone: None,
                    license: None,
                    license_number: None,
                    services: None,
                    created_at: now,
                    updated_at: now,
                };
                w.put_store(&row)?;
                if known_area {
                    w.add_event(id, now, Some(source), "opened", &format!("new {} listing: {name}", source.text()))?;
                }
                id
            }
        },
    };

    // COALESCE(new, old) for the fields a source sometimes leaves out.
    let keep = |new: Option<model::StrId>, old: Option<model::StrId>| new.or(old);
    let b = before.as_ref();
    let listing = StoreSource {
        store_id,
        source,
        slug: w.opt_string(text(&s.slug).as_deref())?,
        name: w.opt_string(Some(&name))?,
        address: w.opt_string(text(&s.address).as_deref())?,
        city: w.opt_string(text(&s.city).as_deref())?,
        state: w.opt_string(s.state.as_deref())?,
        zip: w.opt_string(text(&s.zip).as_deref())?,
        phone: w.opt_string(text(&s.phone).as_deref())?,
        lat: number(&s.lat),
        lon: number(&s.lon),
        hours: s.hours.clone().or_else(|| b.and_then(|b| b.hours.clone())),
        timezone: { let z = w.opt_string(zone(&s.timezone).as_deref())?; keep(z, b.and_then(|b| b.timezone)) },
        license: text(&s.license_type).as_deref().and_then(License::from_text).or(b.and_then(|b| b.license)),
        license_number: { let l = w.opt_string(text(&s.license_number).as_deref())?; keep(l, b.and_then(|b| b.license_number)) },
        services: services(&s.services).or(b.and_then(|b| b.services)),
        website: { let site = w.opt_string(text(&s.website).as_deref())?; keep(site, b.and_then(|b| b.website)) },
        menu_url: w.opt_string(text(&s.menu_url).as_deref())?,
        has_menu: s.has_menu,
        taxes_included_flag: s.taxes_included_flag.as_bool().or(b.and_then(|b| b.taxes_included_flag)),
        says_out_the_door: s.says_out_the_door.or(b.and_then(|b| b.says_out_the_door)),
        paid_placement: w.opt_string(s.paid_placement.as_deref())?,
        menu_status: b.and_then(|b| b.menu_status),
        menu_note: b.and_then(|b| b.menu_note),
        fetched_at: now,
        menu_fetched_at: b.and_then(|b| b.menu_fetched_at),
        last_seen_at: Some(now),
        got_at: b.and_then(|b| b.got_at),
        missing_count: 0,
    };
    w.put_store_source(sid, &listing)?;
    refresh_store(w, store_id, now)?;
    save_deals(w, store_id, source, s, now)?;
    Ok(store_id)
}

/// The store's main details follow the highest-priority source that lists it; hours, time zone, license and services
/// the first source in that order that has them.
pub fn refresh_store(w: &mut Writer, store_id: u32, now: Time) -> Result<()> {
    let Some(mut st) = w.store(store_id)? else { return Ok(()) };
    let mut listings: Vec<StoreSource> = w.sources_of(store_id)?.into_iter().map(|(_, l)| l).collect();
    listings.sort_by_key(|l| SOURCE_PRIORITY.iter().position(|s| *s == l.source));
    if let Some(top) = listings.first() {
        st.name = top.name.unwrap_or(st.name);
        st.address = top.address;
        st.city = top.city;
        st.state = w.opt_text(top.state)?.as_deref().and_then(State::parse);
        st.zip = top.zip;
        st.phone = top.phone;
        if let (Some(lat), Some(lon)) = (top.lat, top.lon) {
            st.lat_e6 = model::e6(lat);
            st.lon_e6 = model::e6(lon);
        }
        st.updated_at = now;
    }
    st.hours = listings.iter().find_map(|l| l.hours.clone());
    st.timezone = listings.iter().find_map(|l| l.timezone);
    st.license = listings.iter().find_map(|l| l.license);
    st.license_number = listings.iter().find_map(|l| l.license_number);
    st.services = listings.iter().find_map(|l| l.services);
    w.put_store(&st)
}

/// Replaces this source's deals for the store with the ones in the listing. Deals whose id starts with the listing's
/// `keepDealsPrefix` stay (their feed failed).
fn save_deals(w: &mut Writer, store_id: u32, source: Source, s: &SourceStore, now: Time) -> Result<()> {
    let keep = s.keep_deals_prefix.clone().flatten();
    for (id, _) in w.deals_of(store_id, source)? {
        if !s.deals.iter().any(|d| d.source_deal_id == id) && keep.as_deref().is_none_or(|k| !id.starts_with(k)) {
            w.delete_deal(store_id, source, &id)?;
        }
    }
    for d in &s.deals {
        let deal = to_deal(w, store_id, d, now)?;
        w.put_deal(source, &d.source_deal_id, &deal)?;
    }
    Ok(())
}

fn to_deal(w: &mut Writer, store_id: u32, d: &SourceDeal, now: Time) -> Result<Deal> {
    Ok(Deal {
        store_id,
        title: w.string(&d.title)?,
        kind: d.kind.and_then(DealKind::from_text),
        pct: d.pct,
        amount: d.amount,
        eligibility: Bits::of(d.eligibility.iter().filter_map(|e| Eligibility::from_text(e))),
        weekdays: Weekdays::of(d.weekdays.iter().copied()),
        ends_at: d.ends_at.as_deref().and_then(parse_time),
        discount_label: w.opt_string(d.discount_label.as_deref())?,
        detail: w.opt_string(d.detail.clone().flatten().as_deref())?,
        fetched_at: now,
    })
}

/// An ISO time as the sources and the TypeScript write it ("2026-11-01T23:59:00.000Z").
pub fn parse_time(s: &str) -> Option<Time> {
    s.parse::<jiff::Timestamp>().ok().map(|t| Time(t.as_millisecond()))
}

/// After a full listing of an area: listings this source had there before but not this time get their missing count
/// raised, and a "closed" event when it reaches `MISSING_RUNS_FOR_CLOSED`. Returns how many closed.
pub fn mark_missing(w: &mut Writer, source: Source, seen: &[String], bbox: &sources::Bbox, now: Time) -> Result<u32> {
    let mut closed = 0;
    for (sid, mut l) in w.listings_of(source)? {
        let inside = l.lat.zip(l.lon).is_some_and(|(lat, lon)| {
            lat >= bbox.min_lat && lat <= bbox.max_lat && lon >= bbox.min_lon && lon <= bbox.max_lon
        });
        if !inside || seen.contains(&sid) {
            continue;
        }
        l.missing_count += 1;
        w.put_store_source(&sid, &l)?;
        if l.missing_count == MISSING_RUNS_FOR_CLOSED {
            let name = w.opt_text(l.name)?.unwrap_or_default();
            let detail = format!("{name} missing from the last {MISSING_RUNS_FOR_CLOSED} {} refreshes", source.text());
            w.add_event(l.store_id, now, Some(source), "closed", &detail)?;
            closed += 1;
        }
    }
    Ok(closed)
}

/// A refresh that comes back with less than this share of the stored menu is kept back while the stored menu is still
/// recent (a throttled or partial answer is the usual cause).
const KEEP_IF_BELOW: f64 = 0.5;
const KEEP_WHILE_YOUNGER_THAN_HOURS: f64 = 48.0;

pub enum MenuResult {
    Ok(Vec<NormalizedItem>),
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub enum Saved {
    Fresh(usize),
    /// The refresh gave the same menu as last time (`MenuHash`): only its time was written.
    Same(usize),
    Kept(String, usize),
    None(String),
}

/// Saves a menu refresh, or keeps the last good menu when the refresh failed, came back empty, or shrank to under half
/// while the stored menu is less than 48 hours old.
pub fn save_menu(w: &mut Writer, store_id: u32, source: Source, sid: &str, result: &MenuResult, now: Time) -> Result<Saved> {
    let stored = w.items_of_source(store_id, source)?.iter().filter(|(_, i)| i.removed_at.is_none()).count();
    let mut listing = w.store_source(source, sid)?;
    let age_h = listing.as_ref().and_then(|l| l.menu_fetched_at).map(|t| (now.0 - t.0) as f64 / 3_600_000.0);
    let keep_reason = match result {
        MenuResult::Failed(e) => Some(format!("refresh failed: {e}")),
        MenuResult::Ok(items) if items.is_empty() && stored > 0 => Some("refresh came back empty".into()),
        MenuResult::Ok(items)
            if stored > 0 && (items.len() as f64) < stored as f64 * KEEP_IF_BELOW && age_h.is_some_and(|a| a < KEEP_WHILE_YOUNGER_THAN_HOURS) =>
        {
            Some(format!("refresh had {} items, stored menu has {stored}", items.len()))
        }
        _ => None,
    };
    if let Some(reason) = keep_reason {
        if let Some(l) = listing.as_mut() {
            l.menu_status = Some(w.string("kept")?);
            l.menu_note = Some(w.string(&reason)?);
            w.put_store_source(sid, l)?;
        }
        return Ok(if stored > 0 { Saved::Kept(format!("kept last menu ({reason})"), stored) } else { Saved::None(format!("no menu ({reason})")) });
    }
    let MenuResult::Ok(items) = result else { return Ok(Saved::None("no menu".into())) };
    // One source per store: the count goes in first, so a source fetched for its weekly check can take the store over
    // when it now carries more; otherwise its menu steps aside for the source ranked above it.
    if !items.is_empty() {
        count_menu(w, source, sid, items.len(), now)?;
        if let Some(h) = higher_in_order(w, store_id, source, now)? {
            let note = format!("menu taken from {}", source_name(h));
            drop_menu(w, store_id, source, "elsewhere", &note, now)?;
            return Ok(Saved::None(note));
        }
    }
    // The same menu as last time: its items, prices and history are already as they'd be written, so only the
    // listing's menu time moves (packing takes an item's time from it) and the day's snapshot is written.
    let hash = menu_hash(items);
    let last = w.menu_hash(source, sid)?;
    let same = !items.is_empty() && stored > 0 && listing.is_some() && last.is_some_and(|m| m.hash == hash);
    if same {
        put_snapshot(w, store_id, source, &unique_items(items), now)?;
    } else {
        replace_menu(w, store_id, source, items, now)?;
    }
    let m = match last {
        Some(m) if same => MenuHash { unchanged: m.unchanged.saturating_add(1), items: items.len() as u32, counted_at: now, ..m },
        _ => MenuHash { hash, changed_at: now, unchanged: 0, items: items.len() as u32, counted_at: now },
    };
    w.put_menu_hash(source, sid, &m)?;
    if let Some(l) = listing.as_mut() {
        l.menu_status = Some(w.string("fresh")?);
        l.menu_note = None;
        l.menu_fetched_at = Some(now);
        w.put_store_source(sid, l)?;
    }
    Ok(if same { Saved::Same(items.len()) } else { Saved::Fresh(items.len()) })
}

/// Every this many checks in a row that found a menu unchanged, it's read in full anyway (a change the cheap check
/// can't see: about every 3 days at 12-hour refreshes).
const FULL_READ_EVERY: u32 = 6;

/// Whether a source's cheap check (`menu_unchanged`) can stand for reading the menu: the listing has a fresh menu read at
/// `menu_fetched_at`, the source says nothing changed after it (`newest`, ms) and, when it gives one, the item count is
/// the same; and it isn't this menu's turn to be read in full.
pub fn can_skip_read(v: &impl View, source: Source, sid: &str, newest: Option<i64>, count: Option<usize>) -> Result<bool> {
    let Some(l) = v.store_source(source, sid)? else { return Ok(false) };
    let Some(read_at) = l.menu_fetched_at else { return Ok(false) };
    if v.opt_text(l.menu_status)?.as_deref() != Some("fresh") {
        return Ok(false);
    }
    let Some(m) = v.menu_hash(source, sid)? else { return Ok(false) };
    if m.items == 0 || m.unchanged % FULL_READ_EVERY == FULL_READ_EVERY - 1 {
        return Ok(false);
    }
    if count.is_some_and(|c| c != m.items as usize) {
        return Ok(false);
    }
    Ok(newest.is_some_and(|t| t <= read_at.0))
}

/// Whether a cheap check that costs a request is worth asking: only for a menu found unchanged last time. Most
/// menus change between refreshes (Weedmaps, 2026-11-18: 79 of 80 in a run), and for those it's a wasted request.
pub fn worth_checking(v: &impl View, source: Source, sid: &str) -> Result<bool> {
    Ok(v.menu_hash(source, sid)?.is_some_and(|m| m.unchanged > 0))
}

/// The menu checked and unchanged without reading it: as `save_menu` with the same menu, its time moves, the check is
/// counted, and the day's snapshot is copied from the last one.
pub fn menu_unchanged(w: &mut Writer, store_id: u32, source: Source, sid: &str, now: Time) -> Result<Saved> {
    let day = now.0.div_euclid(86_400_000) as i32;
    if w.snapshot(store_id, source, day)?.is_none() {
        for back in 1..=14 {
            if let Some(s) = w.snapshot(store_id, source, day - back)? {
                w.put_snapshot(store_id, source, day, &s)?;
                break;
            }
        }
    }
    let Some(m) = w.menu_hash(source, sid)? else { return Ok(Saved::None("no menu".into())) };
    w.put_menu_hash(source, sid, &MenuHash { unchanged: m.unchanged.saturating_add(1), counted_at: now, ..m })?;
    if let Some(mut l) = w.store_source(source, sid)? {
        l.menu_status = Some(w.string("fresh")?);
        l.menu_note = None;
        l.menu_fetched_at = Some(now);
        w.put_store_source(sid, &l)?;
    }
    Ok(Saved::Same(m.items as usize))
}

/// A menu's hash: XXH3 of its normalized items as JSON, in the order the source gave them.
pub fn menu_hash(items: &[NormalizedItem]) -> u64 {
    xxhash_rust::xxh3::xxh3_64(&serde_json::to_vec(items).unwrap_or_default())
}

/// One per source item id (a source occasionally repeats an item across pages): the last one, in the first's place.
fn unique_items(items: &[NormalizedItem]) -> Vec<&NormalizedItem> {
    let mut unique: Vec<&NormalizedItem> = Vec::new();
    for it in items {
        match unique.iter().position(|u| u.source_item_id == it.source_item_id) {
            Some(i) => unique[i] = it,
            None => unique.push(it),
        }
    }
    unique
}

/// The day's snapshot of the whole menu (the last refresh of the day wins), as the TypeScript writes it.
fn put_snapshot(w: &mut Writer, store_id: u32, source: Source, unique: &[&NormalizedItem], now: Time) -> Result<()> {
    let snapshot: Vec<Value> = unique
        .iter()
        .map(|it| {
            serde_json::json!([it.source_item_id, it.name, it.brand, it.product_type,
                it.prices.iter().map(|p| serde_json::json!([p.weight_g, p.price, p.original_price])).collect::<Vec<_>>()])
        })
        .collect();
    w.put_snapshot(store_id, source, now.0.div_euclid(86_400_000) as i32, &Value::Array(snapshot).to_string())
}

/// Takes down one source's menu for a store without a new one (its items are marked removed), and notes why on that
/// source's listings, e.g. the menu is stale or another source's menu is used instead.
pub fn drop_menu(w: &mut Writer, store_id: u32, source: Source, status: &str, note: &str, now: Time) -> Result<()> {
    replace_menu(w, store_id, source, &[], now)?;
    for (sid, mut l) in w.sources_of(store_id)? {
        if l.source == source {
            l.menu_status = Some(w.string(status)?);
            l.menu_note = Some(w.string(note)?);
            w.put_store_source(&sid, &l)?;
        }
    }
    Ok(())
}

fn has_menu(w: &impl View, store_id: u32, source: Source) -> Result<bool> {
    Ok(w.items_of_source(store_id, source)?.iter().any(|(_, i)| i.removed_at.is_none()))
}

/// A source's menu for the store was fetched within `KEEP_WHILE_YOUNGER_THAN_HOURS`. An older one is a menu its source
/// keeps failing to refresh ("kept") or a listing the source dropped, and stops standing in for the other sources'.
fn menu_is_current(w: &impl View, store_id: u32, source: Source, now: Time) -> Result<bool> {
    let newest = w.sources_of(store_id)?.into_iter().filter(|(_, l)| l.source == source).filter_map(|(_, l)| l.menu_fetched_at).max();
    Ok(newest.is_some_and(|t| ((now.0 - t.0) as f64 / 3_600_000.0) < KEEP_WHILE_YOUNGER_THAN_HOURS))
}

/// Each source is fetched for every store it lists at least this often, whatever the store's order, so the ranking
/// follows a source that has grown (Joseph, 2026-11-06: a weekly full check).
pub const FULL_CHECK_DAYS: i64 = 7;
/// Counts older than this don't rank a source (it stopped listing the store, or keeps failing).
const COUNT_KEPT_DAYS: i64 = 14;
/// The source holding the store's menu keeps it unless another carries this much more (no flip-flopping on a few items).
const HOLDER_MARGIN: f64 = 1.05;

/// Records how many items a source's menu had, for the store's order.
pub fn count_menu(w: &mut Writer, source: Source, sid: &str, items: usize, now: Time) -> Result<()> {
    let m = match w.menu_hash(source, sid)? {
        Some(m) => MenuHash { items: items as u32, counted_at: now, ..m },
        None => MenuHash { hash: 0, changed_at: now, unchanged: 0, items: items as u32, counted_at: now },
    };
    w.put_menu_hash(source, sid, &m)
}

/// The store's sources in the order its menu is taken from ("One source per store", HANDOFF.md): by how many items
/// each carried at its last fetch (the source holding the menu now gets a 5% edge), ties and sources never counted in
/// `MENU_PRIORITY`'s order.
pub fn menu_order(w: &impl View, store_id: u32, now: Time) -> Result<Vec<Source>> {
    let mut counts = [0f64; MENU_PRIORITY.len()];
    for (sid, l) in w.sources_of(store_id)? {
        let Some(i) = MENU_PRIORITY.iter().position(|s| *s == l.source) else { continue };
        if let Some(m) = w.menu_hash(l.source, &sid)? {
            if now.0 - m.counted_at.0 < COUNT_KEPT_DAYS * 86_400_000 {
                counts[i] = counts[i].max(m.items as f64);
            }
        }
    }
    for (i, s) in MENU_PRIORITY.iter().enumerate() {
        if counts[i] > 0.0 && has_menu(w, store_id, *s)? {
            counts[i] *= HOLDER_MARGIN;
        }
    }
    let mut order: Vec<usize> = (0..MENU_PRIORITY.len()).collect();
    order.sort_by(|a, b| counts[*b].partial_cmp(&counts[*a]).unwrap_or(std::cmp::Ordering::Equal));
    Ok(order.into_iter().map(|i| MENU_PRIORITY[i]).collect())
}

/// A source ranked above this one in the store's order that has a current menu there.
fn higher_in_order(w: &impl View, store_id: u32, source: Source, now: Time) -> Result<Option<Source>> {
    for other in menu_order(w, store_id, now)? {
        if other == source {
            break;
        }
        if has_menu(w, store_id, other)? && menu_is_current(w, store_id, other, now)? {
            return Ok(Some(other));
        }
    }
    Ok(None)
}

/// Whether this source's weekly check of the store is due: none of its listings there was counted in
/// `FULL_CHECK_DAYS` (a store it doesn't list yet counts as due).
fn check_due(w: &impl View, store_id: u32, source: Source, now: Time) -> Result<bool> {
    let mut newest: Option<Time> = None;
    for (sid, l) in w.sources_of(store_id)? {
        if l.source == source {
            if let Some(m) = w.menu_hash(source, &sid)? {
                newest = newest.max(Some(m.counted_at));
            }
        }
    }
    Ok(newest.is_none_or(|t| now.0 - t.0 >= FULL_CHECK_DAYS * 86_400_000))
}

/// Before a fetch: the source ranked above this one that already has a current menu for the store, so this source
/// skips the menu; none when this one ranks first or its weekly check is due.
pub fn menu_from_higher(w: &impl View, store_id: u32, source: Source, now: Time) -> Result<Option<Source>> {
    if check_due(w, store_id, source, now)? {
        return Ok(None);
    }
    higher_in_order(w, store_id, source, now)
}

/// After a fresh menu from `source`: takes down the store's menus from sources ranked below it, and from those above
/// whose menus are no longer current, so the store is listed once.
pub fn drop_other_menus(w: &mut Writer, store_id: u32, source: Source, now: Time) -> Result<()> {
    let order = menu_order(w, store_id, now)?;
    let at = order.iter().position(|s| *s == source).unwrap_or(order.len());
    let note = format!("menu taken from {}", source_name(source));
    for (i, other) in order.iter().enumerate() {
        if i == at || !has_menu(w, store_id, *other)? {
            continue;
        }
        if i > at || !menu_is_current(w, store_id, *other, now)? {
            drop_menu(w, store_id, *other, "elsewhere", &note, now)?;
        }
    }
    Ok(())
}

/// Replaces one source's menu for a store with a fresh one. Items no longer on the menu are marked removed (not
/// deleted), a price's history gets a row when it changes, and the day's menu snapshot is saved.
pub fn replace_menu(w: &mut Writer, store_id: u32, source: Source, items: &[NormalizedItem], now: Time) -> Result<()> {
    let unique = unique_items(items);
    for (key, mut it) in w.items_of_source(store_id, source)? {
        let sid = crate::item_key_parts(&key).map(|p| p.2).unwrap_or_default();
        if it.removed_at.is_none() && !unique.iter().any(|u| u.source_item_id == sid) {
            it.removed_at = Some(now);
            w.put_item(&sid, &it)?;
        }
    }
    if unique.is_empty() {
        return Ok(());
    }
    for it in &unique {
        let old = match w.item_key_of(source, &it.source_item_id)? {
            Some(k) => w.item(&k)?,
            None => None,
        };
        let row = to_item(w, store_id, source, it, old.as_ref(), now)?;
        let key = w.put_item(&it.source_item_id, &row)?;
        let mut prices: Vec<Price> = it.prices.iter().map(|p| to_price(w, p)).collect::<Result<_>>()?;
        drop_repeated_sizes(&mut prices);
        let fixes = fix_sizes_with(row.product_type, &it.name, &mut prices, None, |p| {
            (p.weight_source.and_then(|id| w.text(id).ok().flatten()), p.label.and_then(|id| w.text(id).ok().flatten()))
        })
        .changed;
        // A source's "name says 0.5 g but price is for 2.5 g" that no longer holds (`name_still_disagrees`) goes.
        for p in prices.iter_mut() {
            if !name_still_disagrees(&it.name, p.weight_g) {
                let mut kept = Vec::with_capacity(p.flags.len());
                for id in std::mem::take(&mut p.flags) {
                    if !w.text(id)?.is_some_and(|t| is_name_note(&t)) {
                        kept.push(id);
                    }
                }
                p.flags = kept;
            }
        }
        for (tier, note, source) in fixes {
            let (note, source) = (w.string(&note)?, source.map(|s| w.string(s)).transpose()?);
            if let Some(p) = prices.iter_mut().find(|p| p.tier == tier) {
                p.flags.push(note);
                p.weight_source = source;
            }
        }
        w.set_prices(&key, &prices)?;
        for price in prices {
            // Price history: a new row only when a size's price differs from the last one seen.
            let last = w.last_history(&key, price.tier)?;
            let same = last.is_some_and(|l| {
                l.price == price.price && l.original_price == price.original_price && l.on_sale == price.on_sale && l.weight_g == price.weight_g
            });
            if !same {
                let point = PricePoint { observed_at: now, price: price.price, original_price: price.original_price, on_sale: price.on_sale, weight_g: price.weight_g };
                w.put_history(&key, price.tier, &point)?;
            }
        }
    }
    put_snapshot(w, store_id, source, &unique, now)
}

/// Leaves out a size that repeats an earlier one of the same item in everything but its tier number: Leafly lists
/// some items' one size twice (Arizona, 2026-11-20: 294 of 654 Leafly rows in Phoenix-area searches were a second
/// card for the same "each" at the same price), and the second only showed as a duplicate result.
pub fn drop_repeated_sizes(prices: &mut Vec<Price>) {
    let mut kept: Vec<Price> = Vec::with_capacity(prices.len());
    for p in prices.drain(..) {
        if !kept.iter().any(|k| Price { tier: p.tier, ..k.clone() } == p) {
            kept.push(p);
        }
    }
    *prices = kept;
}

/// A size read from the item's name when its menu was saved, read again as the name is read today: a fix to the
/// reading otherwise waits for the menu to change (a menu that comes back the same isn't saved again), up to two weeks
/// in areas no phone asks about. "7pk | 3.5g" was 7 × 3.5 g before 2026-11-17 (1,306 names in MS, CA and MI still had
/// it on 2026-11-20); "Cones 1-1/4\"" was a quarter ounce before 2026-11-20. Gives the size and its source today (the
/// source empty when the name no longer gives it), or None when it reads the same.
pub fn name_size_now(source: &str, name: &str, price: f64, weight_g: Option<f64>) -> Option<(Option<f64>, String)> {
    let w = weight_g?;
    let differs = |x: Option<f64>| x.is_none_or(|x| (x - w).abs() > 0.001);
    if source == "parsed from name" {
        let now = normalize::weights::weight_from_name(name);
        return differs(now).then(|| (now, if now.is_some() { source.to_owned() } else { String::new() }));
    }
    // "multipack in name (7 × 3.5 g)": the tier's own size was one piece's (3.5 g), multiplied by the name's count.
    let inside = source.strip_prefix("multipack in name (")?.strip_suffix(" g)")?;
    let piece: f64 = inside.split('×').nth(1)?.trim().parse().ok()?;
    let today = normalize::products::pack_change(1, price, Some(piece), normalize::products::pack_size(name));
    let (now, now_source) = today.unwrap_or((Some(piece), String::new()));
    differs(now).then_some((now, now_source))
}

/// Weedmaps' placeholder size: its "specials" posted as products ("FTP SPECIAL", "FIRST 3 VISITS", $1 each) carry
/// 999.999 g as their compliance weight, which made them $0.00/g at the top of California's flower (2026-11-20).
const PLACEHOLDER_G: f64 = 999.999;

/// A source's own note that the name and the listed size disagree ("name says 1 g but price is for 9 g").
pub fn is_name_note(flag: &str) -> bool {
    flag.starts_with("name says ") && flag.contains(" g but price is for ")
}

/// Whether a source's "name says A g but price is for B g" still holds for the name and the size as they read today.
/// It doesn't when the name's size reads differently now ("$60 OZ" was 1,680 g), or when the listed size is one the
/// name gives too: any amount in it ("5-Pack x 0.7g (3.5g)" at 3.5 g), its pack's total, or its count of its size
/// (".5g 5-PK" at 2.5 g). A third of the 64,468 such notes in every state's file on 2026-11-21 were packs sold at
/// their right size, each counted as a data problem.
pub fn name_still_disagrees(name: &str, weight_g: Option<f64>) -> bool {
    let (Some(w), Some(nw)) = (weight_g.filter(|w| *w > 0.0), normalize::weights::weight_from_name(name).filter(|g| *g > 0.0)) else {
        return false;
    };
    let near = |g: f64| (g - w).abs() <= 0.05 * w.max(g);
    if !normalize::weights::weights_conflict(w, nw) || normalize::weights::sizes_in_name(name).into_iter().any(near) {
        return false;
    }
    if normalize::products::pack_size(name).is_some_and(|p| near(p.total_g)) {
        return false;
    }
    !normalize::weights::piece_count(name).is_some_and(|c| near(c * nw))
}

/// A size that can't be, put right where the name says it, or left out (no price per gram):
/// - Weedmaps' placeholder (`PLACEHOLDER_G`);
/// - a thousand times the name's size: milligrams written as grams ("Pretty Dope 1g Live Resin Cartridge" as a Leafly
///   "1000 grams" variant, a "1g" joint's Weedmaps "1000 g" tier; $0.03/g at the top of California's vapes, 2026-11-20);
/// - under 0.05 g and a hundredth of the name's size or less: grams written as milligrams or kilos ("Stiiizy - 1G Pink
///   Acai X AIO" as 0.001 g, $32,000 a gram; 2,506 prices on 2026-11-21). Not a real size next to a bigger number in
///   the name ("Ninja OG 114g" sold by the gram);
/// - a kilo or more of a vape, concentrate or pre-roll (flower can be sold in bulk);
/// - a vape pen read as half an ounce or more from its name ("Lemon Oz RLR AIO", flower filed as a pen): no size.
///   Weedmaps' ounce slots on pens stay: "1/4 oz" on a "1G Cart" is seven of them, priced as the seventh step after
///   "6 g" (Oklahoma's "1 oz" of cartridges for $110 is 28);
/// - Weedmaps' compliance weight under the size in the name, on an item with one size that isn't flower: that weight
///   is often the THC in it ("Raw Garden | Live Resin | GG4 | 1G" as 0.704 g), a tenth ("Pod | 1g" as 0.1 g) or one
///   piece of a pack; the name's size, or its pack's total, is the package (5,099 prices on 2026-11-21). Only when
///   it's under the name's own number: "2PK - 1G" listed at 1 g is two halves, and stays. Flower is left: a bag named
///   "14g" with 3.5 g listed is as often sold by the eighth;
/// - `normalize::weights::pre_roll_pack_size`.
///
/// `source_of` gives a price's size source as text. Gives each changed tier, the note for its flags, and the size's
/// source now (none when it's left out).
pub fn fix_sizes(
    product_type: Option<model::ProductType>,
    name: &str,
    prices: &mut [Price],
    source_of: impl Fn(&Price) -> Option<String>,
) -> Vec<(u8, String, Option<&'static str>)> {
    fix_sizes_with(product_type, name, prices, None, |p| (source_of(p), None)).changed
}

/// What `fix_sizes_with` did: each changed tier, its note and its size's source now; and the tiers whose listed size
/// the price confirms over the name's, whose source note ("name says 1 g but price is for 3.5 g") is then wrong.
#[derive(Debug, Default)]
pub struct SizeFixes {
    pub changed: Vec<(u8, String, Option<&'static str>)>,
    pub listed_fits: Vec<u8>,
}

/// `fix_sizes`, with each price's size source and label (`info`), and the state's prices per gram by size
/// (`medians`, when known), which add:
/// - a pack the name gives, listed at one piece's size, on an item with one size: the pack's total, unless that's too
///   cheap for the pack (`normalize::products::pack_change`, which the sources' adapters apply when they first save a
///   menu; a menu saved before a fix to the reading, or a name read better since, got none). Not a pack of two;
/// - Leafly's "pack of 5" label on a size read from the name: five of them;
/// - Weedmaps' gram slots of 100 g or more on a vape or concentrate: milligrams (the adapter reads them so since
///   2026-11-17; Ohio's "589.9 g" pens were saved before);
/// - a pen's or concentrate's compliance or net weight over the name's size too ("Atlas 510 Cartridge 1.0g" at 5 g),
///   and a net weight under it, as the compliance weight below;
/// - with `medians`, the price deciding between the name's size and a different one listed, on an item with one size:
///   whichever gives a price per gram near the state's usual for that size (within 2.5 times) when the other is far
///   off (over 4 times). "Buddhas Hand - 14g" in Weedmaps' "1 g" slot at $60; "TANK | 510 Vape Cartridge | 1.0g" listed
///   at 33.99 g, its price. The other way, the listed size stands and the source's note goes: "JARTY Pack Pre-Rolls -
///   0.6g Each" at 16.8 g is the pack of 28 (2,033 and 2,145 prices on 2026-11-21; 17,203 fitting both stay noted).
pub fn fix_sizes_with(
    product_type: Option<model::ProductType>,
    name: &str,
    prices: &mut [Price],
    medians: Option<&crate::flags::SizeMedians>,
    info: impl Fn(&Price) -> (Option<String>, Option<String>),
) -> SizeFixes {
    use model::ProductType as T;
    static PACK_OF: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^pack of (\d+)$").expect("pack of"));
    let mut out = SizeFixes::default();
    let Some(ty) = product_type else { return out };
    let in_name = normalize::weights::weight_from_name(name).filter(|g| *g > 0.0);
    // The package's size as the name gives it: a pack's total, else the size in it.
    // Only a size the name states in grams counts here, not one worked out from an ounce or a product of two numbers:
    // "GMO OZ" is a strain, a "2 oz Shooter" a drink, and "(5 x 7g)" a slip for 5 × 0.7 g, each of which a listed
    // size was "put right" to on the first run (2026-11-21). And no more than the type is sold in.
    let grams = normalize::weights::sizes_in_name(name);
    let stated = in_name.filter(|g| grams.iter().any(|x| (x - g).abs() < 0.0005));
    let pre_roll = matches!(ty, T::PreRolls | T::InfusedPreRolls);
    let most = match ty {
        T::VapePens => 10.0,
        T::Concentrates => 28.0,
        T::PreRolls | T::InfusedPreRolls => 60.0,
        _ => f64::INFINITY,
    };
    let pack = normalize::products::pack_size(name);
    // Where the count stands apart from the size (".5G Infused Preroll 8PK", ".5G 40's Infused Mini Blunt 5 Pack"),
    // a pre-roll's size under 1.5 g is each one's, as `pack_size` has it, and the pack is the count of them.
    let package = pack
        .map(|p| (p.total_g, "pack in name"))
        // A case of 40 ("Kief | 1g | 40ct") is more than the type is sold in: the size in the name.
        .filter(|(g, _)| *g <= most)
        .or_else(|| {
            let g = stated?;
            Some(match normalize::weights::piece_count(name).filter(|_| pre_roll && g < 1.5 && !normalize::products::ambiguous_pack(name)) {
                Some(count) => ((count * g * 1000.0).round() / 1000.0, "pack in name"),
                None => (g, "parsed from name"),
            })
        })
        .filter(|(g, _)| *g <= most);
    let one_size = prices.len() == 1;
    let num = normalize::js::num_text;
    let says = |g: f64, listed: &str| format!("size listed as {listed} g; the name says {} g", num(g));
    let near = |a: f64, b: f64| (a - b).abs() <= 0.01 * a.max(b).max(0.01);
    for p in prices.iter_mut() {
        let Some(w) = p.weight_g else { continue };
        let listed = num(w);
        let (source, label) = info(p);
        let (source, label) = (source.unwrap_or_default(), label.unwrap_or_default());
        let weighed = source == "compliance net weight" || source == "net weight";
        let fix = if (w - PLACEHOLDER_G).abs() < 0.0005 {
            Some((None, "size listed as 999.999 g, a placeholder".to_owned(), None))
        } else if let Some(g) = in_name.filter(|g| ty.by_weight() && (w - g * 1000.0).abs() <= 0.01 * w) {
            Some((Some(g), says(g, &listed), Some("parsed from name")))
        } else if let Some((g, from)) = package.filter(|(g, _)| ty.by_weight() && w < 0.05 && w <= g * 0.011) {
            Some((Some(g), says(g, &listed), Some(from)))
        } else if w >= 1000.0 && matches!(ty, T::VapePens | T::Concentrates | T::PreRolls | T::InfusedPreRolls) {
            Some((None, format!("size listed as {listed} g, too much for a {}", ty.text().to_lowercase()), None))
        } else if w >= 100.0 && matches!(ty, T::VapePens | T::Concentrates) && source.starts_with("price tier (gram)") {
            let mg = (w / 1000.0 * 1000.0).round() / 1000.0;
            Some((Some(mg), format!("size listed as {listed} g, milligrams: {} g", num(mg)), Some("price tier (milligrams)")))
        } else if ty == T::VapePens && source == "parsed from name" && w >= 14.0 {
            Some((None, format!("size listed as {listed} g, too much for a vape pen"), None))
        } else if let Some((g, from)) = package.filter(|(g, _)| {
            one_size
                && weighed
                && matches!(ty, T::VapePens | T::Concentrates | T::PreRolls | T::InfusedPreRolls)
                && w < g * 0.95
                && in_name.is_some_and(|n| w < n * 0.95)
        }) {
            // A pen or concentrate listed at most of the name's own size is one of them, whatever count the name has
            // ("Vape Cart (10ct, 1g, Tangie)" at 0.824 g for $20 is one cartridge of a case of ten).
            match stated.filter(|n| !pre_roll && w >= n * 0.5) {
                Some(n) => Some((Some(n), says(n, &listed), Some("parsed from name"))),
                None => Some((Some(g), says(g, &listed), Some(from))),
            }
        } else if let Some(n) = stated.filter(|n| {
            one_size && weighed && matches!(ty, T::VapePens | T::Concentrates) && w > n * 1.05 && *n <= most && pack.is_none()
        }) {
            Some((Some(n), says(n, &listed), Some("parsed from name")))
        } else if let Some(count) = PACK_OF.captures(&label).and_then(|c| c[1].parse::<f64>().ok()).filter(|c| {
            one_size
                && ty.by_weight()
                && (2.0..=100.0).contains(c)
                && source == "parsed from name"
                && w < 1.5
                && normalize::weights::piece_count(name).is_none_or(|n| n == *c)
                && !package.is_some_and(|(g, _)| near(g, w * c))
        }) {
            let total = (count * w * 1000.0).round() / 1000.0;
            Some((Some(total), format!("size listed as {listed} g, one of the pack of {} the label gives", num(count)), Some("pack in label")))
        } else if let Some(pk) = pack.filter(|pk| {
            one_size
                && ty.by_weight()
                && pk.count >= 3
                && near(w, pk.piece_g)
                && !near(w, pk.total_g)
                && !source.starts_with("multipack")
                && !source.starts_with("one piece")
                && source != "pack in name"
        }) {
            match normalize::products::pack_change(1, p.price, Some(w), Some(pk.clone())) {
                Some((Some(total), _)) if !near(total, w) => {
                    Some((Some(total), format!("size listed as {listed} g; the name says {} × {} g", pk.count, num(pk.piece_g)), Some("pack in name")))
                }
                _ => None,
            }
        } else if let Some(fit) = medians.filter(|_| one_size && ty.by_weight()).and_then(|m| price_decides(m, ty, &grams, pack.as_ref(), stated, most, w, p.price)) {
            match fit {
                Fit::Name(n) => Some((Some(n), format!("size listed as {listed} g; the price fits the name's {} g", num(n)), Some("parsed from name"))),
                Fit::Listed => {
                    out.listed_fits.push(p.tier);
                    None
                }
            }
        } else {
            normalize::weights::pre_roll_pack_size(ty.text(), name, w).map(|(size, note)| (size, note, size.map(|_| "pack in name")))
        };
        if let Some((size, note, source)) = fix {
            p.weight_g = size;
            p.price_per_g = normalize::weights::price_per_gram(Some(p.price), size, ty.text());
            out.changed.push((p.tier, note, source));
        }
    }
    out
}

/// Which of the name's size and a different listed one the price fits (`price_decides`).
enum Fit {
    Name(f64),
    Listed,
}

/// Which of the name's size and a different listed one the price fits (`fix_sizes_with`); None when both fit,
/// neither does, or the name gives the listed size somewhere.
#[allow(clippy::too_many_arguments)]
fn price_decides(
    m: &crate::flags::SizeMedians,
    ty: model::ProductType,
    grams: &[f64],
    pack: Option<&normalize::products::Pack>,
    stated: Option<f64>,
    most: f64,
    w: f64,
    price: f64,
) -> Option<Fit> {
    let n = stated.filter(|n| *n <= most && normalize::weights::weights_conflict(w, *n))?;
    let named = |g: f64| (g - w).abs() <= 0.03 * g.max(w);
    if grams.iter().any(|g| named(*g)) || pack.is_some_and(|p| named(p.total_g)) || price <= 0.0 || w <= 0.0 {
        return None;
    }
    let (mn, mw) = (m.get(ty, n)?, m.get(ty, w)?);
    let (qn, qw) = (price / n / mn, price / w / mw);
    let fits = |q: f64, t: f64| q >= 1.0 / t && q <= t;
    if fits(qn, 2.5) && !fits(qw, 4.0) {
        Some(Fit::Name(n))
    } else if fits(qw, 2.5) && !fits(qn, 4.0) {
        Some(Fit::Listed)
    } else {
        None
    }
}

fn to_item(w: &mut Writer, store_id: u32, source: Source, it: &NormalizedItem, old: Option<&Item>, now: Time) -> Result<Item> {
    let potency = |v: Option<f64>, unit: Option<&str>| v.map(|value| Potency { value, unit: unit.and_then(PotencyUnit::from_text) });
    let parts = &it.name_parts;
    let name_parts = NameParts {
        brand: w.opt_string(parts.brand.as_deref())?,
        product: w.string(&parts.product)?,
        category: w.opt_string(parts.category.as_deref())?,
        weight_g: parts.weight_g,
        pack_count: parts.pack_count,
        confidence: match parts.confidence {
            "high" => 3,
            "medium" => 2,
            _ => 1,
        },
    };
    let terpenes = match &it.terpenes {
        Some(list) => {
            let mut out = Vec::new();
            for t in list {
                out.push(Terpene { name: w.string(&t.name)?, value: t.value.as_f64(), unit: w.opt_string(text(&t.unit).as_deref())? });
            }
            Some(out)
        }
        None => None,
    };
    Ok(Item {
        id: match old {
            Some(o) => o.id,
            None => w.new_item_id(),
        },
        store_id,
        source,
        name: w.string(&it.name)?,
        brand: w.opt_string(it.brand.as_deref())?,
        product_type: ProductType::from_text(&it.product_type),
        subtype: w.opt_string(it.subtype.as_deref())?,
        strain: it.strain_type.and_then(StrainType::from_text),
        strain_source: it.strain_source.and_then(StrainSource::from_text),
        form: it.form.and_then(Form::from_text),
        infused: it.infused,
        thc: potency(it.thc, it.thc_unit.as_deref()),
        thc_mg: it.thc_mg,
        thca: it.thca,
        cbd: potency(it.cbd, it.cbd_unit.as_deref()),
        license: it.license_type.as_deref().and_then(License::from_text),
        product_key: Some(w.string(&it.product_key)?),
        catalog_id: w.opt_string(it.catalog_id.as_deref())?,
        item_url: w.opt_string(it.item_url.as_deref())?,
        image_url: w.opt_string(it.image_url.as_deref())?,
        name_parts: Some(name_parts),
        terpenes,
        deal_title: w.opt_string(it.deal_title.as_deref())?,
        pack_count: it.pack_count,
        source_updated_at: it.source_updated_at.as_str().and_then(parse_time),
        first_seen_at: old.map_or(Some(now), |o| o.first_seen_at),
        fetched_at: now,
        removed_at: None,
    })
}

fn to_price(w: &mut Writer, p: &sources::NormalizedPrice) -> Result<Price> {
    let mut flags = Vec::new();
    for f in &p.flags {
        flags.push(w.string(f)?);
    }
    Ok(Price {
        tier: p.tier as u8,
        price: p.price,
        original_price: p.original_price,
        on_sale: p.on_sale,
        label: w.opt_string(text(&p.label).as_deref())?,
        weight_g: p.weight_g,
        weight_source: w.opt_string((!p.weight_source.is_empty()).then_some(p.weight_source.as_str()))?,
        price_per_g: p.price_per_g,
        price_per_100mg_thc: p.price_per100mg_thc,
        flags,
        // potHole's own checks are worked out across a whole state after a refresh (`flag_prices`).
        auto_flags: Vec::new(),
        stock: p.stock.flatten().map(|n| n.max(0) as u32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(name: &str, address: &str, city: &str, phone: Option<&str>, miles: f64) -> Candidate {
        Candidate { id: 1, name: name.into(), address: Some(address.into()), city: Some(city.into()), phone: phone.map(Into::into), miles, sources: vec![Source::Weedmaps] }
    }

    #[test]
    fn a_placeholder_size_is_no_size() {
        let mut ps = vec![Price {
            tier: 1, price: 1.0, original_price: None, on_sale: None, label: None, weight_g: Some(999.999), weight_source: None,
            price_per_g: Some(0.0), price_per_100mg_thc: None, flags: vec![], auto_flags: vec![], stock: None,
        }];
        let fixed = fix_sizes(Some(model::ProductType::Flower), "FTP SPECIAL", &mut ps, |_| None);
        assert_eq!((ps[0].weight_g, ps[0].price_per_g), (None, None));
        assert_eq!(fixed, [(1, "size listed as 999.999 g, a placeholder".to_owned(), None)]);
    }

    #[test]
    fn milligrams_as_grams_and_kilos_of_vapes() {
        let price = |w: f64| Price {
            tier: 1, price: 26.0, original_price: None, on_sale: None, label: None, weight_g: Some(w), weight_source: None,
            price_per_g: Some(26.0 / w), price_per_100mg_thc: None, flags: vec![], auto_flags: vec![], stock: None,
        };
        // Leafly's "1000 grams" variant of a 1 g cartridge: the name's gram.
        let mut ps = vec![price(1000.0)];
        let fixed = fix_sizes(Some(model::ProductType::VapePens), "Appletini Pretty Dope 1g Live Resin Cartridge - 1 Gram", &mut ps, |_| None);
        assert_eq!((ps[0].weight_g, ps[0].price_per_g), (Some(1.0), Some(26.0)));
        assert_eq!(fixed, [(1, "size listed as 1000 g; the name says 1 g".to_owned(), Some("parsed from name"))]);
        // "FSO - 1000 g" for $26: no size.
        let mut ps = vec![price(1000.0)];
        fix_sizes(Some(model::ProductType::Concentrates), "Gas Face CR FSO - 1000 g", &mut ps, |_| None);
        assert_eq!(ps[0].weight_g, None);
        // A kilo of flower can be; a scale isn't sold by weight.
        let mut ps = vec![price(1000.0)];
        assert!(fix_sizes(Some(model::ProductType::Flower), "Bulk Trim 1000g", &mut ps, |_| None).is_empty());
        let mut ps = vec![price(1000.0)];
        assert!(fix_sizes(Some(model::ProductType::Gear), "Fuzion Scale - 1000g - 0.1g - 1000g Scale", &mut ps, |_| None).is_empty());
    }

    #[test]
    fn a_size_from_the_name_is_read_again_as_today() {
        // Saved before the 2026-11-17 fix: 7 × 3.5 g; today the eighth is the pack's total.
        assert_eq!(name_size_now("multipack in name (7 × 3.5 g)", "Mag High | 3.5g | Oreoz | 7pk", 20.0, Some(24.5)), Some((Some(3.5), String::new())));
        // Saved before 2026-11-20: 6 × 3 g; today a 3 g size in a 6-pack is the pack's.
        assert_eq!(name_size_now("multipack in name (6 × 3 g)", "Roaring 20s - 6 Pack Prerolls 3g - Forest Fire", 15.0, Some(18.0)), Some((Some(3.0), String::new())));
        // A pack read the same today is left alone.
        assert_eq!(name_size_now("multipack in name (5 × 0.5 g)", "Pre-roll 5pk 0.5g", 20.0, Some(2.5)), None);
        // Cones read as a quarter ounce: no size today.
        assert_eq!(name_size_now("parsed from name", "RAW Cone Ethereal 1 1/4th | 6ct", 4.34, Some(7.0)), Some((None, String::new())));
        assert_eq!(name_size_now("parsed from name", "Badder | 7g", 40.0, Some(7.0)), None);
        // Other sources aren't the name's.
        assert_eq!(name_size_now("size option", "RAW Cone Ethereal 1 1/4th | 6ct", 4.34, Some(7.0)), None);
    }

    fn one(price: f64, w: f64) -> Vec<Price> {
        vec![Price {
            tier: 1, price, original_price: None, on_sale: None, label: None, weight_g: Some(w), weight_source: None,
            price_per_g: None, price_per_100mg_thc: None, flags: vec![], auto_flags: vec![], stock: None,
        }]
    }

    #[test]
    fn sizes_from_every_states_file() {
        use model::ProductType as T;
        let fix = |ty, name: &str, price, w, source: &'static str| {
            let mut ps = one(price, w);
            let changed = fix_sizes(Some(ty), name, &mut ps, |_| Some(source.to_owned()));
            (ps[0].weight_g, ps[0].price_per_g, changed.first().map(|c| (c.1.clone(), c.2)))
        };
        // Grams written as milligrams (Weedmaps, California): a 1 g pen at 0.001 g.
        let (w, ppg, note) = fix(T::VapePens, "Stiiizy - 1G Pink Acai X AIO", 32.0, 0.001, "compliance net weight");
        assert_eq!((w, ppg), (Some(1.0), Some(32.0)));
        assert_eq!(note, Some(("size listed as 0.001 g; the name says 1 g".to_owned(), Some("parsed from name"))));
        assert_eq!(fix(T::Flower, "Gascotti | Big Buds | 3.5g", 20.0, 0.001, "compliance net weight").0, Some(3.5));
        // The pack's total, also where the name's count stands apart from its size.
        assert_eq!(fix(T::InfusedPreRolls, "Sunset Connect - Blackberry Bubblegum - .5G Infused Preroll 8PK", 37.5, 0.004, "compliance net weight").0, Some(4.0));
        assert_eq!(fix(T::InfusedPreRolls, "- CEREAL MILK - .5G 40's Infused Mini Blunt 5 Pack", 43.0, 0.003, "compliance net weight").0, Some(2.5));
        // Weedmaps' compliance weight under the name's size: the THC in it, a tenth, or a piece of the pack.
        assert_eq!(fix(T::Concentrates, "Raw Garden | Live Resin | GG4 | I | 1G", 15.6, 0.704, "compliance net weight").0, Some(1.0));
        assert_eq!(fix(T::VapePens, "Cranberry Haze | Live Rosin Diamond Pod | 1g", 15.0, 0.1, "compliance net weight").0, Some(1.0));
        assert_eq!(fix(T::PreRolls, "Red River Uninfused Preroll Sweet Killer 28pk (28g)", 20.0, 1.0, "compliance net weight").0, Some(28.0));
        let (w, _, note) = fix(T::InfusedPreRolls, "Jeeter | Tropicali | Quad-Infused Minis | 0.5g each | 5pk", 29.03, 0.401, "compliance net weight");
        assert_eq!((w, note.unwrap().1), (Some(2.5), Some("pack in name")));
        // Not flower, not another source's size, not a size over the name's, not one size of several.
        assert_eq!(fix(T::Flower, "Black | Hosewater | Buds | 14g", 11.7, 3.5, "compliance net weight").2, None);
        assert_eq!(fix(T::VapePens, "Girl Scout Cookies 1G( Hybrid) Cart", 45.0, 0.5, "price tier (gram)").2, None);
        assert_eq!(fix(T::InfusedPreRolls, "Blue Crack - Hash Infused Joint - 1g", 38.0, 3.0, "compliance net weight").2, None);
        let mut two = one(15.0, 0.7);
        two.push(Price { tier: 2, ..two[0].clone() });
        assert!(fix_sizes(Some(T::Concentrates), "Durga 1g Extract", &mut two, |_| Some("compliance net weight".into())).is_empty());
        // A size the name's own number matches is the pack's total: left.
        assert_eq!(fix(T::PreRolls, "Threddy - Threddy - 2PK - Girl Scout Cookies - 1G", 10.0, 1.0, "compliance net weight").2, None);
        assert_eq!(fix(T::PreRolls, "PICC - Pre-Roll .5g 2-pack (1g) Chopstix - Sour Diesel", 9.0, 1.0, "compliance net weight").2, None);
        // Not a size worked out from an ounce or a product, and not more than the type is sold in.
        assert_eq!(fix(T::Concentrates, "Lemon OZ Live Sauce", 20.5, 0.1, "compliance net weight").2, None);
        assert_eq!(fix(T::InfusedPreRolls, "Nasha - 5pk Kept Secret x GMO OZ", 36.0, 2.5, "compliance net weight").2, None);
        assert_eq!(fix(T::InfusedPreRolls, "Sinful Green Apple 2 oz Shooter", 15.0, 0.01, "size option").2, None);
        assert_eq!(fix(T::PreRolls, "Clade9 | Fig Bar pre roll Multipack (5 x 7g)", 48.0, 3.5, "compliance net weight").2, None);
        assert_eq!(fix(T::Concentrates, "Micro Greenz | Kief | 1g | I | Sunset Sherbert | 40ct", 10.0, 0.1, "compliance net weight").0, Some(1.0));
        assert_eq!(fix(T::VapePens, "Peanut Butter Souffle | Buds | 28g", 18.0, 1.0, "compliance net weight").2, None);
        assert_eq!(fix(T::PreRolls, "Wedding Cake | Pre-Rolls | 0.5g each | 28pk", 52.0, 0.014, "compliance net weight").0, Some(14.0));
        assert_eq!(fix(T::VapePens, "National CC - Vape Cart (10ct, 1g, Tangie)", 20.0, 0.824, "compliance net weight").0, Some(1.0));
        assert_eq!(fix(T::VapePens, "Chemdog | Live Resin Cartridges | 0.5g each | 2pk", 50.0, 0.001, "compliance net weight").0, Some(1.0));
        // A pack priced as one piece: the pack, not a pack of two.
        assert_eq!(fix(T::InfusedPreRolls, "- CEREAL MILK - .5G 40's Infused Mini Blunt 5 Pack", 29.9, 0.5, "parsed from name").0, Some(2.5));
        assert_eq!(fix(T::PreRolls, "Ghost OG | 10pk Pre-rolls | 0.5g Each", 55.0, 0.5, "parsed from name").0, Some(5.0));
        assert_eq!(fix(T::PreRolls, "Fried Ice Cream 2pk Pre-Rolls - 1g", 12.0, 1.0, "parsed from name").2, None);
        assert_eq!(fix(T::PreRolls, "Pre-roll 5pk 0.5g", 0.5, 0.5, "parsed from name").2, None);
        // Weedmaps' milligram slots; a pen's compliance weight over the name's.
        assert_eq!(fix(T::VapePens, "&Shine | Blu Burst | Disposable", 70.0, 589.9, "price tier (gram)").0, Some(0.59));
        assert_eq!(fix(T::VapePens, "Atlas 510 Cartridge - Couch Kush (indica) 1.0g", 14.0, 5.0, "compliance net weight").0, Some(1.0));
        assert_eq!(fix(T::PreRolls, "- PINEAPPLE EXPRESS - .5G 40's Infused Preroll", 21.0, 2.5, "compliance net weight").2, None);
        // A net weight under the name's, as the compliance weight.
        assert_eq!(fix(T::InfusedPreRolls, "Cloud Walker Live Resin Infused Pre-Roll 1g 1pk", 23.0, 0.26, "net weight").0, Some(1.0));
        // A real size next to a bigger number in the name isn't a slip of the unit.
        assert_eq!(fix(T::Flower, "Red Run - Ninja OG 114g", 12.0, 1.0, "price tier (gram)").2, None);
        // A vape pen read as an ounce from its name: no size. Weedmaps' ounce slots are that many pens.
        let (w, ppg, note) = fix(T::VapePens, "Lemon Oz RLR AIO", 25.19, 28.0, "parsed from name");
        assert_eq!((w, ppg, note.unwrap().0.as_str()), (None, None, "size listed as 28 g, too much for a vape pen"));
        assert_eq!(fix(T::VapePens, "1g Watermelon Splash Cartridge - Oil Traderz (Indica)", 110.36, 28.0, "price tier (ounce)").2, None);
        assert_eq!(fix(T::VapePens, "Oil | Fresh Squeeze (S) | 1G Cart", 105.0, 7.0, "price tier (ounce)").2, None);
        assert_eq!(fix(T::VapePens, "GG#4 | Cartridge | 1g", 85.11, 10.0, "price tier (gram)").2, None);
    }

    #[test]
    fn labels_and_prices_decide() {
        use model::ProductType as T;
        let fix = |ty, name: &str, price, w, source: &'static str, label: &'static str, medians: Option<&crate::flags::SizeMedians>| {
            let mut ps = one(price, w);
            let f = fix_sizes_with(Some(ty), name, &mut ps, medians, |_| (Some(source.to_owned()), Some(label.to_owned())));
            (ps[0].weight_g, f.changed.first().map(|c| c.1.clone()), f.listed_fits)
        };
        // Leafly's "pack of 14" on a size from the name.
        let (w, note, _) = fix(T::PreRolls, "The Big Smooth - Indica - Pre-Roll [1g] (Nature's Heritage)", 119.0, 1.0, "parsed from name", "pack of 14", None);
        assert_eq!((w, note.as_deref()), (Some(14.0), Some("size listed as 1 g, one of the pack of 14 the label gives")));
        assert_eq!(fix(T::PreRolls, "Dogwalkers | 5 Pack 2.25g | 0.45g ea", 45.0, 2.25, "multipack in name (5 × 0.45 g)", "pack of 5", None).0, Some(2.25));
        // The price decides, with the state's usual prices per gram.
        let m = crate::flags::SizeMedians::from_pairs(&[(T::Flower, 1.0, 12.0), (T::Flower, 14.0, 4.3), (T::Flower, 3.5, 7.0), (T::PreRolls, 0.6, 9.0), (T::PreRolls, 16.8, 6.0)], &[]);
        let (w, note, _) = fix(T::Flower, "Buddhas Hand - 14g", 60.0, 1.0, "price tier (gram)", "1 g", Some(&m));
        assert_eq!((w, note.as_deref()), (Some(14.0), Some("size listed as 1 g; the price fits the name's 14 g")));
        let (w, note, fits) = fix(T::PreRolls, "Blue Slushie - JARTY Pack Pre-Rolls - 0.6g Each", 120.0, 16.8, "size option", "16.8g", Some(&m));
        assert_eq!((w, note, fits), (Some(16.8), None, vec![1]));
        // Both fit: nothing decided. No medians: nothing decided.
        assert_eq!(fix(T::Flower, "Alien OG 3.5g", 30.0, 1.0, "price tier (gram)", "1 g", Some(&m)).0, Some(1.0));
        assert_eq!(fix(T::Flower, "Buddhas Hand - 14g", 60.0, 1.0, "price tier (gram)", "1 g", None).0, Some(1.0));
    }

    #[test]
    fn a_name_and_a_size_that_agree_after_all() {
        // Packs at their right size: the count of the name's size, the pack's total, or a second size in the name.
        assert!(!name_still_disagrees("DDIII | Black Garlic | Bubble Hash Infused .5g 5-PK", Some(2.5)));
        assert!(!name_still_disagrees("Grow Sciences | 5-Pack x 0.7g (3.5g) Live Resin Rolls | Flashbang", Some(3.5)));
        assert!(!name_still_disagrees("DIVVY | 1G INFUSED PRE-ROLL 2PK | RASPBERRY JAM", Some(2.0)));
        assert!(!name_still_disagrees("Gush Mintz [.6g] | JOINTLAB - 5 Pack Infused Pre Roll", Some(3.0)));
        assert!(!name_still_disagrees("Blazy Susan X MKX - .5g 30-Pack Liquid Diamond Pre-Rolls", Some(15.0)));
        // A name that reads differently today: a price by the ounce, a strain called OZ.
        assert!(!name_still_disagrees("$60 OZ Grapes and Cream X Guava", Some(14.0)));
        assert!(!name_still_disagrees("GMO x OZ Kush", Some(3.5)));
        // The same size, or no size in the name.
        assert!(!name_still_disagrees("Gelato 3.5g", Some(3.54)));
        assert!(!name_still_disagrees("Gelato", Some(3.5)));
        // Still at odds.
        assert!(name_still_disagrees("Cascade Crisp Hybrid Infused Preroll [1G]", Some(9.0)));
        assert!(name_still_disagrees("Northern Lights | 2g Live Resin All-In-One", Some(1.0)));
        assert!(name_still_disagrees("Wifi OG 0.5g Pre-roll", Some(2.5)));
        assert!(is_name_note("name says 1 g but price is for 9 g"));
        assert!(!is_name_note("size listed as 9 g; the name says 1 g"));
    }

    #[test]
    fn scores_like_the_typescript() {
        let l = Listing { source: Source::Dutchie, name: "Green Leaf - Miami", address: Some("123 N Main St"), city: Some("Miami"), phone: Some("(918) 555-0101") };
        // Same phone, number, street, city, pin: a sure match.
        let (s, why) = match_score(&l, &candidate("Green Leaf Dispensary", "123 North Main Street", "Miami", Some("918-555-0101"), 0.05));
        assert!(s > 1.0, "{s} {why:?}");
        assert!(why.contains(&"same phone".to_string()) && why.contains(&"same address".to_string()));
        // Another suite at the same address is another store.
        let l2 = Listing { address: Some("123 N Main St Suite 4"), ..l };
        let (s2, why2) = match_score(&l2, &candidate("Other Shop", "123 N Main St Suite 9", "Miami", None, 0.05));
        assert!(s2 < MATCH_THRESHOLD, "{s2} {why2:?}");
        // A source never matches a store it already lists.
        let mut c = candidate("Green Leaf", "123 N Main St", "Miami", None, 0.0);
        c.sources.push(Source::Dutchie);
        assert_eq!(match_score(&l, &c).0, 0.0);
    }

    const HOUR: i64 = 3_600_000;

    /// A store's listing from `source` whose menu was fetched at `menu_at`, with one live item.
    fn listed(w: &mut Writer, store_id: u32, source: Source, menu_at: Time) {
        let listing = StoreSource {
            store_id, source, slug: None, name: None, address: None, city: None, state: None, zip: None, phone: None,
            lat: None, lon: None, hours: None, timezone: None, license: None, license_number: None, services: None,
            website: None, menu_url: None, has_menu: Some(true), taxes_included_flag: None, says_out_the_door: None,
            paid_placement: None, menu_status: None, menu_note: None, fetched_at: menu_at, menu_fetched_at: Some(menu_at),
            last_seen_at: Some(menu_at), got_at: None, missing_count: 0,
        };
        w.put_store_source(&format!("{}-{store_id}", source.text()), &listing).unwrap();
        let item = Item {
            id: w.new_item_id(), store_id, source, name: w.string("Blue Dream").unwrap(), brand: None, product_type: None,
            subtype: None, strain: None, strain_source: None, form: None, infused: None, thc: None, thc_mg: None,
            thca: None, cbd: None, license: None, product_key: None, catalog_id: None, item_url: None, image_url: None,
            name_parts: None, terpenes: None, deal_title: None, pack_count: None, source_updated_at: None,
            first_seen_at: None, fetched_at: menu_at, removed_at: None,
        };
        w.put_item(&format!("{}-item", source.text()), &item).unwrap();
    }

    #[test]
    fn a_higher_menu_stands_in_only_while_current() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        let now = Time(1_792_600_000_000);
        // Store 1: Dutchie's menu is a day old, so Weedmaps' isn't fetched once Weedmaps was counted this week; before
        // that, its weekly check is due and it is fetched.
        listed(&mut w, 1, Source::Dutchie, Time(now.0 - 24 * HOUR));
        listed(&mut w, 1, Source::Weedmaps, Time(now.0 - 24 * HOUR));
        assert_eq!(menu_from_higher(&w, 1, Source::Weedmaps, now).unwrap(), None);
        count_menu(&mut w, Source::Dutchie, "dutchie-1", 1, Time(now.0 - 24 * HOUR)).unwrap();
        count_menu(&mut w, Source::Weedmaps, "weedmaps-1", 1, Time(now.0 - 2 * 24 * HOUR)).unwrap();
        assert_eq!(menu_from_higher(&w, 1, Source::Weedmaps, now).unwrap(), Some(Source::Dutchie));
        count_menu(&mut w, Source::Weedmaps, "weedmaps-1", 1, Time(now.0 - 8 * 24 * HOUR)).unwrap();
        assert_eq!(menu_from_higher(&w, 1, Source::Weedmaps, now).unwrap(), None);
        // Store 2: Dutchie has kept a 5-day-old menu (its refreshes fail, or it stopped listing the store).
        listed(&mut w, 2, Source::Dutchie, Time(now.0 - 5 * 24 * HOUR));
        listed(&mut w, 2, Source::Jane, now);
        listed(&mut w, 2, Source::Weedmaps, now);
        assert_eq!(menu_from_higher(&w, 2, Source::Weedmaps, now).unwrap(), None);
        // A fresh Weedmaps menu takes down Dutchie's old one and Jane's lower one: the store is listed once.
        drop_other_menus(&mut w, 2, Source::Weedmaps, now).unwrap();
        assert!(!has_menu(&w, 2, Source::Dutchie).unwrap());
        assert!(!has_menu(&w, 2, Source::Jane).unwrap());
        assert!(has_menu(&w, 2, Source::Weedmaps).unwrap());
        // But a current higher menu stays, even if another source saved over it in the meantime.
        listed(&mut w, 3, Source::Dutchie, now);
        listed(&mut w, 3, Source::Jane, now);
        drop_other_menus(&mut w, 3, Source::Jane, now).unwrap();
        assert!(has_menu(&w, 3, Source::Dutchie).unwrap());
    }

    #[test]
    fn the_source_with_the_most_items_ranks_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        let now = Time(1_792_600_000_000);
        listed(&mut w, 1, Source::Dutchie, now);
        listed(&mut w, 1, Source::Weedmaps, now);
        // Never counted: the fixed order.
        assert_eq!(menu_order(&w, 1, now).unwrap()[..2], [Source::Dutchie, Source::Weedmaps]);
        // Weedmaps carries 300 items, Dutchie 200: Weedmaps first, and Dutchie steps aside.
        count_menu(&mut w, Source::Dutchie, "dutchie-1", 200, now).unwrap();
        count_menu(&mut w, Source::Weedmaps, "weedmaps-1", 300, now).unwrap();
        assert_eq!(menu_order(&w, 1, now).unwrap()[..2], [Source::Weedmaps, Source::Dutchie]);
        assert_eq!(menu_from_higher(&w, 1, Source::Dutchie, now).unwrap(), Some(Source::Weedmaps));
        // A few more items don't take a menu from the source holding it (5% edge): 205 against 200 held.
        drop_other_menus(&mut w, 1, Source::Weedmaps, now).unwrap();
        count_menu(&mut w, Source::Weedmaps, "weedmaps-1", 200, now).unwrap();
        count_menu(&mut w, Source::Dutchie, "dutchie-1", 205, now).unwrap();
        assert_eq!(menu_order(&w, 1, now).unwrap()[0], Source::Weedmaps);
        // Counts older than two weeks don't rank.
        count_menu(&mut w, Source::Weedmaps, "weedmaps-1", 900, Time(now.0 - 15 * 24 * HOUR)).unwrap();
        assert_eq!(menu_order(&w, 1, now).unwrap()[0], Source::Dutchie);
    }

    #[test]
    fn an_unchanged_menu_is_checked_without_reading_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        let now = Time(1_792_600_000_000);
        let read_at = Time(now.0 - 12 * HOUR);
        listed(&mut w, 1, Source::Weedmaps, read_at);
        let sid = "weedmaps-1";
        // No fresh menu or count yet: read it.
        assert!(!can_skip_read(&w, Source::Weedmaps, sid, Some(read_at.0 - HOUR), Some(1)).unwrap());
        let mut l = w.store_source(Source::Weedmaps, sid).unwrap().unwrap();
        l.menu_status = Some(w.string("fresh").unwrap());
        w.put_store_source(sid, &l).unwrap();
        w.put_menu_hash(Source::Weedmaps, sid, &MenuHash { hash: 7, changed_at: read_at, unchanged: 0, items: 1, counted_at: read_at }).unwrap();
        w.put_snapshot(1, Source::Weedmaps, read_at.0.div_euclid(86_400_000) as i32, "[1]").unwrap();
        // Nothing changed since the read, same count: skip. A newer change, another count, or no time: read.
        assert!(can_skip_read(&w, Source::Weedmaps, sid, Some(read_at.0 - HOUR), Some(1)).unwrap());
        assert!(!can_skip_read(&w, Source::Weedmaps, sid, Some(read_at.0 + 1), Some(1)).unwrap());
        assert!(!can_skip_read(&w, Source::Weedmaps, sid, Some(read_at.0 - HOUR), Some(2)).unwrap());
        assert!(!can_skip_read(&w, Source::Weedmaps, sid, None, Some(1)).unwrap());
        // Skipped: the menu's time moves, the check counts, today's snapshot is yesterday's.
        assert_eq!(menu_unchanged(&mut w, 1, Source::Weedmaps, sid, now).unwrap(), Saved::Same(1));
        assert_eq!(w.store_source(Source::Weedmaps, sid).unwrap().unwrap().menu_fetched_at, Some(now));
        assert_eq!(w.menu_hash(Source::Weedmaps, sid).unwrap().unwrap().unchanged, 1);
        assert_eq!(w.snapshot(1, Source::Weedmaps, now.0.div_euclid(86_400_000) as i32).unwrap().as_deref(), Some("[1]"));
        // Every sixth check reads it in full.
        w.put_menu_hash(Source::Weedmaps, sid, &MenuHash { hash: 7, changed_at: read_at, unchanged: 5, items: 1, counted_at: read_at }).unwrap();
        assert!(!can_skip_read(&w, Source::Weedmaps, sid, Some(read_at.0 - HOUR), Some(1)).unwrap());
    }
}
