//! The one-time import from a Postgres dump (PLAN-REWRITE.md milestone 5). It reads `pg_restore --data-only -f -` of
//! the tables below, in this order (items before their prices and history), and counts each table's rows in and out.
//! A value with no code yet (a new product type, say) is counted and kept back, never guessed.

use crate::copy::{self, Table};
use crate::{Store, View, Writer};
use model::{
    Bits, DealKind, Deal, Eligibility, Form, Item, License, NameParts, Potency, PotencyUnit, Price, PricePoint, ProductType,
    Service, Source, State, StoreSource, StrainSource, StrainType, Terpene, Time, WeekHours, Weekdays, e6,
};
use std::collections::{BTreeMap, HashMap};
use std::io::BufRead;

/// The tables the import reads, in the order it needs them.
pub const TABLES: [&str; 7] = ["states", "stores", "store_sources", "menu_items", "prices", "price_history", "store_deals"];

/// The schedule's tables, the tax rates and the stores' flags and events, which an import can take on their own (they're small).
pub const SCHEDULE_TABLES: [&str; 10] = [
    "refresh_areas", "source_pauses", "state_use", "ingest_runs", "tax_rates", "store_flags", "store_events", "product_merges",
    "price_index", "outside_medians",
];

/// Rows per write transaction.
const BATCH: usize = 50_000;

#[derive(Debug, Default)]
pub struct Report {
    /// Rows read and written per table.
    pub rows: BTreeMap<String, (u64, u64)>,
    /// Problems by kind, with a count and the first few examples.
    pub problems: BTreeMap<String, (u64, Vec<String>)>,
}

impl Report {
    fn problem(&mut self, kind: &str, example: impl Into<String>) {
        let e = self.problems.entry(kind.to_owned()).or_default();
        e.0 += 1;
        if e.1.len() < 5 {
            e.1.push(example.into());
        }
    }
}

struct Run<'s> {
    store: &'s Store,
    w: Option<Writer<'s>>,
    pending: usize,
    /// `menu_items.id` to the item's key, for prices.
    item_keys: HashMap<u64, Vec<u8>>,
    report: Report,
}

fn get<'f>(t: &Table, f: &'f [Option<String>], name: &str) -> Option<&'f str> {
    t.col(name).and_then(|i| f[i].as_deref())
}

fn num(t: &Table, f: &[Option<String>], name: &str) -> Option<f64> {
    get(t, f, name).and_then(|v| v.parse().ok())
}

fn boolean(t: &Table, f: &[Option<String>], name: &str) -> Option<bool> {
    get(t, f, name).map(|v| v == "t")
}

