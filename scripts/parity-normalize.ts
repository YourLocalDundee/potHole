// Writes the expected outputs the Rust `normalize` crate is checked against (PLAN-REWRITE.md milestone 3): today's
// TypeScript functions run on real inputs from minime (testdata/parity/inputs.json.gz) and a few made-up edge cases.
//   npx tsx scripts/parity-normalize.ts
// Reads testdata/parity/inputs.json.gz and the HTTP cache (.cache/http, for Weedmaps' business_hours), writes
// testdata/parity/normalize.json.gz.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { gunzipSync, gzipSync } from "node:zlib";
import {
  coreName, isInfused, normalizeAddress, parseQuantity, phoneDigits, pricePer100mg, pricePerGram, productForm, round,
  similarity, streetNumber, weightFromName, weightsConflict,
} from "../src/lib/normalize";
import { BrandFinder, packSize, packTier, productKey, splitName, strainFromName } from "../src/lib/products";
import { classifyDeal, dealsFromText, endDate, endingSoon } from "../src/lib/deals";
import {
  canonicalZone, fromDutchie, fromJane, fromLeafly, fromWeedmaps, isOpenAt, localParts, parseClock, statusText,
  weekText, windowsForDay, type WeekHours,
} from "../src/lib/hours";

/* eslint-disable @typescript-eslint/no-explicit-any */
const dir = "testdata/parity";
const input = JSON.parse(gunzipSync(readFileSync(`${dir}/inputs.json.gz`)).toString("utf8"));
const now = Date.now();
const nowIso = new Date(now).toISOString();

const finder = new BrandFinder(input.brands);

const items = input.items.map((it: any) => {
  const keyBrand = it.brand ?? finder.find(it.name) ?? null;
  const pack = packSize(it.name);
  const tier = (price: number) => [{ price, weightG: pack?.pieceG ?? 1, weightSource: "size option" }];
  return {
    in: it,
    weightFromName: weightFromName(it.name),
    packSize: pack,
    packTierCheap: packTier(tier(1), pack),
    packTierDear: packTier(tier(40), pack),
    strainFromName: strainFromName(it.name),
    brandFound: finder.find(it.name),
    splitName: splitName(it.name, keyBrand, it.productType),
    productKey: productKey(it.name, keyBrand, it.productType ?? "Other", it.thcMg),
    productForm: productForm(it.productType ?? "Other", it.subtype, it.name),
    isInfused: isInfused(it.productType ?? "Other", it.subtype, it.name),
  };
});

const stores = input.stores.map((s: any) => ({
  in: s,
  normalizeAddress: normalizeAddress(s.address),
  streetNumber: streetNumber(s.address),
  phoneDigits: phoneDigits(s.phone),
  coreName: coreName(s.name ?? "", s.city),
  similarity: similarity(coreName(s.name ?? "", s.city), coreName(s.other ?? "", s.city)),
}));

const deals = input.deals.map((d: any) => ({ in: d, out: classifyDeal(d.title, d.discountLabel, d.kind) }));
const storeTexts = input.storeTexts.map((t: string) => ({ in: t, out: dealsFromText(t) }));

const quantities = ["1/8", "2.5", " 3 ", "0", "-1", "1/0", "abc", "", "1 / 4", "28", ".5", "1e3", "7g", null];
const numbers = [
  [29.99, 3.5, "Flower"], [10, 0, "Flower"], [0, 1, "Vape Pens"], [15, 100, "Edibles"], [25, 3.5, "Edibles"],
  [12.345, 1, "Concentrates"], [5, 0.3333, "Pre-rolls"], [100, 28, "Gear"], [1.005, 1, "Flower"],
].map(([p, g, t]) => ({
  in: [p, g, t], perGram: pricePerGram(p as number, g as number, t as string),
  per100mg: pricePer100mg(p as number, g as number, t as string),
}));
const rounds = [1.005, 2.675, -1.5, 0.1 + 0.2, 123.456789, 1e21, Number.NaN].map((n) => ({
  in: n, r2: round(n), r3: round(n, 3), r0: round(n, 0),
}));
const conflicts = [[1, 1.2], [1, 1.25], [3.5, 28], [0.5, 0.6], [7, 7]].map(([a, b]) => ({ in: [a, b], out: weightsConflict(a, b) }));

const endTexts = [
  "Ends 10/31", "through Oct 31", "until 11/5/2026", "valid thru 1/2/27", "expires Dec. 25", "ends 2/30",
  "till Jan 5, 2027", "20% off flower ending 9/1", "nothing here", "until 13/45",
];
const endDates = endTexts.flatMap((t) => [now, Date.UTC(2026, 11, 20)].map((n) => ({ in: [t, n], out: endDate(t, new Date(n)) })));

