//! The cart's trip on the phone (PLAN-REWRITE.md milestone 11, `CartPanel` and `/api/trip/stops`): each store's tax
//! for the bill (`trip::bill`), and the route through the cart's stores, the fastest order with a window of times to
//! leave so every store is open while you're there (`trip::plan`), with drive times from `route`.

use crate::phone::Phone;
use crate::profile::CartLine;
use crate::roads::{block_on, router};
use crate::wire::{In, Out};
use route::LatLon;
use std::collections::HashMap;
use trip::bill::{bill_for, store_tax, BillItem, RateRow, TaxRate, TripBill};
use trip::plan::{maps_link, maps_links, plan_route, Plan, TripStore};

/// Every visiting order is tried: 8 stops is 40,320 orders.
pub const MAX_STOPS: usize = 8;

const DEFAULT_TZ: &str = "America/Chicago";

/// A cart store as the state file has it: its hours and time zone, and its tax.
pub(crate) struct StoreInfo {
    pub trip: TripStore,
    pub tax: TaxRate,
}

/// "2:15 PM" in the store's time zone (`time` in `CartPanel`).
fn time(ms: f64, tz: Option<&str>) -> String {
    normalize::hours::clock_text(ms, tz.unwrap_or(DEFAULT_TZ)).unwrap_or_default()
}

/// "Mon 2:15 PM" (`dayTime`).
fn day_time(ms: f64, tz: Option<&str>) -> String {
    let zone = jiff::tz::TimeZone::get(normalize::hours::canonical_zone(tz.unwrap_or(DEFAULT_TZ))).unwrap_or(jiff::tz::TimeZone::UTC);
    jiff::Timestamp::from_millisecond(ms as i64).map_or(String::new(), |t| format!("{} {}", t.to_zoned(zone).strftime("%a"), time(ms, tz)))
}

impl Phone {
    /// A store's hours, time zone, city and tax, from whichever state file on the phone has it.
    pub(crate) fn store_info(&self, id: u32) -> Option<StoreInfo> {
        for f in self.files() {
            let s = &f.stores;
            let Some(i) = (0..s.id.len()).find(|&i| s.id[i].to_native() == id) else { continue };
            let strings = &f.strings;
            let city = strings.get(s.city[i].to_native()).to_owned();
            let rows = f.tax.iter().map(|t| RateRow { city: strings.get(t.city.to_native()), applies_to: strings.get(t.applies_to.to_native()), rate: t.rate.to_native() });
            let tax = store_tax(rows, &city, search::store_tax_included(f, i));
            let trip = TripStore {
                name: strings.get(s.name[i].to_native()).to_owned(),
                hours: search::store_hours(f, i),
                timezone: strings.opt(s.timezone[i].to_native()).map(str::to_owned),
            };
            return Some(StoreInfo { trip, tax });
        }
        None
    }

    /// The cart's bill (`billFor`), with each store's tax from the state files.
    pub(crate) fn cart_bill(&self) -> TripBill {
        let cart = &self.profile.cart;
        let mut rates: HashMap<u32, TaxRate> = HashMap::new();
        for l in cart {
            if !rates.contains_key(&l.store_id)
                && let Some(info) = self.store_info(l.store_id)
            {
                rates.insert(l.store_id, info.tax);
            }
        }
        let items: Vec<BillItem> = cart.iter().map(bill_item).collect();
        let paid: HashMap<u32, f64> = self.profile.cart_paid.iter().map(|(k, v)| (*k, *v)).collect();
        bill_for(&items, &rates, &paid)
    }

    /// The cart's stores in the planned order, then any not in the plan in the order they were added.
    pub(crate) fn cart_stores(&self) -> Vec<u32> {
        let mut added: Vec<u32> = Vec::new();
        for l in &self.profile.cart {
            if !added.contains(&l.store_id) {
                added.push(l.store_id);
            }
        }
        let mut out: Vec<u32> = self.profile.cart_order.iter().copied().filter(|id| added.contains(id)).collect();
        out.extend(added.into_iter().filter(|id| !self.profile.cart_order.contains(id)));
        out
    }

    /// `Core.trip`: the route through the cart's stores. The request: the start's latitude and longitude (NaN for the
    /// middle of the last search's area), the minutes inside each store, the earliest time to leave (ms; 0 for now),
    /// and 1 to plan only the stores with something left to buy (re-planning from where you are).
    ///
    /// The answer: the drive's minutes and miles; 1 when a leave window fits store hours, then its text ("Leave between
    /// ..."); 1 when the route leaves the state; the problems (count, then each); the stops in order (count, then each
    /// one's store id, name, city, latitude, longitude, its line of times ("12 min, 7.5 mi · arrive 2:15 PM · ...") and
    /// its directions link); then the whole trip's directions link. The order is kept, so the cart lists its stores
    /// that way.
    pub fn trip(&mut self, request: &[u8]) -> Result<Vec<u8>, String> {
        let ask = self.trip_ask(request)?;
        let routed = ask.route()?;
        self.trip_answer(&ask, &routed)
    }

