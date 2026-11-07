//! A state file back into a store (`packing` the other way), so a phone can refresh its own state when minime can't be
//! reached (PLAN-REWRITE.md "Updating states on the phone": "the phone's own Rust fetcher as a backup"): the phone loads
//! its newest file here, runs the same refreshes `fetcherd` does, and packs a new file with `packing::build`.
//!
//! The file keeps what the search and the screens need, so a few things come back filled in or left out:
//! - listings and deals have no source ids in the file, so each gets one of its own (`RESTORED`). A restored listing
//!   has no map position, so `save::mark_missing` never counts it missing, and a fresh listing still finds its store
//!   by place, name and phone (`save::find_match`); `drop_restored` then removes the restored one. A restored deal goes
//!   when its store's deals from that source are saved again.
//! - items keep their source ids, so a fresh menu updates the same items and their price history goes on.
//! - a price's history has its price and sale flag, not its regular price or weight (the file doesn't keep them).
//! - other states' store counts and the US's newest events aren't stores here: `keep_us_reports` copies them over.

use crate::{Result, Writer};
use model::{
    CameraCell, Deal, DealKind, Form, Item, License, NameParts, Outline, Potency, PotencyUnit, Price, PricePoint, ProductType, Source,
    Span, State, Store, StoreSource, StrainSource, StrainType, Terpene, Time, WeekHours, Weekdays,
};
use pack::{tri_of, ArchivedStateFile, NONE, NO_TIME};
use std::collections::BTreeMap;

/// The start of a restored listing's or deal's id.
pub const RESTORED: &str = "restored:";

/// Store and item ids for what the phone finds itself start here, above any minime gives, so they can't meet a real
/// store or item in another state's file.
pub const PHONE_STORE_IDS: u32 = 3_000_000_000;
pub const PHONE_ITEM_IDS: u64 = 1 << 40;

fn opt(x: f64) -> Option<f64> {
    if x.is_nan() { None } else { Some(x) }
}

fn time(ms: i64) -> Option<Time> {
    (ms != NO_TIME).then_some(Time(ms))
}

/// What came back (`load`).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub stores: usize,
    pub items: usize,
    pub prices: usize,
    pub history: usize,
    pub deals: usize,
}

