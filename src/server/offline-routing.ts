// Drive times on the phone with no internet (PLAN-NO-NODE.md "Phone backup" item 7; Joseph, 2026-10-18). Each
// downloaded area brings minime's drive times from every store, and from points about 3 miles apart, to every store
// (offline_drive). With no routing server reachable, a trip's times come from the nearest of those points; anything
// else is a straight-line guess. The phone turns this on (mobile/src/server/local.ts); minime never does.
import { pool } from "@/lib/db";
import { setOfflineRouting, type LatLon } from "@/lib/valhalla";

interface Node { lat: number; lon: number }
let cache: Promise<{ nodes: Node[]; stores: { id: number; lat: number; lon: number }[]; rows: Map<string, { sec: number; miles: number }> }> | null = null;

const miles = (a: LatLon, b: LatLon) => {
  const r = Math.PI / 180;
  const h = Math.sin(((b.lat - a.lat) * r) / 2) ** 2 +
    Math.cos(a.lat * r) * Math.cos(b.lat * r) * Math.sin(((b.lon - a.lon) * r) / 2) ** 2;
  return 7917.5 * Math.asin(Math.sqrt(h));
};
const key = (n: Node) => `${n.lat.toFixed(5)},${n.lon.toFixed(5)}`;

function load() {
  cache ??= (async () => {
    const { rows } = await pool.query<{ from_lat: number; from_lon: number; to_store: number; sec: number; miles: number }>(
      `SELECT from_lat, from_lon, to_store, sec, miles FROM offline_drive`);
    const { rows: stores } = await pool.query<{ id: number; lat: number; lon: number }>(
      `SELECT DISTINCT s.id, ST_Y(s.geom) AS lat, ST_X(s.geom) AS lon FROM stores s
         JOIN offline_drive d ON d.to_store = s.id`);
    const nodes = new Map<string, Node>();
    const map = new Map<string, { sec: number; miles: number }>();
    for (const r of rows) {
      const n = { lat: r.from_lat, lon: r.from_lon };
      nodes.set(key(n), n);
      map.set(`${key(n)}>${r.to_store}`, { sec: r.sec, miles: r.miles });
    }
    return { nodes: [...nodes.values()], stores, rows: map };
  })();
  return cache;
}

/** After an area is downloaded or removed. */
export const forgetOfflineRoutes = () => { cache = null; };

async function between(a: LatLon, b: LatLon): Promise<{ sec: number; miles: number }> {
  const c = await load();
  const straight = miles(a, b) * 1.35;
  const guess = { sec: Math.round((straight / 40) * 3600), miles: Math.round(straight * 10) / 10 };
  // The target is a downloaded store (within about 100 m).
  const to = c.stores.find((s) => miles(s, b) < 0.06);
  if (!to || !c.nodes.length) return guess;
  // From the nearest point with drive times, plus the short way to it.
  let best: Node | null = null, bestMi = Infinity;
  for (const n of c.nodes) {
    const d = miles(a, n);
    if (d < bestMi) { best = n; bestMi = d; }
  }
  const r = best && bestMi < 5 ? c.rows.get(`${key(best)}>${to.id}`) : null;
  if (!r) return guess;
  const extra = bestMi * 1.3;
  return { sec: Math.round(r.sec + (extra / 30) * 3600), miles: Math.round((r.miles + extra) * 10) / 10 };
}

/** The phone's start turns this on. */
export function enableOfflineRouting() {
  setOfflineRouting({ between });
}
