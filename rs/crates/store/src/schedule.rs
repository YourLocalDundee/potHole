//! Which refresh areas are due, in what order, and how often (`src/server/scheduler.ts` and the `refresh_schedule` view
//! in db/schema.sql). `fetcherd` runs what this picks.

use crate::{Result, View};
use model::{RefreshArea, Run, Source, State, Time};
use serde_json::Value;
use std::collections::HashMap;

/// Joseph's states: refreshed every 12 hours (24 when a pass runs longer), first in line.
pub const CORE_STATES: [&str; 3] = ["OK", "MO", "MI"];

/// An area's place in the schedule.
#[derive(Clone, Debug)]
pub struct Due {
    pub area: RefreshArea,
    pub args: Value,
    pub hours: f64,
    pub core: bool,
    pub requested: bool,
    /// Hours since a whole-US refresh asked for this area, when one did.
    pub pass_hours: Option<f64>,
    /// A scheduled refresh of a state no phone has used in two weeks (demand mode): nobody is waiting for it, so
    /// fetcherd starts it only while minime has room, one a source at a time, after everything else due.
    pub background: bool,
}

fn hours_between(a: Time, b: Time) -> f64 {
    (b.0 - a.0) as f64 / 3_600_000.0
}

/// How long a finished run took, in hours.
fn run_hours(r: &Run) -> Option<f64> {
    r.finished_at.map(|f| hours_between(r.started_at, f))
}

/// The latest finished (ok or partial) run of each source and args, newest first.
fn latest_runs(v: &impl View, scheduled_only: bool) -> Result<HashMap<(Source, String), Run>> {
    let mut out: HashMap<(Source, String), Run> = HashMap::new();
    for r in v.recent_runs(usize::MAX)? {
        let status = v.text(r.status)?.unwrap_or_default();
        if status != "ok" && status != "partial" {
            continue;
        }
        if scheduled_only && v.text(r.trigger)?.as_deref() != Some("schedule") {
            continue;
        }
        let args = v.text(r.args)?.unwrap_or_default();
        out.entry((r.source, canonical(&args))).or_insert(r);
    }
    Ok(out)
}

/// Args as one comparable text (Postgres compares jsonb by value, so key order doesn't matter).
pub fn canonical(args: &str) -> String {
    serde_json::from_str::<Value>(args).map_or(args.to_owned(), |v| sorted(&v).to_string())
}

fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            Value::Object(keys.into_iter().map(|k| (k.clone(), sorted(&m[k]))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        x => x.clone(),
    }
}

/// The areas due now, best first: asked for first, then Joseph's states, then states someone searched in the last hour,
/// then states phones use, then the rest (`Due::background`), the longest waiting first in each. A whole-US refresh's areas count as due. `enabled`: the schedule is on (requests still run).
pub fn due(v: &impl View, now: Time, enabled: bool) -> Result<Vec<Due>> {
    let areas = v.areas()?;
    let scheduled = latest_runs(v, true)?;
    let any = latest_runs(v, false)?;
    let core = |st: Option<State>| st.is_some_and(|s| CORE_STATES.contains(&s.usps()));
    // The source's latest pass over each of Joseph's states, added up.
    let mut source_pass: HashMap<Source, f64> = HashMap::new();
    for a in areas.iter().filter(|a| a.enabled && core(a.state)) {
        let args = canonical(&v.text(a.args)?.unwrap_or_default());
        if let Some(h) = any.get(&(a.source, args)).and_then(run_hours) {
            *source_pass.entry(a.source).or_default() += h;
        }
    }
    let mut out = Vec::new();
    for a in &areas {
        let text = v.text(a.args)?.unwrap_or_default();
        let key = canonical(&text);
        let is_core = core(a.state);
        let used_at = match a.state {
            Some(st) => v.state_used_at(st)?,
            None => None,
        };
        let used = used_at.is_some_and(|t| hours_between(t, now) < 14.0 * 24.0);
        let recent = used_at.is_some_and(|t| hours_between(t, now) < 1.0);
        let last_pass = scheduled.get(&(a.source, key.clone())).and_then(run_hours);
        let hours = if is_core {
            let longest = last_pass.unwrap_or(0.0).max(source_pass.get(&a.source).copied().unwrap_or(0.0));
            if a.every_hours < 24.0 && longest > a.every_hours { 24.0 } else { a.every_hours }
        } else if used && crate::demand_on() {
            // Refresh by demand: a state someone checked in from (or searched) keeps the 12-hour cycle; only its
            // stores near them get menus that often (`run::got_recently`).
            12.0
        } else if crate::demand_on() {
            // Stage 7: every state's store lists weekly, or as often as the source reads menus nobody is near
            // (`outside_hours`: Dutchie two days) when that's sooner.
            a.every_hours.max(crate::outside_hours(a.source).min(168.0))
        } else {
            a.every_hours.max(168.0) * if used { 1.0 } else { 2.0 }
        };
        let requested = a.requested_at.is_some();
        let background = crate::demand_on() && !is_core && !used && !requested && a.pass_requested_at.is_none();
        let is_due = requested
            || (enabled && a.enabled
                && (a.last_run_at.is_none_or(|t| hours_between(t, now) > hours) || a.pass_requested_at.is_some()));
        if !is_due {
            continue;
        }
        // A source resting after refusals waits.
        if v.pause(a.source)?.is_some_and(|p| p.until.0 > now.0) {
            continue;
        }
        // "Load stores and menus here" asks for Dutchie, Weedmaps, Jane, then Leafly: an area waits for the same
        // place's earlier ones.
        let waits = areas.iter().any(|b| {
            b.id != a.id
                && b.requested_at.is_some_and(|br| a.requested_at.is_none_or(|ar| br.0 < ar.0))
                && v.text(b.args).ok().flatten().is_some_and(|t| canonical(&t) == key)
        });
        if waits {
            continue;
        }
        out.push((
            (a.requested_at.map_or(i64::MAX, |t| t.0), !is_core, !recent, background, a.last_run_at.map_or(i64::MIN, |t| t.0)),
            Due {
                area: a.clone(),
                args: serde_json::from_str(&text).unwrap_or(Value::Null),
                hours,
                core: is_core,
                requested,
                pass_hours: a.pass_requested_at.map(|t| hours_between(t, now)),
                background,
            },
        ));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out.into_iter().map(|(_, d)| d).collect())
}

