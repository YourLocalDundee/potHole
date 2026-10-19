// Drive times and routes from a Valhalla server: the one in VALHALLA_URL (minime's own, or the local one in
// docker-compose.yml), with the public FOSSGIS server as the backup when that one can't be reached
// (VALHALLA_FALLBACK_URL; set it empty to turn the backup off). The phone app uses the public server on its own.
import { outFetch } from "./net";

const PUBLIC = "https://valhalla1.openstreetmap.de";
const clean = (u: string) => u.replace(/\/$/, "");
const BASE = clean(process.env.VALHALLA_URL ?? "http://localhost:8002");
const FALLBACK = clean(process.env.VALHALLA_FALLBACK_URL ?? PUBLIC);
const SERVERS = [BASE, ...(FALLBACK && FALLBACK !== BASE ? [FALLBACK] : [])];
const LOCAL = /^https?:\/\/(localhost|127\.0\.0\.1)[:/]/.test(`${BASE}/`);

// Answers that mean "this server's map doesn't cover these places" (the Windows app's map is one state): the
// backup gets a try, and the main server isn't treated as down.
const NOT_ON_MAP = /unconnected regions|no suitable edges|no data found/i;

// After the main server fails, the backup is used for this long before the main one is tried again.
const RETRY_MAIN_AFTER_MS = 60000;
const TIMEOUT_MS = 30000;
let mainDownUntil = 0;

export interface LatLon { lat: number; lon: number }

// ---- No routing server at all (the phone offline; PLAN-NO-NODE.md "Phone backup" item 7) ----

/** Drive time between two points without a routing server: the phone's downloaded areas' drive times. */
export interface OfflineRouting {
  between(a: LatLon, b: LatLon): Promise<{ sec: number; miles: number }>;
}
let offline: OfflineRouting | null = null;
/** The phone sets this (src/server/offline-routing.ts); minime doesn't, so its errors stay errors. */
export const setOfflineRouting = (o: OfflineRouting | null) => { offline = o; };
const noServer = (e: unknown) => /Can't reach the routing server/.test((e as Error).message ?? "");

/** Every pair, from the offline drive times. */
async function offlineMatrix(points: LatLon[]) {
  const sec: (number | null)[][] = [], miles: (number | null)[][] = [];
  for (const a of points) {
    const rs: (number | null)[] = [], rm: (number | null)[] = [];
    for (const b of points) {
      if (a === b) { rs.push(0); rm.push(0); continue; }
      const r = await offline!.between(a, b);
      rs.push(r.sec);
      rm.push(r.miles);
    }
    sec.push(rs);
    miles.push(rm);
  }
  return { sec, miles };
}

