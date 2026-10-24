//! Deals: what kind a deal is, who it's for, which weekdays it runs, and deal lines read out of a store's own text
//! (`src/lib/deals.ts`).

use crate::js::{self, js_re};
use model::{DealKind, Eligibility};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub struct DealInfo {
    pub title: String,
    pub kind: Option<DealKind>,
    pub pct: Option<f64>,
    pub amount: Option<f64>,
    pub eligibility: Vec<Eligibility>,
    /// 0 = Sunday, ascending.
    pub weekdays: Vec<u8>,
    /// Milliseconds since 1970 (UTC).
    pub ends_at: Option<i64>,
}

// Day names, full or short. Short ones count only in a range or list of days ("Mon-Fri", "Sat/Sun", "Mon, Wed & Fri")
// or before a colon ("Fri: ..."), so "Sun-grown" and "sat" in a sentence don't.
const DAY: &str = r"(sun(?:day)?|mon(?:day)?|tue(?:s(?:day)?)?|wed(?:s|nesday)?|thu(?:r(?:s(?:day)?)?)?|fri(?:day)?|sat(?:urday)?)s?";

fn day_number(w: &str) -> Option<u8> {
    let lower = w.to_lowercase();
    let short: String = lower.chars().take(3).collect();
    ["sun", "mon", "tue", "wed", "thu", "fri", "sat"].iter().position(|d| *d == short).map(|d| d as u8)
}

static DAY_RANGE: LazyLock<Regex> =
    LazyLock::new(|| js::re(&format!(r"\b{DAY}\s*(?:-|–|—|thru|through|to)\s*{DAY}\b"), "i"));
static DAY_LIST: LazyLock<Regex> =
    LazyLock::new(|| js::re(&format!(r"\b{DAY}(?:\s*(?:/|&|\+|,|\band\b)\s*{DAY}\b)+"), "i"));
static DAY_ONE: LazyLock<Regex> = LazyLock::new(|| js::re(&format!(r"\b{DAY}\b"), "i"));
static DAY_COLON: LazyLock<Regex> = LazyLock::new(|| js::re(&format!(r"\b{DAY}\s*:"), "i"));

/// The weekdays a deal line names (0 = Sunday), in the order found.
fn weekdays_in(text: &str, days: &mut Vec<u8>) {
    let mut add = |d: Option<u8>| {
        // day_number of a DAY match is always a day; JavaScript would add -1 otherwise, which can't happen.
        if let Some(d) = d.filter(|d| !days.contains(d)) {
            days.push(d);
        }
    };
    for m in DAY_RANGE.captures_iter(text) {
        // "Fri-Sun" wraps past Saturday.
        let (Some(mut d), Some(end)) = (day_number(&m[1]), day_number(&m[2])) else { continue };
        for _ in 0..7 {
            add(Some(d));
            if d == end {
                break;
            }
            d = (d + 1) % 7;
        }
    }
    for m in DAY_LIST.find_iter(text) {
        for w in DAY_ONE.captures_iter(m.as_str()) {
            add(day_number(&w[1]));
        }
    }
    for m in js_re!(r"\b(sunday|monday|tuesday|wednesday|thursday|friday|saturday)s?\b", "i").captures_iter(text) {
        add(day_number(&m[1]));
    }
    for m in DAY_COLON.captures_iter(text) {
        add(day_number(&m[1]));
    }
}

// Alliterative day names stores use: "Munchie Monday", "Wax Wednesday", "Flower Friday", ...
static DAY_NICKNAMES: LazyLock<Vec<(Regex, u8)>> = LazyLock::new(|| {
    [
        (r"\b(?:munchie|motivation|mmj|marley)\s+monday", 1), (r"\b(?:toke|terp|tasty)\s+tuesday", 2),
        (r"\b(?:wax|wellness|weed)\s+wednesday", 3), (r"\bthirsty\s+thursday", 4),
        (r"\b(?:flower|fire|freaky)\s+friday", 5), (r"\b(?:shatter|sativa|stoner)\s+saturday", 6),
        (r"\b(?:sunday\s+funday|sativa\s+sunday)", 0),
    ]
    .into_iter()
    .map(|(p, d)| (js::re(p, "i"), d))
    .collect()
});