    /// `trip`'s first step, under the lock: the stops and what the plan needs from the state files.
    pub fn trip_ask(&self, request: &[u8]) -> Result<TripAsk, String> {
        let mut r = In::new(request);
        let (lat, lon, minutes, leave_after, only_left) = (r.f64()?, r.f64()?, r.u32()?, r.i64()?, r.u8()? == 1);
        let start = if lat.is_nan() || lon.is_nan() {
            let (lat, lon) = self.centre().ok_or("Pick a start, or search an area first.")?;
            LatLon { lat, lon }
        } else {
            LatLon { lat, lon }
        };
        let cart = &self.profile.cart;
        let left = |id: &u32| cart.iter().any(|l| l.store_id == *id && !l.done);
        let ids: Vec<u32> = self.cart_stores().into_iter().filter(|id| !only_left || left(id)).collect();
        if ids.is_empty() {
            return Err(if only_left { "Every stop is done." } else { "The cart is empty." }.into());
        }
        if ids.len() > MAX_STOPS {
            return Err(format!("A route can visit up to {MAX_STOPS} stores; remove some to plan it."));
        }
        let mut stores: HashMap<u32, TripStore> = HashMap::new();
        let mut points = vec![start];
        for id in &ids {
            let line = cart.iter().find(|l| l.store_id == *id).ok_or("a cart store with no items")?;
            let info = self.store_info(*id);
            let trip = info.map_or_else(|| TripStore { name: line.store.clone(), ..Default::default() }, |i| i.trip);
            stores.insert(*id, trip);
            points.push(LatLon { lat: line.lat, lon: line.lon });
        }
        let state = cart.first().map(|l| l.state.clone()).unwrap_or_default();
        let outline = self
            .files()
            .find(|f| model::State::from_code(f.state).is_some_and(|s| s.usps() == state))
            .map(|f| f.outline.iter().map(|p| p.iter().map(|r| r.iter().map(|x| [x[0].to_native(), x[1].to_native()]).collect()).collect()).collect())
            .unwrap_or_default();
        let not_before = if leave_after > 0 { leave_after } else { crate::screens::now_ms() } as f64;
        Ok(TripAsk { start, ids, stores, points, minutes: f64::from(minutes.clamp(1, 120)), not_before, state, outline })
    }

    /// `trip`'s last step, under the lock: the answer, and the order kept for the cart.
    pub fn trip_answer(&mut self, ask: &TripAsk, routed: &Routed) -> Result<Vec<u8>, String> {
        let (plan, stores, start) = (&routed.plan, &ask.stores, ask.start);
        let cart = &self.profile.cart;
        let mut problems = plan.problems.clone();
        if routed.leaves {
            problems.push(format!("The driving route leaves {}", ask.state));
        }
        let tz = plan.stops.first().and_then(|s| stores[&s.store_id].timezone.clone());
        let tz = tz.as_deref();
        let leave = match plan.leave_window {
            None => "Can't fit this trip into store hours today or tomorrow".to_owned(),
            Some((from, to)) if !to.is_finite() => format!("Leave any time from {} (store hours unknown)", day_time(from, tz)),
            Some((from, to)) => format!("Leave between {} and {}", day_time(from, tz), time(to, tz)),
        };
        let mut o = Out::ok();
        o.f64(normalize::js::round(plan.drive_sec / 60.0)).f64(normalize::js::round(plan.drive_miles * 10.0) / 10.0);
        o.u8(u8::from(plan.leave_window.is_some())).text(&leave).u8(u8::from(routed.leaves));
        // "No time today or tomorrow" is the leave line already.
        let shown: Vec<&String> = problems.iter().filter(|p| !p.starts_with("No time")).collect();
        o.u32(shown.len() as u32);
        for p in shown {
            o.text(p);
        }
        o.u32(plan.stops.len() as u32);
        for s in &plan.stops {
            let st = &stores[&s.store_id];
            let tz = st.timezone.as_deref();
            // The cart may have changed while the routing server was asked.
            let city = cart.iter().find(|l| l.store_id == s.store_id).map_or("", |l| l.city.as_str());
            let closes = match s.closes_at {
                Some(c) => format!(" · closes {}", time(c, tz)),
                None if !s.hours_known => " · hours unknown".into(),
                None => String::new(),
            };
            let times = format!(
                "{} min, {:.1} mi · arrive {} · done {}{closes}",
                normalize::js::round(s.drive_sec / 60.0),
                s.drive_miles,
                time(s.arrive_at, tz),
                time(s.done_at, tz)
            );
            let p = ask.at(s.store_id);
            o.u32(s.store_id).text(&st.name).text(city).f64(p.lat).f64(p.lon).text(&times);
            o.text(&format!("https://www.google.com/maps/dir/?api=1&destination={},{}&travelmode=driving", p.lat, p.lon));
        }
        let stops: Vec<(f64, f64)> = plan.order.iter().map(|id| (ask.at(*id).lat, ask.at(*id).lon)).collect();
        o.text(&maps_link((start.lat, start.lon), &stops));
        // The same trip split for Google Maps' limits: 9 stops between in the app, 3 in a browser.
        for per in [9, 3] {
            let links = maps_links((start.lat, start.lon), &stops, per);
            o.u32(links.len() as u32);
            for l in &links {
                o.text(l);
            }
        }
        // Keep the order: stores not planned this time (done ones on a re-plan) go first, as they were visited.
        let mut order: Vec<u32> = self.cart_stores().into_iter().filter(|id| !plan.order.contains(id)).collect();
        order.extend(&plan.order);
        self.profile.cart_order = order;
        self.save_profile()?;
        Ok(o.finish())
    }
}

