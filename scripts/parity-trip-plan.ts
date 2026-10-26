// The TypeScript side of the trip check (PLAN-REWRITE.md milestone 11): `cheapestSets` and `planRoute` in
// src/lib/trip.ts and `billFor` in src/lib/bill.ts on cases put together at random (the same ones every run), for
// `cargo test -p trip --test plan` to match. Hours, time zones and leaving times cover overnight hours, unknown days and
// the daylight-saving changes.
//   npx tsx scripts/parity-trip-plan.ts
// Writes testdata/parity/trip-plan.json.gz.
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { billFor, type TaxRate } from "../src/lib/bill";
import type { CartItem } from "../src/lib/cart";
import type { WeekHours } from "../src/lib/hours";
import { cheapestSets, planRoute, type Offer, type TripStore } from "../src/lib/trip";

let seed = 20261026;
const rand = (n: number) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % n;
};
const pick = <T,>(xs: T[]) => xs[rand(xs.length)];
const money = (max: number) => rand(max * 100) / 100;

// ---- cheapest store sets ----
const sets: unknown[] = [];
for (let c = 0; c < 600; c++) {
  const maxStops = 1 + rand(4);
  const nStores = 2 + rand(maxStops === 4 ? 20 : 40);
  const lines = 1 + rand(6);
  let key = 0;
  const offersByLine: Offer[][] = [];
  for (let l = 0; l < lines; l++) {
    const offers: Offer[] = [];
    for (let s = 1; s <= nStores; s++) {
      if (rand(3) === 0) continue;
      // Some prices repeat, so ties have to break the same way.
      const price = rand(5) === 0 ? 25 : 5 + money(80);
      offers.push({
        storeId: s, price, pricePerG: null, menuItemId: String(key++), tier: 0, name: "", brand: null, weightG: null,
        label: null, itemUrl: null, fetchedAt: "",
      });
    }
    offersByLine.push(offers);
  }
  const keep = pick([8, 8, 1, 3]);
  const perLine = pick([12, 12, 3]);
  const out = cheapestSets(offersByLine, maxStops, keep, perLine);
  sets.push({
    lines: offersByLine.map((os) => os.map((o) => [o.storeId, o.price, Number(o.menuItemId)])),
    maxStops, keep, perLine,
    out: out.map((s) => ({ storeIds: s.storeIds, cost: s.cost, missing: s.missing, picks: s.picks.map((p) => (p ? Number(p.menuItemId) : null)) })),
  });
}

// ---- visiting order and the leave window ----
const ZONES = ["America/Chicago", "America/New_York", "America/Denver", "America/Phoenix", "America/Los_Angeles", "US/Central", null];
const DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"] as const;

function hours(): WeekHours | null {
  if (rand(6) === 0) return null;
  const h: WeekHours = {};
  const style = rand(5);
  for (const d of DAYS) {
    if (rand(10) === 0) continue; // the source didn't say
    if (rand(8) === 0) { h[d] = []; continue; } // closed
    if (style === 0) { h[d] = [[0, 1440]]; continue; } // open all day
    const open = 360 + rand(8) * 60 + pick([0, 30]);
    // Past midnight sometimes (a close over 1440), and now and then a split day.
    const close = style === 1 ? 1440 + rand(4) * 60 : open + 240 + rand(10) * 60;
    h[d] = rand(7) === 0 ? [[open, open + 120], [open + 180, close]] : [[open, close]];
  }
  return h;
}

// Leaving times through 2026, more of them around the daylight-saving changes (March 8 and November 1).
const T0 = Date.UTC(2026, 0, 1);
function leaveAfter(): number {
  const near = pick([null, Date.UTC(2026, 2, 8, 6), Date.UTC(2026, 10, 1, 5)]);
  return near !== null ? near + (rand(96) - 48) * 1800000 : T0 + rand(365 * 48) * 1800000;
}

const plans: unknown[] = [];
for (let c = 0; c < 3000; c++) {
  const n = 1 + rand(5);
  const ids = Array.from({ length: n }, (_, i) => 100 + i * 7 + rand(5));
  const stores = new Map<number, TripStore>();
  const storeList: unknown[] = [];
  for (const id of ids) {
    const st: TripStore = { id, name: `Store ${id}`, city: null, lat: 0, lon: 0, hours: hours(), timezone: pick(ZONES) };
    stores.set(id, st);
    storeList.push({ id, name: st.name, hours: st.hours, timezone: st.timezone });
  }
  const sec: (number | null)[][] = [];
  const miles: (number | null)[][] = [];
  for (let a = 0; a <= n; a++) {
    const rs: (number | null)[] = [], rm: (number | null)[] = [];
    for (let b = 0; b <= n; b++) {
      if (a === b) { rs.push(0); rm.push(0); continue; }
      if (rand(40) === 0) { rs.push(null); rm.push(null); continue; }
      rs.push(rand(5400) + rand(100) / 10);
      rm.push(rand(900) / 10 + 0.123);
    }
    sec.push(rs);
    miles.push(rm);
  }
  const indexOf = new Map(ids.map((id, i) => [id, i + 1]));
  const dwell = pick([5, 15, 15, 30, 60]);
  const notBefore = leaveAfter();
  const p = planRoute(ids, stores, sec, miles, indexOf, dwell, notBefore);
  plans.push({
    ids, stores: storeList, sec, miles, dwell, notBefore,
    out: {
      ...p,
      // JSON has no Infinity: no upper limit is null, as the trip routes send it.
      leaveWindow: p.leaveWindow ? { from: p.leaveWindow.from, to: Number.isFinite(p.leaveWindow.to) ? p.leaveWindow.to : null } : null,
    },
  });
}

// ---- the bill ----
const bills: unknown[] = [];
for (let c = 0; c < 3000; c++) {
  const nStores = 1 + rand(4);
  const cart: CartItem[] = [];
  for (let k = 0, n = 1 + rand(9); k < n; k++) {
    const storeId = 1 + rand(nStores);
    const price = money(120);
    cart.push({
      key: `${k}:0`, menuItemId: k, tier: 0, storeId, storeName: `Store ${storeId}`, city: pick(["Tulsa", null]),
      lat: 0, lon: 0, name: "x", brand: null, size: null, price, itemUrl: null, addedAt: "",
      licenseType: pick(["medical", "recreational", null, undefined]),
      originalPrice: pick([null, undefined, price + money(20), price, price - 1]),
      taxRate: pick([null, undefined, 7.5, 11.55, 0]),
      taxIncluded: pick([undefined, false, false, true]),
      typicalPrice: pick([null, undefined, price + money(30) - 10]),
    });
  }
  const rates = new Map<number, TaxRate>();
  for (let s = 1; s <= nStores; s++) {
    if (rand(5) === 0) continue;
    const known = rand(4) !== 0;
    const all = known ? pick([4.5, 8.517, 11, 0]) : 0;
    rates.set(s, { all, medical: all + pick([0, 0, 2]), recreational: all + pick([0, 7, 10]), included: rand(6) === 0, known });
  }
  const paid: Record<string, number> = {};
  for (let s = 1; s <= nStores; s++) if (rand(3) !== 0) paid[String(s)] = money(400);
  bills.push({ cart, rates: [...rates], paid, out: billFor(cart, rates, paid) });
}

writeFileSync("testdata/parity/trip-plan.json.gz", gzipSync(JSON.stringify({ sets, plans, bills })));
console.log(`${sets.length} store set lists, ${plans.length} plans, ${bills.length} bills`);