async function postTo<T>(server: string, path: string, body: unknown): Promise<{ res: Response; data: T | null }> {
  const res = await outFetch(`${server}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "user-agent": "potHole/0.1 (personal price comparison)" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  return { res, data: await res.json().catch(() => null) as T | null };
}

/**
 * One call, to the main server and then the backup. A server that can't be reached, times out or answers
 * with a server error is skipped; an answer like "no route found" is final.
 */
async function post<T>(path: string, body: unknown): Promise<T> {
  const order = Date.now() < mainDownUntil && SERVERS.length > 1 ? [...SERVERS.slice(1), BASE] : SERVERS;
  let why = "";
  for (const [i, server] of order.entries()) {
    try {
      const { res, data } = await postTo<T & { error?: string }>(server, path, body);
      if (res.status >= 500) throw new Error(`answered ${res.status}`);
      if (server === BASE) mainDownUntil = 0;
      if (!res.ok) {
        const error = new Error(`Routing server: ${data?.error ?? res.status}`);
        if (NOT_ON_MAP.test(data?.error ?? "") && i < order.length - 1) { why = error.message; continue; }
        throw Object.assign(error, { final: true });
      }
      return data as T;
    } catch (e) {
      if ((e as { final?: boolean }).final) throw e;
      if (server === BASE) {
        mainDownUntil = Date.now() + RETRY_MAIN_AFTER_MS;
        if (SERVERS.length > 1) console.warn(`Routing server ${BASE} failed (${(e as Error).message}); using ${FALLBACK}`);
      }
      why = (e as Error).message;
    }
  }
  throw new Error(`Can't reach the routing server at ${SERVERS.join(" or ")} (${why}).${
    LOCAL && SERVERS.length === 1 ? " Is the valhalla container running?" : ""}`);
}

/**
 * Drive time (seconds) and distance (miles) between every pair of points.
 * null where no road route was found.
 */
export async function matrix(points: LatLon[]): Promise<{ sec: (number | null)[][]; miles: (number | null)[][] }> {
  const locs = points.map((p) => ({ lat: p.lat, lon: p.lon }));
  let d: { sources_to_targets: { time: number | null; distance: number | null }[][] };
  try {
    d = await post("/sources_to_targets", { sources: locs, targets: locs, costing: "auto", units: "miles" });
  } catch (e) {
    if (offline && noServer(e)) return offlineMatrix(points);
    throw e;
  }
  return {
    sec: d.sources_to_targets.map((row) => row.map((c) => c.time)),
    miles: d.sources_to_targets.map((row) => row.map((c) => c.distance)),
  };
}

/**
 * Drive minutes from one point to each target (null where no road route was found).
 * Targets go in batches so the request stays under Valhalla's matrix size limit.
 */
/**
 * Drive time (seconds) and distance (miles) from each source to each target, in pieces that stay under the server's
 * matrix limit (minime's offline-area export).
 */
export async function between(sources: LatLon[], targets: LatLon[]): Promise<{ sec: (number | null)[][]; miles: (number | null)[][] }> {
  const sec: (number | null)[][] = [], miles: (number | null)[][] = [];
  const per = Math.max(1, Math.floor(2000 / Math.max(1, targets.length)));
  for (let i = 0; i < sources.length; i += per) {
    const d = await post<{ sources_to_targets: { time: number | null; distance: number | null }[][] }>("/sources_to_targets", {
      sources: sources.slice(i, i + per).map((p) => ({ lat: p.lat, lon: p.lon })),
      targets: targets.map((p) => ({ lat: p.lat, lon: p.lon })), costing: "auto", units: "miles",
    });
    for (const row of d.sources_to_targets) {
      sec.push(row.map((c) => c.time));
      miles.push(row.map((c) => c.distance));
    }
  }
  return { sec, miles };
}

export async function driveMinutesFrom(from: LatLon, targets: LatLon[]): Promise<(number | null)[]> {
  try {
    return await driveMinutesOnline(from, targets);
  } catch (e) {
    if (!offline || !noServer(e)) throw e;
    const out: (number | null)[] = [];
    for (const t of targets) out.push(Math.round((await offline.between(from, t)).sec / 6) / 10);
    return out;
  }
}

async function driveMinutesOnline(from: LatLon, targets: LatLon[]): Promise<(number | null)[]> {
  const out: (number | null)[] = [];
  for (let i = 0; i < targets.length; i += 400) {
    const batch = targets.slice(i, i + 400);
    const d = await post<{ sources_to_targets: { time: number | null }[][] }>("/sources_to_targets", {
      sources: [{ lat: from.lat, lon: from.lon }],
      targets: batch.map((p) => ({ lat: p.lat, lon: p.lon })),
      costing: "auto",
    });
    out.push(...d.sources_to_targets[0].map((c) => (c.time === null ? null : Math.round(c.time / 6) / 10)));
  }
  return out;
}

/** The area reachable within `minutes` of driving from a point, as (Multi)Polygon geometries. */
export async function isochrone(from: LatLon, minutes: number): Promise<GeoJSON.Geometry[]> {
  let d: GeoJSON.FeatureCollection;
  try {
    d = await isochroneOnline(from, minutes);
  } catch (e) {
    if (!offline || !noServer(e)) throw e;
    // Offline: a circle as far as about 30 mph gets in that time (a rough stand-in for the road network).
    const r = (minutes / 60) * 30 * 1609.344;
    const ring: [number, number][] = Array.from({ length: 33 }, (_, i) => {
      const a = (i / 32) * 2 * Math.PI;
      return [from.lon + (r * Math.sin(a)) / (111320 * Math.cos((from.lat * Math.PI) / 180)), from.lat + (r * Math.cos(a)) / 110540];
    });
    return [{ type: "Polygon", coordinates: [ring] }];
  }
  return d.features.map((f) => f.geometry).filter((g) => g.type === "Polygon" || g.type === "MultiPolygon");
}

function isochroneOnline(from: LatLon, minutes: number): Promise<GeoJSON.FeatureCollection> {
  return post<GeoJSON.FeatureCollection>("/isochrone", {
    locations: [{ lat: from.lat, lon: from.lon }],
    costing: "auto",
    contours: [{ time: Math.min(minutes, 120) }],
    polygons: true,
    denoise: 0.5,
    generalize: 150,
  });
}

/** Decodes Valhalla's 6-digit encoded polyline into [lon, lat] pairs. */
export function decodePolyline6(s: string): [number, number][] {
  const out: [number, number][] = [];
  let i = 0, lat = 0, lon = 0;
  const next = () => {
    let shift = 0, result = 0, b: number;
    do {
      b = s.charCodeAt(i++) - 63;
      result |= (b & 0x1f) << shift;
      shift += 5;
    } while (b >= 0x20);
    return result & 1 ? ~(result >> 1) : result >> 1;
  };
  while (i < s.length) {
    lat += next();
    lon += next();
    out.push([lon / 1e6, lat / 1e6]);
  }
  return out;
}

/** The driving route through the points in order, as a line plus per-leg time and miles. */
export async function route(points: LatLon[]): Promise<{
  line: GeoJSON.LineString;
  legs: { sec: number; miles: number }[];
}> {
  let d: { trip: { legs: { shape: string; summary: { time: number; length: number } }[] } };
  try {
    d = await post("/route", { locations: points.map((p) => ({ lat: p.lat, lon: p.lon, type: "break" })), costing: "auto", units: "miles" });
  } catch (e) {
    if (!offline || !noServer(e)) throw e;
    // Offline: straight lines between the stops (the maps app draws the real road when navigating), with the
    // downloaded drive times.
    const legs: { sec: number; miles: number }[] = [];
    for (let i = 1; i < points.length; i++) legs.push(await offline.between(points[i - 1], points[i]));
    return { line: { type: "LineString", coordinates: points.map((p) => [p.lon, p.lat]) }, legs };
  }
  const coords: [number, number][] = [];
  for (const leg of d.trip.legs) coords.push(...decodePolyline6(leg.shape));
  return {
    line: { type: "LineString", coordinates: coords },
    legs: d.trip.legs.map((l) => ({ sec: l.summary.time, miles: l.summary.length })),
  };
}
