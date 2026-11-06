//! The best visiting order for a set of stores, and the window of departure times that gets you to every store while
//! it's open (`planRoute` in `src/lib/trip.ts`). Drive times come from the caller (`route`, or a phone's own).

use model::WeekHours;
use normalize::hours::windows_for_day;
use std::cmp::Ordering;
use std::collections::HashMap;

const DAY_MS: f64 = 86_400_000.0;

/// A store on the trip: its name for the problems list, its hours and time zone.
#[derive(Debug, Clone, Default)]
pub struct TripStore {
    pub name: String,
    pub hours: Option<WeekHours>,
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedStop {
    pub store_id: u32,
    pub drive_sec: f64,
    pub drive_miles: f64,
    /// ms, when leaving at `leave_at`.
    pub arrive_at: f64,
    pub done_at: f64,
    pub closes_at: Option<f64>,
    pub hours_known: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Store ids in visiting order.
    pub order: Vec<u32>,
    pub drive_sec: f64,
    pub drive_miles: f64,
    /// Leave any time in this window and every store is open the whole time you're there. `to` is infinite when no
    /// store on the route has known hours.
    pub leave_window: Option<(f64, f64)>,
    /// The time the schedule assumes.
    pub leave_at: Option<f64>,
    pub stops: Vec<PlannedStop>,
    pub problems: Vec<String>,
}

/// Every order of `xs`, as the TypeScript's `permutations` lists them.
pub fn permutations<T: Copy>(xs: &[T]) -> Vec<Vec<T>> {
    if xs.len() <= 1 {
        return vec![xs.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..xs.len() {
        let rest: Vec<T> = xs[..i].iter().chain(&xs[i + 1..]).copied().collect();
        for p in permutations(&rest) {
            let mut v = Vec::with_capacity(xs.len());
            v.push(xs[i]);
            v.extend(p);
            out.push(v);
        }
    }
    out
}

fn intersect(a: &[(f64, f64)], b: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for &(s1, e1) in a {
        for &(s2, e2) in b {
            let (s, e) = (s1.max(s2), e1.min(e2));
            if s <= e {
                out.push((s, e));
            }
        }
    }
    out.sort_by(|x, y| (x.0 - y.0).partial_cmp(&0.0).unwrap_or(Ordering::Equal));
    out
}

/// Plan `a` is better than `b`: it fits store hours, then can leave sooner, then drives less.
fn better(a: &Plan, b: &Plan) -> bool {
    if a.leave_window.is_some() != b.leave_window.is_some() {
        return a.leave_window.is_some();
    }
    if let (Some(x), Some(y)) = (a.leave_window, b.leave_window)
        && x.0 != y.0
    {
        return x.0 < y.0;
    }
    a.drive_sec < b.drive_sec
}

/// Tries every visiting order of `store_ids`. `sec` and `miles` are drive times between points, None where no road
/// route was found: index 0 is the start, then the points `index_of` gives each store. `dwell_min` is the minutes to
/// shop at each store, `not_before` the earliest time to leave (ms). No waiting outside a closed store: if one opens
/// later, you leave later. Looks at the day of `not_before` and, if nothing fits, the next day.
pub fn plan_route(
    store_ids: &[u32],
    stores: &HashMap<u32, TripStore>,
    sec: &[Vec<Option<f64>>],
    miles: &[Vec<Option<f64>>],
    index_of: &HashMap<u32, usize>,
    dwell_min: f64,
    not_before: f64,
) -> Plan {
    let dwell = dwell_min * 60000.0;
    let mut best: Option<Plan> = None;
    for order in permutations(store_ids) {
        // Offsets from departure: arrival time at each stop, with no waiting.
        let (mut t, mut prev, mut drive_sec, mut drive_miles, mut reachable) = (0.0, 0usize, 0.0, 0.0, true);
        let mut legs: Vec<(f64, f64, f64)> = Vec::new();
        for id in &order {
            let i = index_of[id];
            let (Some(s), Some(m)) = (sec[prev][i], miles[prev][i]) else {
                reachable = false;
                break;
            };
            t += s * 1000.0;
            legs.push((t, s, m));
            t += dwell;
            drive_sec += s;
            drive_miles += m;
            prev = i;
        }
        if !reachable {
            continue;
        }

        // Departure times that work for every stop, on the first day that has any.
        let mut window: Option<(f64, f64)> = None;
        let mut problems: Vec<String> = Vec::new();
        for day in [0.0, 1.0] {
            let at = not_before + day * DAY_MS;
            let mut allowed = vec![(f64::NEG_INFINITY, f64::INFINITY)];
            for (k, id) in order.iter().enumerate() {
                let st = &stores[id];
                // Hours unknown: no limit from this store.
                let Some(w) = windows_for_day(st.hours.as_ref(), st.timezone.as_deref(), at) else { continue };
                let shifted: Vec<(f64, f64)> = w.iter().map(|&(s, e)| (s - legs[k].0, e - dwell - legs[k].0)).collect();
                allowed = intersect(&allowed, &shifted);
            }
            if let Some(fits) = allowed.iter().map(|&(s, e)| (s.max(not_before), e)).find(|&(s, e)| s <= e) {
                window = Some(fits);
                break;
            }
        }
        if window.is_none() {
            problems.push("No time today or tomorrow gets you to every store while it's open".into());
        }

        let leave_at = window.map_or(not_before, |w| w.0);
        let stops: Vec<PlannedStop> = order
            .iter()
            .enumerate()
            .map(|(k, id)| {
                let st = &stores[id];
                let arrive_at = leave_at + legs[k].0;
                let w = windows_for_day(st.hours.as_ref(), st.timezone.as_deref(), arrive_at);
                let in_win = w.as_ref().and_then(|w| w.iter().find(|&&(s, e)| arrive_at >= s && arrive_at < e));
                PlannedStop {
                    store_id: *id,
                    drive_sec: legs[k].1,
                    drive_miles: legs[k].2,
                    arrive_at,
                    done_at: arrive_at + dwell,
                    closes_at: in_win.map(|w| w.1),
                    hours_known: w.is_some(),
                }
            })
            .collect();
        for s in &stops {
            if !s.hours_known {
                problems.push(format!("Hours unknown for {}", stores[&s.store_id].name));
            }
        }
        let plan = Plan { order, drive_sec, drive_miles, leave_window: window, leave_at: window.map(|_| leave_at), stops, problems };
        if best.as_ref().is_none_or(|b| better(&plan, b)) {
            best = Some(plan);
        }
    }
    best.unwrap_or_else(|| Plan {
        order: store_ids.to_vec(),
        drive_sec: 0.0,
        drive_miles: 0.0,
        leave_window: None,
        leave_at: None,
        stops: vec![],
        problems: vec!["No road route found to one of these stores".into()],
    })
}

/// A Google Maps directions link through the stops (opens the maps app on a phone): `mapsLink` in `src/server/trip.ts`.
pub fn maps_link(start: (f64, f64), stops: &[(f64, f64)]) -> String {
    let p = |(lat, lon): (f64, f64)| format!("{lat:.6},{lon:.6}");
    let Some(dest) = stops.last() else { return String::new() };
    let via: Vec<String> = stops[..stops.len() - 1].iter().map(|&x| p(x)).collect();
    let via = via.join("|");
    let waypoints = if via.is_empty() { String::new() } else { format!("&waypoints={}", encode_component(&via)) };
    format!("https://www.google.com/maps/dir/?api=1&origin={}&destination={}{waypoints}&travelmode=driving", p(start), p(*dest))
}

/// The trip as back-to-back Google Maps links when it has more stops than one link takes (PLAN-REWRITE.md "Routing and
/// navigation", Handing off to Google Maps): each link has at most `waypoints` stops between its start and its end
/// (9 in the Maps app, 3 in a phone's browser), and each next link starts where the last one ended, so no stop is
/// dropped or repeated. One link when the trip fits; none with no stops.
pub fn maps_links(start: (f64, f64), stops: &[(f64, f64)], waypoints: usize) -> Vec<String> {
    let per = waypoints + 1;
    let mut out = Vec::new();
    let mut from = start;
    for part in stops.chunks(per.max(1)) {
        out.push(maps_link(from, part));
        from = *part.last().unwrap();
    }
    out
}

/// JavaScript's `encodeURIComponent`.
fn encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permutation_order() {
        assert_eq!(permutations(&[1, 2, 3]), vec![vec![1, 2, 3], vec![1, 3, 2], vec![2, 1, 3], vec![2, 3, 1], vec![3, 1, 2], vec![3, 2, 1]]);
    }

    #[test]
    fn links_split() {
        let stops: Vec<(f64, f64)> = (1..=15).map(|i| (36.0 + i as f64 / 100.0, -95.0)).collect();
        let start = (36.0, -95.0);
        // 15 stops: 10 (9 between, then the end) and 5 in the app; 4, 4, 4, 3 in a browser.
        let app = maps_links(start, &stops, 9);
        assert_eq!(app.len(), 2);
        assert_eq!(app[0], maps_link(start, &stops[..10]));
        assert_eq!(app[1], maps_link(stops[9], &stops[10..]));
        let web = maps_links(start, &stops, 3);
        assert_eq!(web.len(), 4);
        assert!(web[3].starts_with("https://www.google.com/maps/dir/?api=1&origin=36.120000,-95.000000&destination=36.150000"));
        for (n, want) in [(1usize, 1usize), (2, 1), (4, 1), (9, 1), (10, 1), (11, 2)] {
            assert_eq!(maps_links(start, &stops[..n], 9).len(), want, "{n} stops");
        }
        assert!(maps_links(start, &[], 9).is_empty());
        // The longest link stays under Google's 2,048 characters.
        assert!(app.iter().all(|l| l.len() < 2048));
    }

    #[test]
    fn link() {
        assert_eq!(
            maps_link((36.1, -95.9), &[(36.2, -95.8), (36.3, -95.7)]),
            "https://www.google.com/maps/dir/?api=1&origin=36.100000,-95.900000&destination=36.300000,-95.700000&waypoints=36.200000%2C-95.800000&travelmode=driving"
        );
    }
}