/// A route to plan (`Phone::trip_ask`): owned, so the routing server is asked with no lock held.
pub struct TripAsk {
    start: LatLon,
    ids: Vec<u32>,
    stores: HashMap<u32, TripStore>,
    /// The start, then each store in `ids`' order.
    points: Vec<LatLon>,
    minutes: f64,
    not_before: f64,
    state: String,
    /// The cart's state's outline, to see whether the route leaves it.
    outline: Vec<Vec<Vec<[f64; 2]>>>,
}

/// The plan, with drive times from the routing server (`TripAsk::route`).
pub struct Routed {
    plan: Plan,
    leaves: bool,
}

impl TripAsk {
    fn at(&self, id: u32) -> LatLon {
        self.ids.iter().position(|x| *x == id).map_or(self.start, |i| self.points[i + 1])
    }

    /// Asks the routing server for the drive times between the stops, plans the order, then asks for its line.
    pub fn route(&self) -> Result<Routed, String> {
        let index_of: HashMap<u32, usize> = self.ids.iter().enumerate().map(|(i, id)| (*id, i + 1)).collect();
        let m = block_on(router()?.matrix(&self.points))?.map_err(|e| match e {
            route::Error::Unreachable(_) => "Planning the route needs a connection, and the routing server can't be reached.".to_owned(),
            e => e.to_string(),
        })?;
        let plan = plan_route(&self.ids, &self.stores, &m.sec, &m.miles, &index_of, self.minutes, self.not_before);
        if plan.stops.is_empty() {
            return Err("No road route reaches every store in the cart.".into());
        }
        let mut ordered = vec![self.start];
        ordered.extend(plan.order.iter().map(|id| self.at(*id)));
        // The route's line, only to see whether it leaves the state.
        let line = block_on(router()?.route(&ordered))?.map(|r| r.line).unwrap_or_default();
        Ok(Routed { leaves: self.leaves_state(&line), plan })
    }

    /// Whether more than half a kilometre of a route's line is outside the state (`routesLeaveState`; border roads
    /// wobble). Measured by each piece of the line whose middle is outside the state's outline.
    fn leaves_state(&self, line: &[[f64; 2]]) -> bool {
        if self.outline.is_empty() {
            return false;
        }
        let inside = |lon: f64, lat: f64| self.outline.iter().any(|p| search::in_shape(lon, lat, p));
        let outside: f64 = line
            .windows(2)
            .filter(|w| !inside((w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0))
            .map(|w| search::metres(w[0][1], w[0][0], w[1][1], w[1][0]))
            .sum();
        outside > 500.0
    }
}

pub(crate) fn bill_item(l: &CartLine) -> BillItem {
    BillItem {
        store_id: l.store_id,
        store_name: l.store.clone(),
        city: (!l.city.is_empty()).then(|| l.city.clone()),
        price: l.price,
        license: l.license.clone(),
        original_price: l.original_price,
        tax_rate: l.tax_rate,
        tax_included: l.tax_included,
        typical_price: l.typical_price,
    }
}