const ending = [
  { endsAt: new Date(now + 3600e3).toISOString(), source: "dutchie" },
  { endsAt: new Date(now + 30 * 3600e3).toISOString(), source: "leafly" },
  { endsAt: new Date(now + 60 * 3600e3).toISOString(), source: "jane" },
  { endsAt: new Date(now + 80 * 3600e3).toISOString(), source: "jane" },
  { endsAt: new Date(now - 3600e3).toISOString(), source: "jane" },
  { endsAt: new Date(now + 3600e3).toISOString(), source: "weedmaps" },
  { endsAt: null, source: "dutchie" },
].map((d) => ({ in: [d, now], out: endingSoon(d, now) }));

const clocks = ["9:00am", "12:00pm", "12:00am", "19:00", "7", "7pm", " 10:30 PM ", "24:00", "25:00", "9:60", "noon", 5, null]
  .map((c) => ({ in: c, out: parseClock(c) }));

// Weedmaps' business_hours aren't kept in Postgres (raw holds the listing, not its detail); the HTTP cache has some.
function findAll(x: any, key: string, out: any[]) {
  if (!x || typeof x !== "object") return;
  if (key in x) out.push(x[key]);
  for (const v of Object.values(x)) findAll(v, key, out);
}
const wmHours: any[] = [];
for (const f of readdirSync(".cache/http")) {
  try {
    const text = gunzipSync(readFileSync(`.cache/http/${f}`)).toString("utf8");
    if (!text.includes("business_hours")) continue;
    findAll(JSON.parse(text.slice(text.indexOf("{"))), "business_hours", wmHours);
  } catch { /* not JSON */ }
}

const hours = {
  dutchie: input.dutchieHours.map((h: any) => ({ in: h, out: fromDutchie(h) })),
  jane: input.janeHours.map((h: any) => ({ in: h, out: fromJane(h) })),
  leafly: input.leaflyHours.map((h: any) => ({ in: h, out: fromLeafly(h.schedules, h.is24) })),
  weedmaps: wmHours.slice(0, 600).map((h: any) => ({ in: h, out: fromWeedmaps(h) })),
};

// Instants: now, each hour of one day, and around the end of daylight saving (2026-11-01, 2 AM local).
const instants = [now, ...Array.from({ length: 24 }, (_, h) => Date.UTC(2026, 9, 21, h, 17)),
  Date.UTC(2026, 10, 1, 5, 30), Date.UTC(2026, 10, 1, 6, 30), Date.UTC(2026, 10, 1, 7, 30), Date.UTC(2026, 10, 1, 9, 0),
  Date.UTC(2026, 2, 8, 8, 30), Date.UTC(2026, 2, 8, 9, 30), Date.UTC(2026, 11, 31, 23, 59, 30)];
const zones: string[] = [...input.timezones, "US/Eastern", "US/Arizona", null];
const local = zones.filter(Boolean).flatMap((tz) => instants.map((ms) => ({
  in: [ms, canonicalZone(tz)], out: localParts(ms, canonicalZone(tz)!),
})));
const canonical = zones.map((tz) => ({ in: tz, out: canonicalZone(tz) }));
const open = input.storeHours.flatMap((s: any, i: number) => instants.filter((_, k) => (k + i) % 6 === 0).map((ms) => {
  const tz = canonicalZone(s.tz);
  return {
    in: [s.hours, tz, ms],
    windows: windowsForDay(s.hours as WeekHours, tz, ms),
    isOpen: isOpenAt(s.hours as WeekHours, tz, ms),
    status: statusText(s.hours as WeekHours, tz, ms),
  };
}));
const weeks = input.storeHours.map((s: any) => ({ in: s.hours, out: weekText(s.hours) }));

const out = {
  generated: nowIso, now,
  items, stores, deals, storeTexts, quantities: quantities.map((q) => ({ in: q, out: parseQuantity(q) })), numbers,
  rounds, conflicts, endDates, ending, clocks, hours, local, canonical, open, weeks,
};
writeFileSync(`${dir}/normalize.json.gz`, gzipSync(JSON.stringify(out)));
console.log(`${items.length} items, ${stores.length} stores, ${deals.length} deals, ${storeTexts.length} store texts, ` +
  `hours ${Object.entries(hours).map(([k, v]) => `${k} ${v.length}`).join(", ")}, ${local.length} local times, ` +
  `${open.length} open checks`);
