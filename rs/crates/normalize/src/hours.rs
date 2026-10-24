//! Store hours: reading them from each source, and checking them against a time (`src/lib/hours.ts`).
//!
//! `WeekHours` holds minutes after local midnight, Sunday first. A close above 1440 means the store closes after
//! midnight; an empty day is closed; a missing day means the source didn't say.

use crate::js::{self, js_re};
use model::{Span, WeekHours};
use serde_json::Value;

pub const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

fn full_day(name: &str) -> Option<usize> {
    ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"]
        .iter()
        .position(|d| *d == name.to_lowercase())
}

/// JavaScript truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `String(v)` for a JSON value (undefined is a missing value).
fn js_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => js::num_text(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| if x.is_null() { String::new() } else { js_string(Some(x)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// "9:00am" -> 540, "12:00pm" -> 720, "19:00" -> 1140. None when it can't be read.
pub fn parse_clock(s: &str) -> Option<u16> {
    let lower = js::trim(s).to_lowercase();
    let m = js_re!(r"^(\d{1,2})(?::(\d{2}))?\s*(am|pm)?$").captures(&lower)?;
    let mut h: u16 = m[1].parse().ok()?;
    let min: u16 = m.get(2).map_or(Some(0), |x| x.as_str().parse().ok())?;
    match m.get(3).map(|x| x.as_str()) {
        Some("am") if h == 12 => h = 0,
        Some("pm") if h != 12 => h += 12,
        _ => {}
    }
    if h > 24 || min > 59 {
        return None;
    }
    Some(h * 60 + min)
}

/// `parseClock` of a JSON value: only text is read.
fn clock(v: Option<&Value>) -> Option<u16> {
    v.and_then(Value::as_str).and_then(parse_clock)
}

fn span(open: u16, close: u16) -> Span {
    Span { open, close: if close <= open { close + 1440 } else { close } }
}

fn entries(v: &Value) -> Vec<(String, &Value)> {
    match v {
        Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(a) => a.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
        _ => Vec::new(),
    }
}

fn some_day(out: WeekHours) -> Option<WeekHours> {
    out.days.iter().any(Option::is_some).then_some(out)
}

/// Weedmaps listing detail `business_hours`.
pub fn from_weedmaps(bh: &Value) -> Option<WeekHours> {
    if !truthy(bh) || !(bh.is_object() || bh.is_array()) {
        return None;
    }
    let mut out = WeekHours::default();
    for (name, v) in entries(bh) {
        let Some(day) = full_day(&name) else { continue };
        if !truthy(v) {
            continue;
        }
        if v.get("is_closed").is_some_and(truthy) {
            out.days[day] = Some(vec![]);
        } else if v.get("is_allday").is_some_and(truthy) {
            out.days[day] = Some(vec![Span { open: 0, close: 1440 }]);
        } else if let (Some(o), Some(c)) = (clock(v.get("open")), clock(v.get("close"))) {
            out.days[day] = Some(vec![span(o, c)]);
        }
    }
    some_day(out)
}

/// Dutchie store hours, `{ Monday: { active, start: "9:00 AM", end: "8:45 PM" } }`; "open" to "open" is all day.
pub fn from_dutchie(h: &Value) -> Option<WeekHours> {
    if !truthy(h) || !(h.is_object() || h.is_array()) {
        return None;
    }
    let mut out = WeekHours::default();
    for (name, v) in entries(h) {
        let Some(day) = full_day(&name) else { continue };
        if !truthy(v) {
            continue;
        }
        let (start, end) = (v.get("start"), v.get("end"));
        if !v.get("active").is_some_and(truthy) {
            out.days[day] = Some(vec![]);
        } else if start.and_then(Value::as_str) == Some("open") || end.and_then(Value::as_str) == Some("open") {
            out.days[day] = Some(vec![Span { open: 0, close: 1440 }]);
        } else {
            let squeeze = |x: Option<&Value>| js_re!(r"\s+").replace_all(&js_string(x), "").into_owned();
            if let (Some(o), Some(c)) = (parse_clock(&squeeze(start)), parse_clock(&squeeze(end))) {
                out.days[day] = Some(vec![span(o, c)]);
            }
        }
    }
    some_day(out)
}

/// Leafly store `schedules` (storefront hours, not delivery).
pub fn from_leafly(schedules: &Value, open_24_hours: bool) -> Option<WeekHours> {
    if open_24_hours {
        return Some(WeekHours { days: std::array::from_fn(|_| Some(vec![Span { open: 0, close: 1440 }])) });
    }
    if !truthy(schedules) || !(schedules.is_object() || schedules.is_array()) {
        return None;
    }
    let mut out = WeekHours::default();
    for (name, v) in entries(schedules) {
        let Some(day) = full_day(&name) else { continue };
        let st = v.get("store").filter(|s| truthy(s));
        let (open, close) = (st.and_then(|s| s.get("open")), st.and_then(|s| s.get("close")));
        let (Some(open), Some(close)) = (open.filter(|x| truthy(x)), close.filter(|x| truthy(x))) else {
            out.days[day] = Some(vec![]);
            continue;
        };
        let (Some(o), Some(mut c)) = (clock(open.get("time")), clock(close.get("time"))) else { continue };
        let (cd, od) = (close.get("day"), open.get("day"));
        if cd.is_some_and(truthy) && od.is_some_and(truthy) && cd != od {
            c += 1440;
        }
        out.days[day] = Some(vec![span(o, c)]);
    }
    some_day(out)
}

/// Jane store `working_hours`: `[{ day: "monday", period: { from: "07:00", to: "22:00" } }]`. Days not listed are
/// closed.
pub fn from_jane(list: &Value) -> Option<WeekHours> {
    let list = list.as_array().filter(|l| !l.is_empty())?;
    let mut out = WeekHours { days: std::array::from_fn(|_| Some(vec![])) };
    for v in list {
        let name = match v.get("day") {
            None | Some(Value::Null) => String::new(),
            x => js_string(x),
        };
        let period = v.get("period");
        let o = clock(period.and_then(|p| p.get("from")));
        let c = clock(period.and_then(|p| p.get("to")));
        if let (Some(day), Some(o), Some(c)) = (full_day(&name), o, c) {
            let w = if o == c { Span { open: 0, close: 1440 } } else { span(o, c) };
            out.days[day].get_or_insert_with(Vec::new).push(w);
        }
    }
    Some(out)
}

/// Stored hours as Postgres keeps them: `{ "sun": [[open, close]], ... }`.
pub fn from_stored(v: &Value) -> Option<WeekHours> {
    let obj = v.as_object()?;
    let mut out = WeekHours::default();
    for (i, d) in DAYS.iter().enumerate() {
        let Some(list) = obj.get(*d).and_then(Value::as_array) else { continue };
        out.days[i] = Some(
            list.iter()
                .filter_map(|w| Some(Span { open: w.get(0)?.as_f64()? as u16, close: w.get(1)?.as_f64()? as u16 }))
                .collect(),
        );
    }
    Some(out)
}

// ---- time zones ----

/// Old names some sources still send ("US/Eastern" is "America/New_York").
pub fn canonical_zone(tz: &str) -> &str {
    match tz {
        "US/Eastern" => "America/New_York",
        "US/Central" => "America/Chicago",
        "US/Mountain" => "America/Denver",
        "US/Pacific" => "America/Los_Angeles",
        "US/Alaska" => "America/Anchorage",
        "US/Hawaii" => "Pacific/Honolulu",
        "US/Arizona" => "America/Phoenix",
        "US/Michigan" => "America/Detroit",
        "US/East-Indiana" => "America/Indiana/Indianapolis",
        "US/Indiana-Starke" => "America/Indiana/Knox",
        "US/Aleutian" => "America/Adak",
        "US/Samoa" => "Pacific/Pago_Pago",
        _ => tz,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalParts {
    pub y: i32,
    pub m: u8,
    pub d: u8,
    /// 0 = Sunday.
    pub dow: u8,
    /// Minutes after local midnight, with the seconds as a fraction.
    pub minutes: f64,
}

/// Calendar date, weekday and minutes after midnight of an instant in a time zone. None for a zone the time zone
/// database doesn't know (the TypeScript throws there).
pub fn local_parts(ms: f64, tz: &str) -> Option<LocalParts> {
    let zone = jiff::tz::TimeZone::get(tz).ok()?;
    let t = jiff::Timestamp::from_millisecond(ms.floor() as i64).ok()?.to_zoned(zone);
    Some(LocalParts {
        y: t.year().into(),
        m: t.month() as u8,
        d: t.day() as u8,
        dow: t.weekday().to_sunday_zero_offset() as u8,
        minutes: f64::from(t.hour()) * 60.0 + f64::from(t.minute()) + f64::from(t.second()) / 60.0,
    })
}

fn utc_day_ms(y: i32, m: u8, d: u8) -> f64 {
    crate::deals::date_utc(y.into(), i64::from(m) - 1, d.into(), 0, 0) as f64
}

fn offset_ms(ms: f64, tz: &str) -> Option<f64> {
    let p = local_parts(ms, tz)?;
    let as_utc = utc_day_ms(p.y, p.m, p.d) + p.minutes * 60000.0;
    Some(as_utc - (ms / 1000.0).floor() * 1000.0)
}

/// The instant when the clock in `tz` reads the given date plus `minutes` (which may run past 1440).
pub fn zoned_instant(y: i32, m: u8, d: u8, minutes: f64, tz: &str) -> Option<f64> {
    let guess = utc_day_ms(y, m, d) + minutes * 60000.0;
    let t = guess - offset_ms(guess, tz)?;
    // A second pass settles daylight-saving edges.
    Some(guess - offset_ms(t, tz)?)
}

/// Opening windows (as instants) for the local day containing `ms` and the days either side, with back-to-back
/// windows joined. None when that day's hours are unknown.
pub fn windows_for_day(hours: Option<&WeekHours>, tz: Option<&str>, ms: f64) -> Option<Vec<(f64, f64)>> {
    let (hours, tz) = (hours?, tz?);
    let today = local_parts(ms, tz)?;
    hours.days[today.dow as usize].as_ref()?;
    let mut raw = Vec::new();
    for shift in [-1i64, 0, 1] {
        let day = utc_day_ms(today.y, today.m, today.d) as i64 + shift * 86_400_000;
        let dt = jiff::Timestamp::from_millisecond(day).ok()?.to_zoned(jiff::tz::TimeZone::UTC);
        let list = &hours.days[((i64::from(today.dow) + shift + 7) % 7) as usize];
        for w in list.iter().flatten() {
            let (y, m, d) = (dt.year().into(), dt.month() as u8, dt.day() as u8);
            raw.push((zoned_instant(y, m, d, w.open.into(), tz)?, zoned_instant(y, m, d, w.close.into(), tz)?));
        }
    }
    raw.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for w in raw {
        match out.last_mut() {
            Some(last) if w.0 <= last.1 => last.1 = last.1.max(w.1),
            _ => out.push(w),
        }
    }
    Some(out)
}

/// Some(true or false) when hours are known, None when they aren't.
pub fn is_open_at(hours: Option<&WeekHours>, tz: Option<&str>, ms: f64) -> Option<bool> {
    let w = windows_for_day(hours, tz, ms)?;
    Some(w.iter().any(|(s, e)| ms >= *s && ms < *e))
}

/// "8:00 PM" (`toLocaleTimeString` in en-US with the hour and two-digit minutes).
pub fn clock_text(ms: f64, tz: &str) -> Option<String> {
    let p = local_parts(ms, tz)?;
    let total = p.minutes.floor() as u32;
    let (h, min) = (total / 60, total % 60);
    Some(format!("{}:{min:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }))
}

/// "Open until 8:00 PM", "Closed, opens 10:00 AM", "Closed, opens tomorrow 9:00 AM", or "Hours unknown".
pub fn status_text(hours: Option<&WeekHours>, tz: Option<&str>, ms: f64) -> String {
    let (Some(w), Some(tz)) = (windows_for_day(hours, tz, ms), tz) else { return "Hours unknown".into() };
    let day = |t: f64| local_parts(t, tz).map(|p| p.d);
    if let Some((_, end)) = w.iter().find(|(s, e)| ms >= *s && ms < *e) {
        if end - ms >= 86_400_000.0 {
            return "Open 24 hours".into();
        }
        let same_day = day(*end) == day(ms);
        let early = local_parts(*end, tz).is_some_and(|p| p.minutes < 360.0);
        return format!("Open until {}{}", clock_text(*end, tz).unwrap_or_default(),
            if same_day || early { "" } else { " tomorrow" });
    }
    let Some((start, _)) = w.iter().find(|(s, _)| *s > ms) else { return "Closed today and tomorrow".into() };
    let same_day = day(*start) == day(ms);
    format!("Closed, opens {}{}", if same_day { "" } else { "tomorrow " }, clock_text(*start, tz).unwrap_or_default())
}

/// "Mon 9:00 AM–8:00 PM" style lines for a store's week.
pub fn week_text(hours: Option<&WeekHours>) -> Vec<String> {
    let Some(hours) = hours else { return Vec::new() };
    let t = |min: u16| {
        let m = min % 1440;
        let h = m / 60;
        format!("{}:{:02} {}", (h + 11) % 12 + 1, m % 60, if h < 12 { "AM" } else { "PM" })
    };
    DAYS.iter()
        .zip(&hours.days)
        .map(|(d, list)| {
            let label = js::capitalize(d);
            match list {
                None => format!("{label} unknown"),
                Some(l) if l.is_empty() => format!("{label} closed"),
                Some(l) => {
                    let spans: Vec<String> = l
                        .iter()
                        .map(|w| if w.close as i32 - w.open as i32 >= 1440 { "24 hours".into() } else { format!("{}–{}", t(w.open), t(w.close)) })
                        .collect();
                    format!("{label} {}", spans.join(", "))
                }
            }
        })
        .collect()
}