impl Due {
    /// Stores another area (or this one, cut off) already got are skipped: on a scheduled pass, those got within this
    /// area's own interval less an hour; when someone asked, those got in the last hour; in a whole-US refresh, those
    /// got since it started.
    pub fn skip_got_within_hours(&self) -> f64 {
        if self.requested {
            1.0
        } else if let Some(h) = self.pass_hours {
            h.max(1.0 / 60.0)
        } else {
            (self.hours - 1.0).max(1.0)
        }
    }

    /// An area's first load, or one somebody is waiting for, isn't spread out.
    pub fn spread_minutes(&self, minutes: f64) -> f64 {
        if !self.requested && self.pass_hours.is_none() && self.area.last_run_at.is_some() { minutes } else { 0.0 }
    }
}

/// An area's state, when it hasn't one: its inState, the state under the middle of its box, or Leafly's state name.
pub fn state_of(v: &impl View, args: &Value) -> Result<Option<State>> {
    if let Some(st) = args.get("inState").and_then(Value::as_str).and_then(State::parse) {
        return Ok(Some(st));
    }
    if let Some(b) = args.get("bbox").and_then(Value::as_str) {
        let n: Vec<f64> = b.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if n.len() == 4 {
            let (lat, lon) = ((n[0] + n[2]) / 2.0, (n[1] + n[3]) / 2.0);
            for st in State::all() {
                if v.outline(st)?.is_some_and(|o| o.contains(lon, lat)) {
                    return Ok(Some(st));
                }
            }
        }
    }
    Ok(args
        .get("state")
        .and_then(Value::as_str)
        .and_then(|slug| State::all().find(|st| st.name().to_lowercase().replace(' ', "-") == slug.to_lowercase())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_args() {
        assert_eq!(canonical(r#"{"inState":"OK","bbox":"1,2,3,4"}"#), canonical(r#"{"bbox":"1,2,3,4","inState":"OK"}"#));
    }

    #[test]
    fn skip_windows() {
        let area = RefreshArea {
            id: 1, source: Source::Dutchie, args: model::StrId(1), every_hours: 12.0, enabled: true,
            last_run_at: Some(Time(0)), requested_at: None, pass_requested_at: None, state: State::parse("OK"),
        };
        let d = |requested, pass_hours| Due { area: area.clone(), args: Value::Null, hours: 12.0, core: true, requested, pass_hours, background: false };
        assert_eq!(d(true, None).skip_got_within_hours(), 1.0);
        assert_eq!(d(false, Some(80.3)).skip_got_within_hours(), 80.3);
        assert_eq!(d(false, Some(0.0)).skip_got_within_hours(), 1.0 / 60.0);
        assert_eq!(d(false, None).skip_got_within_hours(), 11.0);
        assert_eq!(d(false, None).spread_minutes(30.0), 30.0);
        assert_eq!(d(true, None).spread_minutes(30.0), 0.0);
    }
}
