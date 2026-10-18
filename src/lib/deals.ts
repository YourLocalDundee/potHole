// Deals: what kind a deal is, who it's for, which weekdays it runs, and reading deal lines
// out of a store's own announcement text.

export type DealKind = "bogo" | "bundle" | "pct_off" | "dollar_off" | "loyalty" | "sale";
export const ELIGIBILITY = ["veteran", "senior", "first_time", "industry", "student", "medical"] as const;
export type Eligibility = (typeof ELIGIBILITY)[number];

export const ELIGIBILITY_LABELS: Record<Eligibility, string> = {
  veteran: "Veterans and military", senior: "Seniors", first_time: "First-time patients",
  industry: "Industry workers", student: "Students", medical: "Medical card holders",
};

export interface DealInfo {
  title: string;
  kind: DealKind | null;
  pct: number | null;
  amount: number | null;
  eligibility: Eligibility[];
  weekdays: number[]; // 0 = Sunday
  endsAt: string | null; // ISO date
}

// Day names, full or short. Short ones count only in a range or list of days ("Mon-Fri", "Sat/Sun",
// "Mon, Wed & Fri") or before a colon ("Fri: ..."), so "Sun-grown" and "sat" in a sentence don't.
const DAY = String.raw`(sun(?:day)?|mon(?:day)?|tue(?:s(?:day)?)?|wed(?:s|nesday)?|thu(?:r(?:s(?:day)?)?)?|fri(?:day)?|sat(?:urday)?)s?`;
const dayNumber = (w: string) => ["sun", "mon", "tue", "wed", "thu", "fri", "sat"].indexOf(w.toLowerCase().slice(0, 3));
const DAY_RANGE = new RegExp(String.raw`\b${DAY}\s*(?:-|–|—|thru|through|to)\s*${DAY}\b`, "gi");
const DAY_LIST = new RegExp(String.raw`\b${DAY}(?:\s*(?:/|&|\+|,|\band\b)\s*${DAY}\b)+`, "gi");
const DAY_ONE = new RegExp(String.raw`\b${DAY}\b`, "gi");
const DAY_FULL = /\b(sunday|monday|tuesday|wednesday|thursday|friday|saturday)s?\b/gi;
const DAY_COLON = new RegExp(String.raw`\b${DAY}\s*:`, "gi");

/** The weekdays a deal line names (0 = Sunday). */
function weekdaysIn(text: string): number[] {
  const days = new Set<number>();
  for (const m of text.matchAll(DAY_RANGE)) {
    // "Fri-Sun" wraps past Saturday.
    for (let d = dayNumber(m[1]), end = dayNumber(m[2]), k = 0; k < 7; d = (d + 1) % 7, k++) {
      days.add(d);
      if (d === end) break;
    }
  }
  for (const m of text.matchAll(DAY_LIST)) for (const w of m[0].matchAll(DAY_ONE)) days.add(dayNumber(w[1]));
  for (const m of text.matchAll(DAY_FULL)) days.add(dayNumber(m[1]));
  for (const m of text.matchAll(DAY_COLON)) days.add(dayNumber(m[1]));
  return [...days];
}
// Alliterative day names stores use: "Munchie Monday", "Wax Wednesday", "Flower Friday", ...
const DAY_NICKNAMES: [RegExp, number][] = [
  [/\b(?:munchie|motivation|mmj|marley)\s+monday/i, 1], [/\b(?:toke|terp|tasty)\s+tuesday/i, 2],
  [/\b(?:wax|wellness|weed)\s+wednesday/i, 3], [/\bthirsty\s+thursday/i, 4], [/\b(?:flower|fire|freaky)\s+friday/i, 5],
  [/\b(?:shatter|sativa|stoner)\s+saturday/i, 6], [/\b(?:sunday\s+funday|sativa\s+sunday)/i, 0],
];