/// Writes a state file's stores, listings, menus with their prices and history, deals, flags, events, tax rates,
/// outline, cameras and the Reports screen's numbers into the store.
pub fn load(w: &mut Writer, f: &ArchivedStateFile) -> Result<Loaded> {
    let st = State::from_code(f.state).ok_or_else(|| crate::Error::Value("the file has no state".into()))?;
    let built = Time(f.built_at.to_native());
    let strings = &f.strings;
    // A file string as a store string (NONE as none).
    let mut ids: BTreeMap<u32, model::StrId> = BTreeMap::new();
    let mut s = |w: &mut Writer, id: u32| -> Result<Option<model::StrId>> {
        if id == NONE {
            return Ok(None);
        }
        if let Some(x) = ids.get(&id) {
            return Ok(Some(*x));
        }
        let x = w.string(strings.get(id))?;
        ids.insert(id, x);
        Ok(Some(x))
    };
    let mut out = Loaded::default();
    let (ss, its, ps) = (&f.stores, &f.items, &f.prices);
    let run = |r: &pack::ArchivedRun| r.start.to_native() as usize..(r.start.to_native() + r.len.to_native()) as usize;
    for row in 0..ss.id.len() {
        let id = ss.id[row].to_native();
        let closed = ss.closed_days[row];
        let hours = (closed != 0xFF).then(|| {
            let mut days: [Option<Vec<Span>>; 7] = Default::default();
            for (d, day) in days.iter_mut().enumerate() {
                if closed & (1 << d) != 0 {
                    *day = Some(vec![]);
                }
            }
            for x in run(&ss.hours[row]) {
                let sp = &f.spans[x];
                days[sp.day as usize].get_or_insert_with(Vec::new).push(Span { open: sp.open.to_native(), close: sp.close.to_native() });
            }
            WeekHours { days }
        });
        let services = (ss.services[row] != 0xFF).then_some(model::Bits(u16::from(ss.services[row])));
        let store = Store {
            id,
            name: s(w, ss.name[row].to_native())?.unwrap_or(model::StrId(0)),
            address: s(w, ss.address[row].to_native())?,
            city: s(w, ss.city[row].to_native())?,
            state: Some(st),
            zip: s(w, ss.zip[row].to_native())?,
            phone: s(w, ss.phone[row].to_native())?,
            lat_e6: ss.lat_e6[row].to_native(),
            lon_e6: ss.lon_e6[row].to_native(),
            hours: hours.clone(),
            timezone: s(w, ss.timezone[row].to_native())?,
            license: License::from_code(ss.license[row]),
            license_number: s(w, ss.license_number[row].to_native())?,
            services,
            created_at: built,
            updated_at: built,
        };
        w.put_store(&store)?;
        out.stores += 1;
        for (n, x) in run(&ss.listings[row]).enumerate() {
            let l = &f.listings[x];
            let Some(source) = Source::from_code(l.source) else { continue };
            // The store's own details, so the store stays as it was while this listing is its top one.
            let listing = StoreSource {
                store_id: id, source, slug: None, name: s(w, l.name.to_native())?, address: store.address, city: store.city,
                state: Some(w.string(st.usps())?), zip: store.zip, phone: store.phone, lat: None, lon: None, hours: hours.clone(),
                timezone: store.timezone, license: store.license, license_number: store.license_number, services,
                website: None, menu_url: s(w, l.menu_url.to_native())?, has_menu: None, taxes_included_flag: tri_of(l.taxes_included_flag),
                says_out_the_door: tri_of(l.says_out_the_door), paid_placement: s(w, l.paid_placement.to_native())?,
                menu_status: s(w, l.menu_status.to_native())?, menu_note: s(w, l.menu_note.to_native())?, fetched_at: built,
                menu_fetched_at: time(l.menu_fetched_at.to_native()), last_seen_at: None, got_at: None, missing_count: 0,
            };
            w.put_store_source(&format!("{RESTORED}{id}:{n}"), &listing)?;
        }
        if ss.website[row].to_native() != NONE {
            let site = model::Website {
                url: s(w, ss.website[row].to_native())?.unwrap(), platform: w.string("")?, dutchie_id: None, storefront_url: None,
                note: None, checked_at: built,
            };
            w.put_website(id, &site)?;
        }
        for x in run(&ss.flags[row]) {
            w.add_flag(id, strings.get(f.flags[x].to_native()))?;
        }
        for x in run(&ss.events[row]) {
            let e = &f.events[x];
            w.add_event(id, Time(e.at.to_native()), None, strings.get(e.kind.to_native()), strings.get(e.detail.to_native()))?;
        }
        for (n, x) in run(&ss.deals[row]).enumerate() {
            let d = &f.deals[x];
            let Some(source) = Source::from_code(d.source) else { continue };
            let deal = Deal {
                store_id: id, title: s(w, d.title.to_native())?.unwrap_or(model::StrId(0)), kind: DealKind::from_code(d.kind),
                pct: opt(d.pct.to_native()), amount: opt(d.amount.to_native()), eligibility: model::Bits(d.eligibility.to_native() as u16),
                weekdays: Weekdays(d.weekdays), ends_at: time(d.ends_at.to_native()), discount_label: s(w, d.discount_label.to_native())?,
                detail: s(w, d.detail.to_native())?, fetched_at: built,
            };
            w.put_deal(source, &format!("{RESTORED}{n}"), &deal)?;
            out.deals += 1;
        }
        for i in run(&ss.items[row]) {
            let Some(source) = Source::from_code(its.source[i]) else { continue };
            let potency = |v: f64, unit: u8| opt(v).map(|value| Potency { value, unit: PotencyUnit::from_code(unit) });
            let mut terpenes = Vec::new();
            for x in run(&its.terpenes[i]) {
                terpenes.push(Terpene { name: s(w, f.terpenes[x].to_native())?.unwrap(), value: None, unit: None });
            }
            let name = s(w, its.name[i].to_native())?.unwrap_or(model::StrId(0));
            let item = Item {
                id: its.id[i].to_native(), store_id: id, source, name, brand: s(w, its.brand[i].to_native())?,
                product_type: ProductType::from_code(its.product_type[i]), subtype: s(w, its.subtype[i].to_native())?,
                strain: StrainType::from_code(its.strain[i]), strain_source: StrainSource::from_code(its.strain_source[i]),
                form: Form::from_code(its.form[i]), infused: tri_of(its.infused[i]),
                thc: potency(its.thc[i].to_native(), its.thc_unit[i]), thc_mg: opt(its.thc_mg[i].to_native()), thca: opt(its.thca[i].to_native()),
                cbd: potency(its.cbd[i].to_native(), its.cbd_unit[i]), license: License::from_code(its.license[i]),
                product_key: s(w, its.product_key[i].to_native())?, catalog_id: None,
                item_url: f.item_url(i).map(|u| w.string(&u)).transpose()?,
                image_url: f.image_url(i).map(|u| w.string(&u)).transpose()?, name_parts: None::<NameParts>,
                terpenes: (!terpenes.is_empty()).then_some(terpenes), deal_title: s(w, its.deal_title[i].to_native())?, pack_count: None,
                source_updated_at: None, first_seen_at: None, fetched_at: Time(its.fetched_at[i].to_native()), removed_at: None,
            };
            let key = w.put_item(strings.get(its.source_item_id[i].to_native()), &item)?;
            out.items += 1;
            for p in run(&its.prices[i]) {
                let mut flags = Vec::new();
                for x in run(&ps.flags[p]) {
                    flags.push(s(w, f.flags[x].to_native())?.unwrap());
                }
                let mut auto_flags = Vec::new();
                for x in run(&ps.auto_flags[p]) {
                    auto_flags.push(s(w, f.flags[x].to_native())?.unwrap());
                }
                let stock = ps.stock[p].to_native();
                let price = Price {
                    tier: ps.tier[p], price: ps.price[p].to_native(), original_price: opt(ps.original[p].to_native()),
                    on_sale: tri_of(ps.on_sale[p]), label: s(w, ps.label[p].to_native())?, weight_g: opt(ps.weight_g[p].to_native()),
                    weight_source: s(w, ps.weight_source[p].to_native())?, price_per_g: opt(ps.price_per_g[p].to_native()),
                    price_per_100mg_thc: opt(ps.price_per_100mg[p].to_native()), flags, auto_flags,
                    stock: (stock >= 0).then_some(stock as u32),
                };
                w.put_price(&key, &price)?;
                out.prices += 1;
                for h in run(&ps.history[p]) {
                    let point = PricePoint {
                        observed_at: Time(f.history_at[h].to_native()), price: f.history_price[h].to_native(), original_price: None,
                        on_sale: tri_of(f.history_sale[h]), weight_g: price.weight_g,
                    };
                    w.put_history(&key, price.tier, &point)?;
                    out.history += 1;
                }
            }
        }
    }
    w.reserve_ids(PHONE_STORE_IDS, PHONE_ITEM_IDS);
    for t in f.tax.iter() {
        let (city, layer, applies) = (strings.get(t.city.to_native()), strings.get(t.layer.to_native()), strings.get(t.applies_to.to_native()));
        let rate = model::TaxRate {
            city: w.string(city)?, layer: w.string(layer)?, applies_to: w.string(applies)?, rate: t.rate.to_native(), note: None,
        };
        w.put_tax_rate(st, city, layer, applies, &rate)?;
    }
    let outline = Outline {
        polygons: f.outline.iter().map(|p| p.iter().map(|r| r.iter().map(|x| [x[0].to_native(), x[1].to_native()]).collect()).collect()).collect(),
    };
    w.put_outline(st, &outline)?;
    // Cameras by their squares, as the camera loads keep them.
    let mut cells: BTreeMap<(i16, i16), Vec<model::Camera>> = BTreeMap::new();
    for (n, c) in f.cameras.iter().enumerate() {
        let (lat, lon) = (c.lat.to_native(), c.lon.to_native());
        let cam = model::Camera {
            id: n as u64, lat, lon, alpr: c.alpr, manufacturer: s(w, c.manufacturer.to_native())?, operator: s(w, c.operator.to_native())?,
            directions: c.directions.iter().map(|d| d.to_native()).collect(),
        };
        cells.entry(crate::camera_cell(lat, lon)).or_default().push(cam);
    }
    for (cell, cameras) in cells {
        w.put_camera_cell(cell, &CameraCell { fetched_at: built, cameras })?;
    }
    let mut suspected = Vec::new();
    for c in f.suspected.iter() {
        let id = strings.get(c.id.to_native()).to_owned();
        let cam = model::SuspectedCamera {
            id: w.string(&id)?, lat: c.lat.to_native(), lon: c.lon.to_native(), confidence: s(w, c.confidence.to_native())?.unwrap(),
            ssid: s(w, c.ssid.to_native())?, last_seen: time(c.last_seen.to_native()),
        };
        suspected.push((id, cam));
    }
    w.replace_suspected(&suspected)?;
    // The Reports screen's numbers that come from minime's whole store.
    let r = &f.reports;
    for t in r.trend.iter() {
        let day = model::TrendDay { items: t.items.to_native(), up: t.up.to_native(), down: t.down.to_native(), log_paid: t.log_paid.to_native(), log_shelf: t.log_shelf.to_native() };
        w.put_trend(t.day.to_native(), (!t.us).then_some(st), t.category, &day)?;
    }
    for c in r.compare.iter() {
        let city = if c.city.to_native() == NONE { String::new() } else { strings.get(c.city.to_native()).to_owned() };
        let sample = c.sample.to_native();
        let m = model::OutsideMedian {
            as_of: Time(c.as_of.to_native()), median: c.theirs.to_native(), sample: (sample >= 0).then_some(sample as u32), loaded_at: built,
        };
        w.put_outside_median("weedbuddy", st, &city, "3.5 g", &m)?;
    }
    if r.weekdays_at.to_native() != NO_TIME {
        let days: Vec<serde_json::Value> = r
            .weekdays
            .iter()
            .map(|d| {
                let avg = d.avg_change_pct.to_native();
                serde_json::json!({ "dow": d.dow, "drops": d.drops.to_native(), "rises": d.rises.to_native(),
                    "sales_started": d.sales_started.to_native(), "avg_change_pct": if avg.is_nan() { serde_json::Value::Null } else { avg.into() } })
            })
            .collect();
        let json = serde_json::json!({ "days": days, "since": r.tracked_since.to_native(), "changes": r.changes.to_native(), "at": r.weekdays_at.to_native() });
        w.put_meta_text("weekdays", &json.to_string())?;
    }
    Ok(out)
}