static ELIGIBILITY_RULES: LazyLock<Vec<(Eligibility, Regex)>> = LazyLock::new(|| {
    [
        (Eligibility::Veteran, r"\b(?:veterans?|vets?|military|active\s+duty)\b"),
        (Eligibility::Senior, r"\b(?:seniors?|elders?|65\s*\+|60\s*\+|aarp)\b"),
        (Eligibility::FirstTime, r"\b(?:first[\s-]*time|1st[\s-]*time|new\s+patients?|new\s+customers?)\b"),
        (Eligibility::Industry, r"\b(?:industry|budtenders?)\b"),
        (Eligibility::Student, r"\b(?:students?|college)\b"),
    ]
    .into_iter()
    .map(|(e, p)| (e, js::re(p, "i")))
    .collect()
});

const LEAD: &str = r"\b(?:ends?|ending|thru|through|until|till|expires?|valid\s+(?:thru|through|until))\s+";

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// Days from 1970-01-01 to a civil date, months running over into years as `Date.UTC` does (month 0 = January).
fn days_from_civil(year: i64, month0: i64, day: i64) -> i64 {
    let y = year + month0.div_euclid(12);
    let m = month0.rem_euclid(12) + 1;
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + day - 1
}

/// `Date.UTC(y, m0, d, h, min)`.
pub fn date_utc(y: i64, m0: i64, d: i64, h: i64, min: i64) -> i64 {
    (days_from_civil(y, m0, d) * 1440 + h * 60 + min) * 60_000
}

/// `new Date(ms).toISOString()`.
pub fn iso(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    // civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let year = if (0..=9999).contains(&y) { format!("{y:04}") } else if y < 0 { format!("-{:06}", -y) } else { format!("+{y:06}") };
    format!("{year}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000)
}

/// An end date the text states: "ends 10/31", "through Oct 31", "until 11/5/2026". `year` is the year it is now
/// where this runs (`now.getFullYear()`); a date with no year more than 60 days gone is next year's.
pub fn end_date(text: &str, now_ms: i64, year: i64) -> Option<i64> {
    let make = |m: i64, d: i64, y: Option<i64>| {
        let y = y.filter(|y| *y != 0);
        let full = y.map_or(year, |y| if y < 100 { 2000 + y } else { y });
        let mut dt = date_utc(full, m - 1, d, 23, 59);
        if y.is_none() && dt < now_ms - 60 * 86_400_000 {
            dt = date_utc(full + 1, m - 1, d, 23, 59);
        }
        dt
    };
    static NUM: LazyLock<Regex> = LazyLock::new(|| js::re(&format!(r"{LEAD}(\d{{1,2}})/(\d{{1,2}})(?:/(\d{{2,4}}))?"), "i"));
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        js::re(&format!(r"{LEAD}({})[a-z]*\.?\s+(\d{{1,2}})(?:,?\s+(\d{{4}}))?", MONTHS.join("|")), "i")
    });
    let num = |s: &str| js::number(s) as i64;
    if let Some(m) = NUM.captures(text) {
        return Some(make(num(&m[1]), num(&m[2]), m.get(3).map(|y| num(y.as_str()))));
    }
    let m = NAMED.captures(text)?;
    let month = MONTHS.iter().position(|x| *x == m[1].to_lowercase().chars().take(3).collect::<String>())? as i64 + 1;
    Some(make(month, num(&m[2]), m.get(3).map(|y| num(y.as_str()))))
}