const ELIGIBILITY_RULES: [Eligibility, RegExp][] = [
  ["veteran", /\b(?:veterans?|vets?|military|active\s+duty)\b/i],
  ["senior", /\b(?:seniors?|elders?|65\s*\+|60\s*\+|aarp)\b/i],
  ["first_time", /\b(?:first[\s-]*time|1st[\s-]*time|new\s+patients?|new\s+customers?)\b/i],
  ["industry", /\b(?:industry|budtenders?)\b/i],
  ["student", /\b(?:students?|college)\b/i],
];

const MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/** An end date the text states: "ends 10/31", "through Oct 31", "until 11/5/2026". */
export function endDate(text: string, now = new Date()): string | null {
  const year = now.getFullYear();
  const make = (m: number, d: number, y?: number) => {
    const full = y ? (y < 100 ? 2000 + y : y) : year;
    let dt = new Date(Date.UTC(full, m - 1, d, 23, 59));
    if (!y && dt.getTime() < now.getTime() - 60 * 86400000) dt = new Date(Date.UTC(full + 1, m - 1, d, 23, 59));
    return Number.isNaN(dt.getTime()) ? null : dt.toISOString();
  };
  const lead = String.raw`\b(?:ends?|ending|thru|through|until|till|expires?|valid\s+(?:thru|through|until))\s+`;
  const num = text.match(new RegExp(`${lead}(\\d{1,2})/(\\d{1,2})(?:/(\\d{2,4}))?`, "i"));
  if (num) return make(+num[1], +num[2], num[3] ? +num[3] : undefined);
  const named = text.match(new RegExp(`${lead}(${MONTHS.join("|")})[a-z]*\\.?\\s+(\\d{1,2})(?:,?\\s+(\\d{4}))?`, "i"));
  if (named) return make(MONTHS.indexOf(named[1].toLowerCase().slice(0, 3)) + 1, +named[2], named[3] ? +named[3] : undefined);
  return null;
}

/** Kind, size, audience and days of one deal line. */
export function classifyDeal(title: string, discountLabel: string | null = null, sourceKind: string | null = null): DealInfo {
  const text = `${title} ${discountLabel ?? ""}`;
  const pct = text.match(/(\d{1,2}(?:\.\d+)?)\s*%\s*off/i) ?? text.match(/(\d{1,2})\s*percent\s*off/i) ?? text.match(/-(\d{1,2})%/);
  const dollar = text.match(/\$\s*(\d+(?:\.\d{1,2})?)\s*off/i);
  let kind: DealKind | null = null;
  if (/\b(?:bogo|buy\s+(?:one|1|\d+)\s*,?\s*get\s+(?:one|1|\d+)|b\d+g\d+|2\s*for\s*1)\b/i.test(text)) kind = "bogo";
  // "5/$27", "2 for $45", "3g for $25", "28g/$150", "10 for 100", "mix and match".
  else if (/\b(?:\d+(?:\.\d+)?\s*(?:g|grams?|oz|ct|pk|pack)?\s*(?:\/|for)\s*\$\s*\d+|\d+\s*for\s*\d+|bundle|mix\s*(?:and|&|n)\s*match)\b/i.test(text) || sourceKind === "bundle") kind = "bundle";
  else if (pct) kind = "pct_off";
  else if (dollar) kind = "dollar_off";
  else if (/\b(?:loyalty|points|rewards?|punch\s*card)\b/i.test(text)) kind = "loyalty";
  else if (sourceKind === "sale" || /\b(?:sale|deal|special|discount)\b/i.test(text)) kind = "sale";

  const weekdays = new Set<number>();
  for (const [re, d] of DAY_NICKNAMES) if (re.test(text)) weekdays.add(d);
  if (/\b(?:every\s*day|daily)\b/i.test(text)) {
    // Daily deals aren't tied to a day.
  } else if (/\bweekends?\b/i.test(text)) {
    weekdays.add(0);
    weekdays.add(6);
  }
  for (const d of weekdaysIn(text)) weekdays.add(d);

  return {
    title: title.trim(),
    kind,
    pct: pct ? Number(pct[1]) : null,
    amount: dollar ? Number(dollar[1]) : null,
    eligibility: ELIGIBILITY_RULES.filter(([, re]) => re.test(text)).map(([e]) => e),
    weekdays: [...weekdays].sort(),
    endsAt: endDate(text),
  };
}