impl<'s> Run<'s> {
    fn w(&mut self) -> Result<&mut Writer<'s>, String> {
        if self.w.is_none() {
            self.w = Some(self.store.write().map_err(|e| e.to_string())?);
        }
        Ok(self.w.as_mut().unwrap())
    }

    fn wrote(&mut self, table: &str) -> Result<(), String> {
        self.report.rows.entry(table.to_owned()).or_default().1 += 1;
        self.pending += 1;
        if self.pending >= BATCH {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        if let Some(w) = self.w.take() {
            w.commit().map_err(|e| e.to_string())?;
        }
        self.pending = 0;
        Ok(())
    }

    fn s(&mut self, text: Option<&str>) -> Result<Option<model::StrId>, String> {
        self.w()?.opt_string(text).map_err(|e| e.to_string())
    }

    fn time(&mut self, t: &Table, f: &[Option<String>], name: &str) -> Option<Time> {
        let v = get(t, f, name)?;
        match copy::timestamp(v) {
            Ok(ms) => Some(Time(ms)),
            Err(e) => {
                self.report.problem("bad timestamp", e);
                None
            }
        }
    }

    /// A text that should be one of a code's values.
    fn code<T>(&mut self, t: &Table, f: &[Option<String>], name: &str, from: fn(&str) -> Option<T>) -> Option<T> {
        let v = get(t, f, name)?;
        let c = from(v);
        if c.is_none() {
            self.report.problem(&format!("{}.{name} with no code", t.name), v);
        }
        c
    }

    fn services(&mut self, t: &Table, f: &[Option<String>]) -> Result<Option<Bits>, String> {
        let Some(v) = get(t, f, "services") else { return Ok(None) };
        let mut list = Vec::new();
        for s in copy::array(v)?.into_iter().flatten() {
            match Service::from_text(&s) {
                Some(c) => list.push(c),
                None => self.report.problem("service with no code", s),
            }
        }
        Ok(Some(Bits::of(list)))
    }

    fn hours(&mut self, t: &Table, f: &[Option<String>]) -> Option<WeekHours> {
        let v = get(t, f, "hours")?;
        match serde_json::from_str::<serde_json::Value>(v) {
            Ok(j) => normalize::hours::from_stored(&j),
            Err(e) => {
                self.report.problem("bad hours", e.to_string());
                None
            }
        }
    }

    fn row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        self.report.rows.entry(t.name.clone()).or_default().0 += 1;
        match t.name.as_str() {
            "states" => self.state_row(t, f),
            "stores" => self.store_row(t, f),
            "store_sources" => self.store_source_row(t, f),
            "menu_items" => self.item_row(t, f),
            "prices" => self.price_row(t, f),
            "price_history" => self.history_row(t, f),
            "store_deals" => self.deal_row(t, f),
            "refresh_areas" => self.area_row(t, f),
            "source_pauses" => self.pause_row(t, f),
            "state_use" => self.state_use_row(t, f),
            "ingest_runs" => self.run_row(t, f),
            "tax_rates" => self.tax_row(t, f),
            "store_flags" => self.flag_row(t, f),
            "store_events" => self.event_row(t, f),
            "product_merges" => self.merge_row(t, f),
            "price_index" => self.trend_row(t, f),
            "outside_medians" => self.outside_median_row(t, f),
            _ => Ok(()),
        }
    }

    fn state_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(state) = self.code(t, f, "stusps", State::parse) else { return Ok(()) };
        let outline = model::Outline { polygons: copy::polygons(get(t, f, "geom").ok_or("state with no outline")?)? };
        self.w()?.put_outline(state, &outline).map_err(|e| e.to_string())?;
        self.wrote("states")
    }

    fn store_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let id: u32 = get(t, f, "id").and_then(|v| v.parse().ok()).ok_or("stores row with no id")?;
        let (lon, lat) = copy::point(get(t, f, "geom").ok_or("store with no position")?)?;
        let state = self.code(t, f, "state", State::parse);
        let s = model::Store {
            id,
            name: self.s(get(t, f, "name"))?.ok_or("store with no name")?,
            address: self.s(get(t, f, "address"))?,
            city: self.s(get(t, f, "city"))?,
            state,
            zip: self.s(get(t, f, "zip"))?,
            phone: self.s(get(t, f, "phone"))?,
            lat_e6: e6(lat),
            lon_e6: e6(lon),
            hours: self.hours(t, f),
            timezone: self.s(get(t, f, "timezone"))?,
            license: self.code(t, f, "license_type", License::from_text),
            license_number: self.s(get(t, f, "license_number"))?,
            services: self.services(t, f)?,
            created_at: self.time(t, f, "created_at").unwrap_or(Time(0)),
            updated_at: self.time(t, f, "updated_at").unwrap_or(Time(0)),
        };
        self.w()?.put_store(&s).map_err(|e| e.to_string())?;
        self.wrote("stores")
    }

    fn store_source_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(source) = self.code(t, f, "source", Source::from_text) else { return Ok(()) };
        let sid = get(t, f, "source_store_id").ok_or("store source with no id")?.to_owned();
        let s = StoreSource {
            store_id: get(t, f, "store_id").and_then(|v| v.parse().ok()).ok_or("store source with no store")?,
            source,
            slug: self.s(get(t, f, "slug"))?,
            name: self.s(get(t, f, "name"))?,
            address: self.s(get(t, f, "address"))?,
            city: self.s(get(t, f, "city"))?,
            state: self.s(get(t, f, "state"))?,
            zip: self.s(get(t, f, "zip"))?,
            phone: self.s(get(t, f, "phone"))?,
            lat: num(t, f, "lat"),
            lon: num(t, f, "lon"),
            hours: self.hours(t, f),
            timezone: self.s(get(t, f, "timezone"))?,
            license: self.code(t, f, "license_type", License::from_text),
            license_number: self.s(get(t, f, "license_number"))?,
            services: self.services(t, f)?,
            website: self.s(get(t, f, "website"))?,
            menu_url: self.s(get(t, f, "menu_url"))?,
            has_menu: boolean(t, f, "has_menu"),
            taxes_included_flag: boolean(t, f, "taxes_included_flag"),
            says_out_the_door: boolean(t, f, "says_out_the_door"),
            paid_placement: self.s(get(t, f, "paid_placement"))?,
            menu_status: self.s(get(t, f, "menu_status"))?,
            menu_note: self.s(get(t, f, "menu_note"))?,
            fetched_at: self.time(t, f, "fetched_at").unwrap_or(Time(0)),
            menu_fetched_at: self.time(t, f, "menu_fetched_at"),
            last_seen_at: self.time(t, f, "last_seen_at"),
            got_at: self.time(t, f, "got_at"),
            missing_count: get(t, f, "missing_count").and_then(|v| v.parse().ok()).unwrap_or(0),
        };
        self.w()?.put_store_source(&sid, &s).map_err(|e| e.to_string())?;
        self.wrote("store_sources")
    }

    fn potency(&mut self, t: &Table, f: &[Option<String>], value: &str, unit: &str) -> Option<Potency> {
        let v = num(t, f, value)?;
        Some(Potency { value: v, unit: self.code(t, f, unit, PotencyUnit::from_text) })
    }

    fn name_parts(&mut self, t: &Table, f: &[Option<String>]) -> Result<Option<NameParts>, String> {
        let Some(v) = get(t, f, "name_parts") else { return Ok(None) };
        let j: serde_json::Value = serde_json::from_str(v).map_err(|e| e.to_string())?;
        if j.is_null() {
            return Ok(None);
        }
        let text = |k: &str| j.get(k).and_then(|x| x.as_str()).map(str::to_owned);
        let product = text("product").unwrap_or_default();
        Ok(Some(NameParts {
            brand: self.s(text("brand").as_deref())?,
            product: self.s(Some(&product))?.unwrap(),
            category: self.s(text("category").as_deref())?,
            weight_g: j.get("weightG").and_then(|x| x.as_f64()),
            pack_count: j.get("packCount").and_then(|x| x.as_u64()).map(|n| n as u32),
            confidence: match j.get("confidence").and_then(|x| x.as_str()) {
                Some("high") => 3,
                Some("medium") => 2,
                _ => 1,
            },
        }))
    }

    fn terpenes(&mut self, t: &Table, f: &[Option<String>]) -> Result<Option<Vec<Terpene>>, String> {
        let Some(v) = get(t, f, "terpenes") else { return Ok(None) };
        let j: serde_json::Value = serde_json::from_str(v).map_err(|e| e.to_string())?;
        let Some(list) = j.as_array() else { return Ok(None) };
        let mut out = Vec::new();
        for x in list {
            let name = x.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
            out.push(Terpene {
                name: self.s(Some(&name))?.unwrap(),
                value: x.get("value").and_then(|v| v.as_f64()),
                unit: self.s(x.get("unit").and_then(|v| v.as_str()))?,
            });
        }
        Ok(Some(out))
    }

    fn item_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(source) = self.code(t, f, "source", Source::from_text) else { return Ok(()) };
        let id: u64 = get(t, f, "id").and_then(|v| v.parse().ok()).ok_or("item with no id")?;
        let sid = get(t, f, "source_item_id").ok_or("item with no source id")?.to_owned();
        let it = Item {
            id,
            store_id: get(t, f, "store_id").and_then(|v| v.parse().ok()).ok_or("item with no store")?,
            source,
            name: self.s(get(t, f, "name"))?.ok_or("item with no name")?,
            brand: self.s(get(t, f, "brand"))?,
            product_type: self.code(t, f, "product_type", ProductType::from_text),
            subtype: self.s(get(t, f, "subtype"))?,
            strain: self.code(t, f, "strain_type", StrainType::from_text),
            strain_source: self.code(t, f, "strain_source", StrainSource::from_text),
            form: self.code(t, f, "form", Form::from_text),
            infused: boolean(t, f, "infused"),
            thc: self.potency(t, f, "thc", "thc_unit"),
            thc_mg: num(t, f, "thc_mg"),
            thca: num(t, f, "thca"),
            cbd: self.potency(t, f, "cbd", "cbd_unit"),
            license: self.code(t, f, "license_type", License::from_text),
            product_key: self.s(get(t, f, "product_key"))?,
            catalog_id: self.s(get(t, f, "catalog_id"))?,
            item_url: self.s(get(t, f, "item_url"))?,
            image_url: self.s(get(t, f, "image_url"))?,
            name_parts: self.name_parts(t, f)?,
            terpenes: self.terpenes(t, f)?,
            deal_title: self.s(get(t, f, "deal_title"))?,
            pack_count: get(t, f, "pack_count").and_then(|v| v.parse().ok()),
            source_updated_at: self.time(t, f, "source_updated_at"),
            first_seen_at: self.time(t, f, "first_seen_at"),
            fetched_at: self.time(t, f, "fetched_at").unwrap_or(Time(0)),
            removed_at: self.time(t, f, "removed_at"),
        };
        let key = self.w()?.put_item(&sid, &it).map_err(|e| e.to_string())?;
        self.item_keys.insert(id, key);
        self.wrote("menu_items")
    }

    fn strings(&mut self, t: &Table, f: &[Option<String>], name: &str) -> Result<Vec<model::StrId>, String> {
        let Some(v) = get(t, f, name) else { return Ok(vec![]) };
        let mut out = Vec::new();
        for s in copy::array(v)?.into_iter().flatten() {
            out.push(self.s(Some(&s))?.unwrap());
        }
        Ok(out)
    }

    fn price_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let item_id: u64 = get(t, f, "menu_item_id").and_then(|v| v.parse().ok()).ok_or("price with no item")?;
        let Some(key) = self.item_keys.get(&item_id).cloned() else {
            self.report.problem("price for an item not in the dump", item_id.to_string());
            return Ok(());
        };
        if get(t, f, "hidden_by_report").is_some() {
            self.report.problem("price hidden by a report (not kept)", item_id.to_string());
        }
        let tier: u8 = get(t, f, "tier").and_then(|v| v.parse().ok()).ok_or("price with no tier")?;
        let p = Price {
            tier,
            price: num(t, f, "price").ok_or("price with no price")?,
            original_price: num(t, f, "original_price"),
            on_sale: boolean(t, f, "on_sale"),
            label: self.s(get(t, f, "label"))?,
            weight_g: num(t, f, "weight_g"),
            weight_source: self.s(get(t, f, "weight_source"))?,
            price_per_g: num(t, f, "price_per_g"),
            price_per_100mg_thc: num(t, f, "price_per_100mg_thc"),
            flags: self.strings(t, f, "flags")?,
            auto_flags: self.strings(t, f, "auto_flags")?,
            stock: get(t, f, "stock").and_then(|v| v.parse::<i64>().ok()).map(|n| n.max(0) as u32),
        };
        self.w()?.put_price(&key, &p).map_err(|e| e.to_string())?;
        self.wrote("prices")
    }

    fn history_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(source) = self.code(t, f, "source", Source::from_text) else { return Ok(()) };
        let sid = get(t, f, "source_item_id").ok_or("history with no item")?.to_owned();
        let Some(key) = self.w()?.item_key_of(source, &sid).map_err(|e| e.to_string())? else {
            self.report.problem("history for an item not in the dump", sid);
            return Ok(());
        };
        let tier: u8 = get(t, f, "tier").and_then(|v| v.parse().ok()).ok_or("history with no tier")?;
        let p = PricePoint {
            observed_at: self.time(t, f, "observed_at").ok_or("history with no time")?,
            price: num(t, f, "price").ok_or("history with no price")?,
            original_price: num(t, f, "original_price"),
            on_sale: boolean(t, f, "on_sale"),
            weight_g: num(t, f, "weight_g"),
        };
        self.w()?.put_history(&key, tier, &p).map_err(|e| e.to_string())?;
        self.wrote("price_history")
    }

    fn area_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(source) = self.code(t, f, "source", Source::from_ingest_name) else { return Ok(()) };
        let a = model::RefreshArea {
            id: get(t, f, "id").and_then(|v| v.parse().ok()).ok_or("area with no id")?,
            source,
            args: self.s(get(t, f, "args"))?.ok_or("area with no args")?,
            every_hours: num(t, f, "every_hours").unwrap_or(24.0),
            enabled: boolean(t, f, "enabled").unwrap_or(true),
            last_run_at: self.time(t, f, "last_run_at"),
            requested_at: self.time(t, f, "requested_at"),
            pass_requested_at: self.time(t, f, "pass_requested_at"),
            state: self.code(t, f, "state", State::parse),
        };
        self.w()?.put_area(&a).map_err(|e| e.to_string())?;
        self.wrote("refresh_areas")
    }

    fn pause_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(source) = self.code(t, f, "source", Source::from_ingest_name) else { return Ok(()) };
        let p = model::Pause { until: self.time(t, f, "until").unwrap_or(Time(0)), reason: self.s(get(t, f, "reason"))?.ok_or("pause with no reason")? };
        self.w()?.put_pause(source, Some(&p)).map_err(|e| e.to_string())?;
        self.wrote("source_pauses")
    }

    fn flag_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let id: u32 = get(t, f, "store_id").and_then(|v| v.parse().ok()).ok_or("flag with no store")?;
        let flag = get(t, f, "flag").ok_or("flag with no text")?.to_owned();
        self.w()?.add_flag(id, &flag).map_err(|e| e.to_string())?;
        self.wrote("store_flags")
    }

    fn event_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let id: u32 = get(t, f, "store_id").and_then(|v| v.parse().ok()).ok_or("event with no store")?;
        let source = get(t, f, "source").and_then(Source::from_ingest_name);
        let at = self.time(t, f, "at").unwrap_or(Time(0));
        let (kind, detail) = (get(t, f, "kind").unwrap_or("").to_owned(), get(t, f, "detail").unwrap_or("").to_owned());
        self.w()?.add_event(id, at, source, &kind, &detail).map_err(|e| e.to_string())?;
        self.wrote("store_events")
    }

    fn merge_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let from = get(t, f, "from_key").ok_or("merge with no from_key")?.to_owned();
        let to = get(t, f, "to_key").ok_or("merge with no to_key")?.to_owned();
        let at = self.time(t, f, "merged_at").unwrap_or(Time(0));
        self.w()?.put_merge(&from, &to, at).map_err(|e| e.to_string())?;
        self.wrote("product_merges")
    }

    fn trend_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let day: jiff::civil::Date = get(t, f, "day").and_then(|d| d.parse().ok()).ok_or("trend day with no day")?;
        let state = get(t, f, "state").unwrap_or("");
        let st = if state == "US" { None } else { Some(State::parse(state).ok_or("trend day with no state")?) };
        let category = get(t, f, "category").unwrap_or("");
        let cat = crate::trend::CATEGORIES.iter().position(|c| *c == category).ok_or("trend day with an unknown category")?;
        let int = |name: &str| num(t, f, name).unwrap_or(0.0) as u32;
        let d = model::TrendDay {
            items: int("items"), up: int("up"), down: int("down"),
            log_paid: num(t, f, "log_paid").unwrap_or(0.0), log_shelf: num(t, f, "log_shelf").unwrap_or(0.0),
        };
        self.w()?.put_trend(crate::trend::day_number(day), st, cat as u8, &d).map_err(|e| e.to_string())?;
        self.wrote("price_index")
    }

    fn outside_median_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(st) = self.code(t, f, "state", State::parse) else { return Ok(()) };
        let as_of: jiff::civil::Date = get(t, f, "as_of").and_then(|d| d.parse().ok()).ok_or("median with no date")?;
        let as_of = as_of.to_zoned(jiff::tz::TimeZone::UTC).map_err(|e| e.to_string())?.timestamp().as_millisecond();
        let m = model::OutsideMedian {
            as_of: Time(as_of),
            median: num(t, f, "median").ok_or("median with no median")?,
            sample: num(t, f, "sample").map(|x| x as u32),
            loaded_at: self.time(t, f, "loaded_at").unwrap_or(Time(0)),
        };
        let (source, city, size) = (get(t, f, "source").unwrap_or(""), get(t, f, "city").unwrap_or(""), get(t, f, "size").unwrap_or(""));
        self.w()?.put_outside_median(source, st, city, size, &m).map_err(|e| e.to_string())?;
        self.wrote("outside_medians")
    }

    fn tax_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(st) = self.code(t, f, "state", State::parse) else { return Ok(()) };
        let text = |name: &str| get(t, f, name).unwrap_or("").to_owned();
        let (city, layer, applies_to) = (text("city"), text("layer"), text("applies_to"));
        let rate = num(t, f, "rate").ok_or("tax rate with no rate")?;
        let w = self.w()?;
        let r = model::TaxRate {
            city: w.string(&city).map_err(|e| e.to_string())?,
            layer: w.string(&layer).map_err(|e| e.to_string())?,
            applies_to: w.string(&applies_to).map_err(|e| e.to_string())?,
            rate,
            note: get(t, f, "note").map(|n| w.string(n)).transpose().map_err(|e| e.to_string())?,
        };
        w.put_tax_rate(st, &city, &layer, &applies_to, &r).map_err(|e| e.to_string())?;
        self.wrote("tax_rates")
    }

    fn state_use_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(st) = self.code(t, f, "stusps", State::parse) else { return Ok(()) };
        let at = self.time(t, f, "last_used_at").unwrap_or(Time(0));
        self.w()?.put_state_use(st, at).map_err(|e| e.to_string())?;
        self.wrote("state_use")
    }

    fn run_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(source) = self.code(t, f, "source", Source::from_ingest_name) else { return Ok(()) };
        let n = |name: &str| get(t, f, name).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let r = model::Run {
            id: get(t, f, "id").and_then(|v| v.parse().ok()).ok_or("run with no id")?,
            source,
            args: self.s(get(t, f, "args"))?.ok_or("run with no args")?,
            trigger: self.s(Some(get(t, f, "trigger").unwrap_or("manual")))?.unwrap(),
            started_at: self.time(t, f, "started_at").unwrap_or(Time(0)),
            finished_at: self.time(t, f, "finished_at"),
            status: self.s(Some(get(t, f, "status").unwrap_or("failed")))?.unwrap(),
            stores_total: n("stores_total"),
            stores_ok: n("stores_ok"),
            stores_kept: n("stores_kept"),
            stores_failed: n("stores_failed"),
            items: n("items"),
            failures: self.s(Some(get(t, f, "failures").unwrap_or("[]")))?.unwrap(),
            log: self.s(Some(get(t, f, "log").unwrap_or("")))?.unwrap(),
        };
        self.w()?.put_run(&r).map_err(|e| e.to_string())?;
        self.wrote("ingest_runs")
    }

    fn deal_row(&mut self, t: &Table, f: &[Option<String>]) -> Result<(), String> {
        let Some(source) = self.code(t, f, "source", Source::from_text) else { return Ok(()) };
        let did = get(t, f, "source_deal_id").ok_or("deal with no id")?.to_owned();
        let mut eligibility = Vec::new();
        if let Some(v) = get(t, f, "eligibility") {
            for e in copy::array(v)?.into_iter().flatten() {
                match Eligibility::from_text(&e) {
                    Some(c) => eligibility.push(c),
                    None => self.report.problem("eligibility with no code", e),
                }
            }
        }
        let days = match get(t, f, "weekdays") {
            Some(v) => copy::array(v)?.into_iter().flatten().filter_map(|d| d.parse::<u8>().ok()).filter(|d| *d < 7).collect(),
            None => vec![],
        };
        let d = Deal {
            store_id: get(t, f, "store_id").and_then(|v| v.parse().ok()).ok_or("deal with no store")?,
            title: self.s(get(t, f, "title"))?.ok_or("deal with no title")?,
            kind: self.code(t, f, "kind", DealKind::from_text),
            pct: num(t, f, "pct"),
            amount: num(t, f, "amount"),
            eligibility: Bits::of(eligibility),
            weekdays: Weekdays::of(days),
            ends_at: self.time(t, f, "ends_at"),
            discount_label: self.s(get(t, f, "discount_label"))?,
            detail: self.s(get(t, f, "detail"))?,
            fetched_at: self.time(t, f, "fetched_at").unwrap_or(Time(0)),
        };
        self.w()?.put_deal(source, &did, &d).map_err(|e| e.to_string())?;
        self.wrote("store_deals")
    }
}

/// Imports a COPY stream of `TABLES` into the store, printing progress to stderr.
pub fn import<R: BufRead>(store: &Store, input: R) -> Result<Report, String> {
    let mut run = Run { store, w: None, pending: 0, item_keys: HashMap::new(), report: Report::default() };
    let started = std::time::Instant::now();
    let mut last = std::time::Instant::now();
    copy::read(
        input,
        |t| eprintln!("{:>6.0} s  reading {} ({} columns)", started.elapsed().as_secs_f64(), t.name, t.columns.len()),
        |t, f| {
            run.row(t, f)?;
            if last.elapsed().as_secs() >= 30 {
                last = std::time::Instant::now();
                let (read, wrote) = run.report.rows.get(&t.name).copied().unwrap_or_default();
                eprintln!("{:>6.0} s  {}: {read} read, {wrote} written", started.elapsed().as_secs_f64(), t.name);
            }
            Ok(())
        },
    )?;
    run.flush()?;
    Ok(std::mem::take(&mut run.report))
}
