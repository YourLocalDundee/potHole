// The TypeScript side of the purchase limits check (PLAN-REWRITE.md milestone 11, the limits part): the tables in
// src/lib/limits.ts and src/lib/programs.ts, `overLimit` on every limit with a spread of sizes and doses, and
// `cartWarnings` on carts put together at random (the same ones every run), for `cargo test -p trip` to match.
//   npx tsx scripts/parity-trip.ts
// Writes testdata/parity/trip.json.gz.
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { LIMITS, cartWarnings, medicalOnlyNote, overLimit, type LimitItem } from "../src/lib/limits";
import { PROGRAMS, PROGRAMS_AS_OF } from "../src/lib/programs";
import { STATES } from "../src/lib/states";

const TYPES = ["Flower", "Pre-rolls", "Infused Pre-rolls", "Concentrates", "Vape Pens", "Edibles", "Drinks", "Topicals", "Other"];
const WEIGHTS = [null, 0.5, 1, 3.5, 3.54, 5, 7, 8, 14, 15, 28, 28.35, 30, 56.7, 60, 85, 113, 120, 453.6, 500, 2100, 4000];
const DOSES = [null, 10, 100, 500, 750, 830, 1000, 1234.5, 3543, 5600, 6000, 0.0625];

const over: [number, string, number | null, number | null, string | null][] = [];
LIMITS.forEach((l, i) => {
  for (const t of TYPES) for (const w of WEIGHTS) for (const mg of DOSES) over.push([i, t, w, mg, overLimit(l, t, w, mg)]);
});

let seed = 20261024;
const rand = (n: number) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % n;
};
const pick = <T,>(xs: T[]) => xs[rand(xs.length)];
const CART_STATES = ["OK", "MO", "MI", "CA", "NJ", "ME", "MS", "AL", "RI", "IL", "TX", "", null];
const carts: [LimitItem[], string[]][] = [];
for (let c = 0; c < 4000; c++) {
  const items: LimitItem[] = [];
  const n = 1 + rand(8);
  for (let k = 0; k < n; k++) {
    const store = 1 + rand(3);
    items.push({
      storeId: store, storeName: `Store ${store}`, state: pick(CART_STATES), productType: pick([...TYPES, null, ""]),
      weightG: pick(WEIGHTS), thcMg: pick(DOSES), licenseType: pick(["medical", "recreational", null]),
    });
  }
  carts.push([items, cartWarnings(items)]);
}

const out = {
  limits: LIMITS,
  medicalOnly: Object.fromEntries(STATES.map((s) => [s.code, medicalOnlyNote(s.code)])),
  programs: PROGRAMS,
  programsAsOf: PROGRAMS_AS_OF,
  over,
  carts,
};
writeFileSync("testdata/parity/trip.json.gz", gzipSync(JSON.stringify(out)));
console.log(`${LIMITS.length} limits, ${over.length} sizes, ${carts.length} carts`);
