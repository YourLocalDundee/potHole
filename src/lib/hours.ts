// Store hours: reading them from each source, and checking them against a time.
//
// Stored shape (WeekHours): { sun: [[open, close]], mon: [...], ... } in minutes after
// local midnight. A close above 1440 means the store closes after midnight.
// [] means closed that day. A day that is missing means the source didn't say.

export const DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"] as const;
export type Day = (typeof DAYS)[number];
export type WeekHours = Partial<Record<Day, [number, number][]>>;

const FULL_DAY: Record<string, Day> = {
  sunday: "sun", monday: "mon", tuesday: "tue", wednesday: "wed", thursday: "thu", friday: "fri", saturday: "sat",
};

/** "9:00am" -> 540, "12:00pm" -> 720, "19:00" -> 1140. Null when it can't be read. */
export function parseClock(s: unknown): number | null {
  if (typeof s !== "string") return null;
  const m = s.trim().toLowerCase().match(/^(\d{1,2})(?::(\d{2}))?\s*(am|pm)?$/);
  if (!m) return null;
  let h = Number(m[1]);
  const min = Number(m[2] ?? 0);
  if (m[3] === "am" && h === 12) h = 0;
  if (m[3] === "pm" && h !== 12) h += 12;
  if (h > 24 || min > 59) return null;
  return h * 60 + min;
}

function span(open: number, close: number): [number, number] {
  return [open, close <= open ? close + 1440 : close];
}

/* eslint-disable @typescript-eslint/no-explicit-any */

/** Weedmaps listing detail `business_hours`. */
export function fromWeedmaps(bh: any): WeekHours | null {
  if (!bh || typeof bh !== "object") return null;
  const out: WeekHours = {};
  for (const [name, v] of Object.entries<any>(bh)) {
    const day = FULL_DAY[name.toLowerCase()];
    if (!day || !v) continue;
    if (v.is_closed) out[day] = [];
    else if (v.is_allday) out[day] = [[0, 1440]];
    else {
      const o = parseClock(v.open);
      const c = parseClock(v.close);
      if (o !== null && c !== null) out[day] = [span(o, c)];
    }
  }
  return Object.keys(out).length ? out : null;
}

/** Dutchie store hours, `{ Monday: { active, start: "9:00 AM", end: "8:45 PM" } }`; "open" to "open" is all day. */
export function fromDutchie(h: any): WeekHours | null {
  if (!h || typeof h !== "object") return null;
  const out: WeekHours = {};
  for (const [name, v] of Object.entries<any>(h)) {
    const day = FULL_DAY[name.toLowerCase()];
    if (!day || !v) continue;
    if (!v.active) out[day] = [];
    else if (v.start === "open" || v.end === "open") out[day] = [[0, 1440]];
    else {
      const o = parseClock(String(v.start).replace(/\s+/g, ""));
      const c = parseClock(String(v.end).replace(/\s+/g, ""));
      if (o !== null && c !== null) out[day] = [span(o, c)];
    }
  }
  return Object.keys(out).length ? out : null;
}

/** Leafly store `schedules` (storefront hours, not delivery). */
export function fromLeafly(schedules: any, isOpen24Hours = false): WeekHours | null {
  if (isOpen24Hours) return Object.fromEntries(DAYS.map((d) => [d, [[0, 1440]]])) as WeekHours;
  if (!schedules || typeof schedules !== "object") return null;
  const out: WeekHours = {};
  for (const [name, v] of Object.entries<any>(schedules)) {
    const day = FULL_DAY[name.toLowerCase()];
    if (!day) continue;
    const st = v?.store;
    if (!st || !st.open || !st.close) {
      out[day] = [];
      continue;
    }
    const o = parseClock(st.open.time);
    let c = parseClock(st.close.time);
    if (o === null || c === null) continue;
    if (st.close.day && st.open.day && st.close.day !== st.open.day) c += 1440;
    out[day] = [span(o, c)];
  }
  return Object.keys(out).length ? out : null;
}

/** Jane store `working_hours`: `[{ day: "monday", period: { from: "07:00", to: "22:00" } }]`. Days not listed are closed. */
export function fromJane(list: any): WeekHours | null {
  if (!Array.isArray(list) || !list.length) return null;
  const out: WeekHours = Object.fromEntries(DAYS.map((d) => [d, []])) as WeekHours;
  for (const v of list) {
    const day = FULL_DAY[String(v?.day ?? "").toLowerCase()];
    const o = parseClock(v?.period?.from), c = parseClock(v?.period?.to);
    if (day && o !== null && c !== null) out[day] = [...(out[day] ?? []), o === c ? [0, 1440] : span(o, c)];
  }
  return out;
}

/* eslint-enable @typescript-eslint/no-explicit-any */

// ---- time zone helpers (no libraries: Intl does the work) ----

interface LocalParts { y: number; m: number; d: number; dow: number; minutes: number }

const fmtCache = new Map<string, Intl.DateTimeFormat>();
function fmt(tz: string): Intl.DateTimeFormat {
  let f = fmtCache.get(tz);
  if (!f) {
    f = new Intl.DateTimeFormat("en-US", {
      timeZone: tz, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric",
      hour: "numeric", minute: "numeric", second: "numeric", weekday: "short",
    });
    fmtCache.set(tz, f);
  }
  return f;
}