/// Kind, size, audience and days of one deal line.
pub fn classify_deal(title: &str, discount_label: Option<&str>, source_kind: Option<&str>, now_ms: i64, year: i64) -> DealInfo {
    let text = format!("{title} {}", discount_label.unwrap_or(""));
    let pct = js_re!(r"(\d{1,2}(?:\.\d+)?)\s*%\s*off", "i")
        .captures(&text)
        .or_else(|| js_re!(r"(\d{1,2})\s*percent\s*off", "i").captures(&text))
        .or_else(|| js_re!(r"-(\d{1,2})%").captures(&text))
        .map(|m| js::number(&m[1]));
    let dollar = js_re!(r"\$\s*(\d+(?:\.\d{1,2})?)\s*off", "i").captures(&text).map(|m| js::number(&m[1]));
    let kind = if js_re!(r"\b(?:bogo|buy\s+(?:one|1|\d+)\s*,?\s*get\s+(?:one|1|\d+)|b\d+g\d+|2\s*for\s*1)\b", "i").is_match(&text) {
        Some(DealKind::Bogo)
    // "5/$27", "2 for $45", "3g for $25", "28g/$150", "10 for 100", "mix and match".
    } else if js_re!(r"\b(?:\d+(?:\.\d+)?\s*(?:g|grams?|oz|ct|pk|pack)?\s*(?:\/|for)\s*\$\s*\d+|\d+\s*for\s*\d+|bundle|mix\s*(?:and|&|n)\s*match)\b", "i").is_match(&text)
        || source_kind == Some("bundle")
    {
        Some(DealKind::Bundle)
    } else if pct.is_some() {
        Some(DealKind::PctOff)
    } else if dollar.is_some() {
        Some(DealKind::DollarOff)
    } else if js_re!(r"\b(?:loyalty|points|rewards?|punch\s*card)\b", "i").is_match(&text) {
        Some(DealKind::Loyalty)
    } else if source_kind == Some("sale") || js_re!(r"\b(?:sale|deal|special|discount)\b", "i").is_match(&text) {
        Some(DealKind::Sale)
    } else {
        None
    };

    let mut weekdays: Vec<u8> = Vec::new();
    for (re, d) in DAY_NICKNAMES.iter() {
        if re.is_match(&text) && !weekdays.contains(d) {
            weekdays.push(*d);
        }
    }
    // Daily deals aren't tied to a day.
    if !js_re!(r"\b(?:every\s*day|daily)\b", "i").is_match(&text) && js_re!(r"\bweekends?\b", "i").is_match(&text) {
        for d in [0, 6] {
            if !weekdays.contains(&d) {
                weekdays.push(d);
            }
        }
    }
    weekdays_in(&text, &mut weekdays);
    weekdays.sort_unstable();

    DealInfo {
        title: js::trim(title).to_owned(),
        kind,
        pct,
        amount: dollar,
        eligibility: ELIGIBILITY_RULES.iter().filter(|(_, re)| re.is_match(&text)).map(|(e, _)| *e).collect(),
        weekdays,
        ends_at: end_date(&text, now_ms, year),
    }
}

/// Splits like `/\n|(?<=[.!?])\s+(?=[A-Z])|\s+[•·]\s+/`: at line breaks, between sentences, and around bullets.
fn split_lines(text: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let space_run = |i: usize| {
        let mut j = i;
        while j < chars.len() && js::is_space(chars[j].1) {
            j += 1;
        }
        j
    };
    // The length in chars of the separator starting at char i, trying the alternatives in order.
    let separator = |i: usize| -> Option<usize> {
        if chars[i].1 == '\n' {
            return Some(1);
        }
        let j = space_run(i);
        if j == i {
            return None;
        }
        // Every char before j is a space, so only the end of the run can be followed by a capital or a bullet.
        if i > 0 && matches!(chars[i - 1].1, '.' | '!' | '?') && j < chars.len() && chars[j].1.is_ascii_uppercase() {
            return Some(j - i);
        }
        if j < chars.len() && matches!(chars[j].1, '•' | '·') {
            let k = space_run(j + 1);
            if k > j + 1 {
                return Some(k - i);
            }
        }
        None
    };
    let byte = |i: usize| chars.get(i).map_or(text.len(), |c| c.0);
    let mut out = Vec::new();
    let (mut p, mut q) = (0, 0);
    while q < chars.len() {
        match separator(q) {
            Some(n) => {
                out.push(&text[byte(p)..byte(q)]);
                p = q + n;
                q = p;
            }
            None => q += 1,
        }
    }
    out.push(&text[byte(p)..]);
    out
}

