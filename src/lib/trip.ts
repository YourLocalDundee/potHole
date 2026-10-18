// Shopping-list trip planning: which stores to visit, in what order, and when to leave.
// Pure logic. The API route supplies offers from the database and drive times from Valhalla.

import { windowsForDay, type WeekHours } from "./hours";

export interface Offer {
  storeId: number;
  price: number;
  pricePerG: number | null;
  menuItemId: string;
  tier: number;
  name: string;
  brand: string | null;
  weightG: number | null;
  label: string | null;
  itemUrl: string | null;
  fetchedAt: string;
}

export interface TripStore {
  id: number;
  name: string;
  city: string | null;
  lat: number;
  lon: number;
  hours: WeekHours | null;
  timezone: string | null;
}

export interface StoreSet {
  storeIds: number[];
  cost: number;
  missing: number[]; // list indexes nobody in the set sells
  picks: (Offer | null)[]; // cheapest offer for each list line within the set
}

/** Cheapest store sets of up to `maxStops` stores, best first. Every store in a set supplies something. */
export function cheapestSets(
  offersByLine: Offer[][], // for each list line, the cheapest offer at each store that has it
  maxStops: number,
  keep = 8,
  perLine = 12,
): StoreSet[] {
  // Candidate stores: the cheapest few for each line.
  const candidates = new Set<number>();
  for (const offers of offersByLine) {
    [...offers].sort((a, b) => a.price - b.price).slice(0, perLine).forEach((o) => candidates.add(o.storeId));
  }
  const ids = [...candidates];
  const best = offersByLine.map((offers) => new Map(offers.map((o) => [o.storeId, o])));

  // Only the best `keep` sets are kept as the walk goes (keeping every combination took 460 MB and 4.4 s for 120
  // candidate stores), and each set's picks build on its parent's instead of being worked out again.
  const better = (x: StoreSet, y: StoreSet) =>
    x.missing.length - y.missing.length || x.cost - y.cost || x.storeIds.length - y.storeIds.length;
  const top: StoreSet[] = [];
  const consider = (set: number[], picks: (Offer | null)[]) => {
    // Skip sets with a store that supplies nothing.
    if (set.some((id) => !picks.some((p) => p?.storeId === id))) return;
    const missing = picks.flatMap((p, i) => (p ? [] : [i]));
    const cost = picks.reduce((sum, p) => sum + (p?.price ?? 0), 0);
    const cand: StoreSet = { storeIds: set, cost, missing, picks };
    if (top.length >= keep && better(cand, top[top.length - 1]) >= 0) return;
    let i = top.length;
    while (i > 0 && better(cand, top[i - 1]) < 0) i--;
    top.splice(i, 0, cand);
    if (top.length > keep) top.pop();
  };
  const walk = (start: number, set: number[], picks: (Offer | null)[]) => {
    if (set.length) consider(set, picks);
    if (set.length === maxStops) return;
    for (let i = start; i < ids.length; i++) {
      const id = ids[i];
      const next = picks.map((p, line) => {
        const o = best[line].get(id);
        return o && (!p || o.price < p.price) ? o : p;
      });
      walk(i + 1, [...set, id], next);
    }
  };
  walk(0, [], best.map(() => null));
  return top;
}

function permutations<T>(xs: T[]): T[][] {
  if (xs.length <= 1) return [xs];
  return xs.flatMap((x, i) => permutations([...xs.slice(0, i), ...xs.slice(i + 1)]).map((p) => [x, ...p]));
}

type Interval = [number, number];

function intersect(a: Interval[], b: Interval[]): Interval[] {
  const out: Interval[] = [];
  for (const [s1, e1] of a) for (const [s2, e2] of b) {
    const s = Math.max(s1, s2), e = Math.min(e1, e2);
    if (s <= e) out.push([s, e]);
  }
  return out.sort((x, y) => x[0] - y[0]);
}

export interface PlannedStop {
  storeId: number;
  driveSec: number;
  driveMiles: number;
  arriveAt: number; // ms, when leaving at `leaveAt`
  doneAt: number;
  closesAt: number | null;
  hoursKnown: boolean;
}