// Old names some sources still send. Postgres 18's image has only the current names, so "US/Eastern" there is an error
// (the Reports screen failed on it).
const OLD_ZONES: Record<string, string> = {
  "US/Eastern": "America/New_York", "US/Central": "America/Chicago", "US/Mountain": "America/Denver",
  "US/Pacific": "America/Los_Angeles", "US/Alaska": "America/Anchorage", "US/Hawaii": "Pacific/Honolulu",
  "US/Arizona": "America/Phoenix", "US/Michigan": "America/Detroit", "US/East-Indiana": "America/Indiana/Indianapolis",
  "US/Indiana-Starke": "America/Indiana/Knox", "US/Aleutian": "America/Adak", "US/Samoa": "Pacific/Pago_Pago",
};

/** The current name of a time zone ("US/Eastern" is "America/New_York"). */
export const canonicalZone = (tz: string | null): string | null => (tz ? OLD_ZONES[tz] ?? tz : null);

/** Calendar date, weekday and minutes after midnight of an instant in a time zone. */
export function localParts(ms: number, tz: string): LocalParts {
  const p = Object.fromEntries(fmt(tz).formatToParts(new Date(ms)).map((x) => [x.type, x.value]));
  const dow = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].indexOf(p.weekday);
  return { y: +p.year, m: +p.month, d: +p.day, dow, minutes: +p.hour * 60 + +p.minute + +p.second / 60 };
}

function offsetMs(ms: number, tz: string): number {
  const p = localParts(ms, tz);
  const asUtc = Date.UTC(p.y, p.m - 1, p.d) + p.minutes * 60000;
  return asUtc - Math.floor(ms / 1000) * 1000;
}

/** The instant when the clock in `tz` reads the given date plus `minutes` (may run past 1440). */
export function zonedInstant(y: number, m: number, d: number, minutes: number, tz: string): number {
  const guess = Date.UTC(y, m - 1, d) + minutes * 60000;
  let t = guess - offsetMs(guess, tz);
  t = guess - offsetMs(t, tz); // second pass settles daylight-saving edges
  return t;
}

/**
 * Opening windows (as instants) for the local calendar day containing `ms`, plus the days
 * either side, with back-to-back windows joined (so a 24-hour store is one long window and
 * hours that run past midnight carry on). Null when the hours for that day are unknown.
 */
export function windowsForDay(hours: WeekHours | null, tz: string | null, ms: number): [number, number][] | null {
  if (!hours || !tz) return null;
  const today = localParts(ms, tz);
  if (hours[DAYS[today.dow]] === undefined) return null;
  const raw: [number, number][] = [];
  for (const shift of [-1, 0, 1]) {
    const dt = new Date(Date.UTC(today.y, today.m - 1, today.d) + shift * 86400000);
    const list = hours[DAYS[(today.dow + shift + 7) % 7]];
    for (const [o, c] of list ?? []) {
      raw.push([
        zonedInstant(dt.getUTCFullYear(), dt.getUTCMonth() + 1, dt.getUTCDate(), o, tz),
        zonedInstant(dt.getUTCFullYear(), dt.getUTCMonth() + 1, dt.getUTCDate(), c, tz),
      ]);
    }
  }
  raw.sort((a, b) => a[0] - b[0]);
  const out: [number, number][] = [];
  for (const w of raw) {
    const last = out[out.length - 1];
    if (last && w[0] <= last[1]) last[1] = Math.max(last[1], w[1]);
    else out.push([w[0], w[1]]);
  }
  return out;
}

/** True or false when hours are known, null when they aren't. */
export function isOpenAt(hours: WeekHours | null, tz: string | null, ms: number): boolean | null {
  const w = windowsForDay(hours, tz, ms);
  if (!w) return null;
  return w.some(([s, e]) => ms >= s && ms < e);
}

export function clockText(ms: number, tz: string): string {
  return new Date(ms).toLocaleTimeString("en-US", { timeZone: tz, hour: "numeric", minute: "2-digit" });
}

/** "Open until 8:00 PM", "Closed, opens 10:00 AM", "Closed, opens tomorrow 9:00 AM", or "Hours unknown". */
export function statusText(hours: WeekHours | null, tz: string | null, ms: number): string {
  const w = windowsForDay(hours, tz, ms);
  if (!w || !tz) return "Hours unknown";
  const now = w.find(([s, e]) => ms >= s && ms < e);
  if (now) {
    if (now[1] - ms >= 86400000) return "Open 24 hours";
    const sameDay = localParts(now[1], tz).d === localParts(ms, tz).d;
    return `Open until ${clockText(now[1], tz)}${sameDay || localParts(now[1], tz).minutes < 360 ? "" : " tomorrow"}`;
  }
  const next = w.find(([s]) => s > ms);
  if (!next) return "Closed today and tomorrow";
  const sameDay = localParts(next[0], tz).d === localParts(ms, tz).d;
  return `Closed, opens ${sameDay ? "" : "tomorrow "}${clockText(next[0], tz)}`;
}

/** "Mon 9:00 AM–8:00 PM" style lines for showing a store's week. */
export function weekText(hours: WeekHours | null): string[] {
  if (!hours) return [];
  const t = (min: number) => {
    const m = min % 1440;
    const h = Math.floor(m / 60);
    return `${((h + 11) % 12) + 1}:${String(m % 60).padStart(2, "0")} ${h < 12 ? "AM" : "PM"}`;
  };
  return DAYS.map((d) => {
    const list = hours[d];
    const label = d[0].toUpperCase() + d.slice(1);
    if (list === undefined) return `${label} unknown`;
    if (!list.length) return `${label} closed`;
    return `${label} ${list.map(([o, c]) => (c - o >= 1440 ? "24 hours" : `${t(o)}–${t(c)}`)).join(", ")}`;
  });
}