/// Removes a store's restored listings from sources it now has a fresh listing from (after a refresh).
pub fn drop_restored(w: &mut Writer, st: State) -> Result<usize> {
    let mut dropped = 0;
    for id in crate::View::stores_in(w, st)? {
        let listings = crate::View::sources_of(w, id)?;
        for (sid, l) in &listings {
            if sid.starts_with(RESTORED) && listings.iter().any(|(other, o)| o.source == l.source && !other.starts_with(RESTORED)) {
                w.delete_store_source(l.source, sid)?;
                dropped += 1;
            }
        }
    }
    Ok(dropped)
}

/// A file built from a phone's store has only its own state's stores: other states' store counts and the US's newest
/// events (the Reports screen) come from the file it was loaded from.
pub fn keep_us_reports(new: &mut pack::StateFile, old: &ArchivedStateFile) {
    new.reports.store_counts = old.reports.store_counts.iter().map(|x| (x.0, x.1.to_native())).collect();
    // The events' texts go on the end of the new file's own string table.
    let strings = &mut new.strings;
    let mut add = |id: u32| -> u32 {
        if id == NONE {
            return NONE;
        }
        strings.blob.extend_from_slice(old.strings.get(id).as_bytes());
        strings.ends.push(strings.blob.len() as u32);
        strings.ends.len() as u32 - 1
    };
    new.reports.events = old
        .reports
        .events
        .iter()
        .map(|e| pack::UsEvent {
            kind: add(e.kind.to_native()),
            detail: add(e.detail.to_native()),
            at: e.at.to_native(),
            store_id: e.store_id.to_native(),
            store_name: add(e.store_name.to_native()),
            city: add(e.city.to_native()),
        })
        .collect();
}
