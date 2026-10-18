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
  const d = await post<{ sources_to_targets: { time: number | null; distance: number | null }[][] }>(
    "/sources_to_targets",
    { sources: locs, targets: locs, costing: "auto", units: "miles" },
  );
  return {
    sec: d.sources_to_targets.map((row) => row.map((c) => c.time)),
    miles: d.sources_to_targets.map((row) => row.map((c) => c.distance)),
  };
}

/**
 * Drive minutes from one point to each target (null where no road route was found).
 * Targets go in batches so the request stays under Valhalla's matrix size limit.
 */
export async function driveMinutesFrom(from: LatLon, targets: LatLon[]): Promise<(number | null)[]> {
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
  const d = await post<GeoJSON.FeatureCollection>("/isochrone", {
    locations: [{ lat: from.lat, lon: from.lon }],
    costing: "auto",
    contours: [{ time: Math.min(minutes, 120) }],
    polygons: true,
    denoise: 0.5,
    generalize: 150,
  });
  return d.features.map((f) => f.geometry).filter((g) => g.type === "Polygon" || g.type === "MultiPolygon");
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
  const d = await post<{ trip: { legs: { shape: string; summary: { time: number; length: number } }[] } }>(
    "/route",
    { locations: points.map((p) => ({ lat: p.lat, lon: p.lon, type: "break" })), costing: "auto", units: "miles" },
  );
  const coords: [number, number][] = [];
  for (const leg of d.trip.legs) coords.push(...decodePolyline6(leg.shape));
  return {
    line: { type: "LineString", coordinates: coords },
    legs: d.trip.legs.map((l) => ({ sec: l.summary.time, miles: l.summary.length })),
  };
}