// Lines that say deals exist without giving one ("Check out our deals!", "Sign up for our loyalty program").
const PROMO_ONLY = /\b(?:sign\s+up|join|follow|check\s+out|ask\s+(?:about|your)|claim\s+the\s+deal|before\s+you\s+head|download|text\s+\w+\s+to|see\s+(?:store|budtender)|stop\s+(?:by|in))\b/i;
const GENERIC_ONLY = /^[^\d%$]*\b(?:deals?|specials?|discounts?|sale|loyalty|points|rewards?)\b[^\d%$]*$/i;

const DEAL_WORDS = /(\d+\s*%|\$\s*\d+\s*off|\bbogo\b|\bbuy\s+\w+\s*,?\s*get\b|\bfor\s*\$\s*\d+|\d+\s*\/\s*\$\s*\d+|\bdeals?\b|\bspecials?\b|\bdiscounts?\b|\bsale\b|\bloyalty\b|\bpoints\b|\bhappy\s+hour\b)/i;

/**
 * Deal lines from a store's own text (announcement, description, first-time note). HTML is
 * stripped and the text is split into lines and sentences; a line is a deal when it has a
 * price, percent or deal word in it.
 */
export function dealsFromText(text: string): DealInfo[] {
  const plain = text
    .replace(/<\s*(?:br|\/p|\/li|\/div|\/h\d)\s*\/?>/gi, "\n")
    .replace(/<[^>]+>/g, " ")
    .replace(/&nbsp;/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&quot;/g, '"');
  const lines = plain
    .split(/\n|(?<=[.!?])\s+(?=[A-Z])|\s+[•·]\s+/)
    .map((l) => l.replace(/\s+/g, " ").replace(/^[-*•\s]+/, "").trim())
    .filter((l) => l.length >= 6 && l.length <= 200);
  const seen = new Set<string>();
  const out: DealInfo[] = [];
  for (const line of lines) {
    if (!DEAL_WORDS.test(line)) continue;
    // Tax notes aren't deals ("all prices include tax").
    if (/\b(?:tax(?:es)?\s+included|includ(?:es|ing)\s+tax|out[\s-]the[\s-]door|otd)\b/i.test(line) && !/\d+\s*%\s*off|\$\s*\d+\s*off/i.test(line)) continue;
    // No number, no audience, nothing but a deal word or a call to action: not a deal.
    const info = classifyDeal(line);
    if (!/\d/.test(line) && !info.eligibility.length && info.kind !== "bogo" && (PROMO_ONLY.test(line) || GENERIC_ONLY.test(line))) continue;
    const key = line.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(info);
  }
  return out.slice(0, 20);
}

export const DEAL_KIND_LABELS: Record<DealKind, string> = {
  bogo: "BOGO", bundle: "Bundle", pct_off: "% off", dollar_off: "$ off", loyalty: "Loyalty", sale: "Sale",
};

export const WEEKDAY_NAMES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/**
 * "Ends today", "Ends tomorrow", "Ends in 3 days" for a deal ending within 3 days (FEATURES.md "Ending soon"). Weedmaps'
 * feed deals always end at the end of the day (each refresh renews them), so they never get it.
 */
export function endingSoon(d: { endsAt: string | null; source: string }, now = Date.now()): string | null {
  if (!d.endsAt || d.source === "weedmaps") return null;
  const ms = Date.parse(d.endsAt) - now;
  if (!(ms > 0) || ms > 3 * 86400000) return null;
  const days = Math.floor(ms / 86400000);
  return days === 0 ? "Ends today" : days === 1 ? "Ends tomorrow" : `Ends in ${days} days`;
}