export interface Plan {
  order: number[]; // store ids in visiting order
  driveSec: number;
  driveMiles: number;
  /** Leave any time in this window and every store is open the whole time you're there. */
  leaveWindow: { from: number; to: number } | null;
  leaveAt: number | null; // the time the schedule below assumes
  stops: PlannedStop[];
  problems: string[];
}

/**
 * Best visiting order for one store set, and the window of departure times that gets you
 * to every store while it's open with `dwellMin` minutes to shop before it closes.
 * No waiting outside a closed store: if one opens later, you leave later.
 * Looks at the day of `notBefore` and, if nothing fits, the next day.
 */
export function planRoute(
  storeIds: number[],
  stores: Map<number, TripStore>,
  // drive times in seconds / miles; index 0 is the start, then `points` order
  sec: (number | null)[][],
  miles: (number | null)[][],
  indexOf: Map<number, number>,
  dwellMin: number,
  notBefore: number,
): Plan {
  const dwell = dwellMin * 60000;
  let best: Plan | null = null;

  for (const order of permutations(storeIds)) {
    // Offsets from departure: arrival time at each stop, with no waiting.
    let t = 0, prev = 0, driveSec = 0, driveMiles = 0, reachable = true;
    const legs: { off: number; sec: number; miles: number }[] = [];
    for (const id of order) {
      const i = indexOf.get(id)!;
      const s = sec[prev][i], m = miles[prev][i];
      if (s === null || m === null) { reachable = false; break; }
      t += s * 1000;
      legs.push({ off: t, sec: s, miles: m });
      t += dwell;
      driveSec += s;
      driveMiles += m;
      prev = i;
    }
    if (!reachable) continue;

    // Departure times that work for every stop, on the first day that has any.
    let window: Interval | null = null;
    const problems: string[] = [];
    for (const dayOffset of [0, 1]) {
      const ref = notBefore + dayOffset * 86400000;
      let allowed: Interval[] = [[-Infinity, Infinity]];
      order.forEach((id, k) => {
        const st = stores.get(id)!;
        const w = windowsForDay(st.hours, st.timezone, ref);
        if (!w) return; // hours unknown: no limit from this store
        allowed = intersect(allowed, w.map(([s, e]) => [s - legs[k].off, e - dwell - legs[k].off] as Interval));
      });
      const fits = allowed
        .map(([s, e]) => [Math.max(s, notBefore), e] as Interval)
        .find(([s, e]) => s <= e);
      if (fits) { window = fits; break; }
    }
    if (!window) problems.push("No time today or tomorrow gets you to every store while it's open");

    const leaveAt = window ? window[0] : notBefore;
    const stops: PlannedStop[] = order.map((id, k) => {
      const st = stores.get(id)!;
      const arriveAt = leaveAt + legs[k].off;
      const w = windowsForDay(st.hours, st.timezone, arriveAt);
      const inWin = w?.find(([s, e]) => arriveAt >= s && arriveAt < e);
      return {
        storeId: id,
        driveSec: legs[k].sec,
        driveMiles: legs[k].miles,
        arriveAt,
        doneAt: arriveAt + dwell,
        closesAt: inWin ? inWin[1] : null,
        hoursKnown: w !== null,
      };
    });
    for (const s of stops) if (!s.hoursKnown) problems.push(`Hours unknown for ${stores.get(s.storeId)!.name}`);

    const plan: Plan = {
      order, driveSec, driveMiles,
      leaveWindow: window ? { from: window[0], to: window[1] } : null,
      leaveAt: window ? leaveAt : null,
      stops, problems,
    };
    const better = (a: Plan, b: Plan) => {
      if (!!a.leaveWindow !== !!b.leaveWindow) return !!a.leaveWindow;
      if (a.leaveWindow && b.leaveWindow && a.leaveWindow.from !== b.leaveWindow.from) {
        return a.leaveWindow.from < b.leaveWindow.from; // can go sooner
      }
      return a.driveSec < b.driveSec;
    };
    if (!best || better(plan, best)) best = plan;
  }
  if (!best) {
    return { order: storeIds, driveSec: 0, driveMiles: 0, leaveWindow: null, leaveAt: null, stops: [],
      problems: ["No road route found to one of these stores"] };
  }
  return best;
}