/// Deal lines from a store's own text (announcement, description, first-time note). HTML is stripped and the text
/// split into lines and sentences; a line is a deal when it has a price, percent or deal word in it.
pub fn deals_from_text(text: &str, now_ms: i64, year: i64) -> Vec<DealInfo> {
    let plain = js_re!(r"<\s*(?:br|\/p|\/li|\/div|\/h\d)\s*\/?>", "i").replace_all(text, "\n");
    let plain = js_re!(r"<[^>]+>").replace_all(&plain, " ");
    let plain = plain.replace("&nbsp;", " ").replace("&amp;", "&");
    let plain = js_re!(r"&#39;|&apos;").replace_all(&plain, "'").replace("&quot;", "\"");
    let lines = split_lines(&plain).into_iter().filter_map(|l| {
        let l = js_re!(r"\s+").replace_all(l, " ");
        let l = js_re!(r"^[-*•\s]+").replace(&l, "");
        let l = js::trim(&l).to_owned();
        (6..=200).contains(&js::len16(&l)).then_some(l)
    });
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let deal_words = js_re!(r"(\d+\s*%|\$\s*\d+\s*off|\bbogo\b|\bbuy\s+\w+\s*,?\s*get\b|\bfor\s*\$\s*\d+|\d+\s*\/\s*\$\s*\d+|\bdeals?\b|\bspecials?\b|\bdiscounts?\b|\bsale\b|\bloyalty\b|\bpoints\b|\bhappy\s+hour\b)", "i");
    // Lines that say deals exist without giving one ("Check out our deals!", "Sign up for our loyalty program").
    let promo_only = js_re!(r"\b(?:sign\s+up|join|follow|check\s+out|ask\s+(?:about|your)|claim\s+the\s+deal|before\s+you\s+head|download|text\s+\w+\s+to|see\s+(?:store|budtender)|stop\s+(?:by|in))\b", "i");
    let generic_only = js_re!(r"^[^\d%$]*\b(?:deals?|specials?|discounts?|sale|loyalty|points|rewards?)\b[^\d%$]*$", "i");
    for line in lines {
        if !deal_words.is_match(&line) {
            continue;
        }
        // Tax notes aren't deals ("all prices include tax").
        if js_re!(r"\b(?:tax(?:es)?\s+included|includ(?:es|ing)\s+tax|out[\s-]the[\s-]door|otd)\b", "i").is_match(&line)
            && !js_re!(r"\d+\s*%\s*off|\$\s*\d+\s*off", "i").is_match(&line)
        {
            continue;
        }
        // No number, no audience, nothing but a deal word or a call to action: not a deal.
        let info = classify_deal(&line, None, None, now_ms, year);
        if !js_re!(r"\d").is_match(&line) && info.eligibility.is_empty() && info.kind != Some(DealKind::Bogo)
            && (promo_only.is_match(&line) || generic_only.is_match(&line))
        {
            continue;
        }
        if !seen.insert(line.to_lowercase()) {
            continue;
        }
        out.push(info);
    }
    out.truncate(20);
    out
}

/// "Ends today", "Ends tomorrow", "Ends in 3 days" for a deal ending within 3 days. Weedmaps' feed deals always end
/// at the end of the day (each refresh renews them), so they never get it.
pub fn ending_soon(ends_at: Option<i64>, source: &str, now_ms: i64) -> Option<String> {
    let ends = ends_at.filter(|_| source != "weedmaps")?;
    let ms = ends - now_ms;
    if ms <= 0 || ms > 3 * 86_400_000 {
        return None;
    }
    Some(match ms / 86_400_000 {
        0 => "Ends today".into(),
        1 => "Ends tomorrow".into(),
        days => format!("Ends in {days} days"),
    })
}
