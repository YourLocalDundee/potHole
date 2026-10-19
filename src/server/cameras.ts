// Street cameras for the map's camera layer (FEATURES.md "Surveillance camera layer"): license plate readers
// and other surveillance cameras mapped in OpenStreetMap (the data DeFlock maps), from the Overpass API. Fetched
// per 0.25-degree square and kept a week, so a map view asks Overpass at most a few times. OSM data is ODbL:
// the map shows the "© OpenStreetMap contributors" credit.
//
// Other sources were checked on 2026-10-17 and aren't merged in: ringmast4r/FLOCK is mostly OSM plus sources with
// no clear license (last updated 2025-11); simeononsecurity/flock-finder's spots are all inferred from WiFi
// sightings in WiGLE, whose terms don't clearly allow sharing them; MapQuest's layer isn't an open feed.
import { pool } from "@/lib/db";
import { politeFetch } from "@/ingest/http";

const OVERPASS = ["https://overpass-api.de/api/interpreter", "https://overpass.kumi.systems/api/interpreter"];
const CELL = 0.25;
const KEEP_DAYS = 7;
/** Most squares one request may cover (a view about 1.5 degrees across). */
export const MAX_CELLS = 36;

export interface Camera {
  id: number;
  lat: number;
  lon: number;
  /** "ALPR" for license plate readers, else "camera". */
  kind: "ALPR" | "camera";
  manufacturer: string | null;
  operator: string | null;
  /** Degrees the camera faces (0 = north), when OSM records it. */
  directions: number[];
  source: "OpenStreetMap";
}

const COMPASS: Record<string, number> = {
  N: 0, NNE: 22.5, NE: 45, ENE: 67.5, E: 90, ESE: 112.5, SE: 135, SSE: 157.5,
  S: 180, SSW: 202.5, SW: 225, WSW: 247.5, W: 270, WNW: 292.5, NW: 315, NNW: 337.5,
};

/** `camera:direction` / `direction`: "45", "N", "45;135", "0-90" (the middle), ... */
function directions(v: string | undefined): number[] {
  if (!v) return [];
  return v.split(/[;,]/).map((p) => p.trim().toUpperCase()).map((p) => {
    if (p in COMPASS) return COMPASS[p];
    const range = p.match(/^(\d+(?:\.\d+)?)\s*-\s*(\d+(?:\.\d+)?)$/);
    if (range) return ((Number(range[1]) + Number(range[2])) / 2) % 360;
    const n = Number(p);
    return Number.isFinite(n) ? ((n % 360) + 360) % 360 : NaN;
  }).filter((n) => !Number.isNaN(n));
}

/* eslint-disable @typescript-eslint/no-explicit-any */
function toCamera(el: any): Camera | null {
  const t = el.tags ?? {};
  const lat = el.lat ?? el.center?.lat, lon = el.lon ?? el.center?.lon;
  if (typeof lat !== "number" || typeof lon !== "number") return null;
  const alpr = /alpr|anpr|plate/i.test(`${t["surveillance:type"] ?? ""} ${t["camera:type"] ?? ""}`);
  return {
    id: el.id, lat, lon,
    kind: alpr ? "ALPR" : "camera",
    manufacturer: t.manufacturer ?? t.brand ?? null,
    operator: t.operator ?? null,
    directions: directions(t["camera:direction"] ?? t.direction),
    source: "OpenStreetMap",
  };
}

async function fetchCell(lat: number, lon: number): Promise<Camera[]> {
  const bbox = `${lat},${lon},${lat + CELL},${lon + CELL}`;
  const q = `[out:json][timeout:25];(node["man_made"="surveillance"](${bbox});node["surveillance:type"](${bbox}););out body;`;
  let last: Error | null = null;
  for (const url of OVERPASS) {
    try {
      const res = await politeFetch(url, {
        method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" },
        body: `data=${encodeURIComponent(q)}`,
      }, 1000);
      if (!res.ok) throw new Error(`${res.status} from ${new URL(url).host}`);
      const j = await res.json();
      const seen = new Set<number>();
      return (j.elements ?? []).map(toCamera).filter((c: Camera | null): c is Camera => {
        if (!c || seen.has(c.id)) return false;
        seen.add(c.id);
        return true;
      });
    } catch (e) {
      last = e as Error;
    }
  }
  throw last ?? new Error("Overpass didn't answer");
}

/** Cameras inside a box [west, south, east, north], from the cache or Overpass. */
export async function camerasIn(w: number, s: number, e: number, n: number): Promise<{ cameras: Camera[]; missing: number }> {
  const snap = (v: number) => Math.floor(v / CELL) * CELL;
  const cells: [number, number][] = [];
  for (let lat = snap(s); lat < n; lat += CELL) for (let lon = snap(w); lon < e; lon += CELL) cells.push([lat, lon]);
  if (cells.length > MAX_CELLS) throw new Error("Zoom in to see cameras");
  const key = ([lat, lon]: [number, number]) => `${lat.toFixed(2)}:${lon.toFixed(2)}`;
  const { rows } = await pool.query<{ cell: string; cameras: Camera[] }>(
    `SELECT cell, cameras FROM camera_cells WHERE cell = ANY($1) AND fetched_at > now() - $2 * interval '1 day'`,
    [cells.map(key), KEEP_DAYS]);
  const have = new Map(rows.map((r) => [r.cell, r.cameras]));
  let missing = 0;
  for (const c of cells) {
    if (have.has(key(c))) continue;
    try {
      const cams = await fetchCell(c[0], c[1]);
      have.set(key(c), cams);
      await pool.query(
        `INSERT INTO camera_cells (cell, cameras, fetched_at) VALUES ($1, $2, now())
         ON CONFLICT (cell) DO UPDATE SET cameras = EXCLUDED.cameras, fetched_at = now()`,
        [key(c), JSON.stringify(cams)]);
    } catch {
      missing++; // tried again on the next request
    }
  }
  const cameras = [...have.values()].flat().filter((c) => c.lat >= s && c.lat <= n && c.lon >= w && c.lon <= e);
  return { cameras, missing };
}

// ---- Suspected cameras (Flock Finder; loaded by src/server/suspected-cameras.ts in the worker) ----

export const SUSPECTED_ATTRIBUTION =
  "Suspected spots: Flock Finder (simeononsecurity). Data source: WiGLE (https://wigle.net/), accessed through the WiGLE API. " +
  "WiGLE does not endorse Flock Finder or potHole.";

export interface SuspectedCamera {
  id: string;
  lat: number;
  lon: number;
  /** "ssid_correlated" (its network is named like Flock's) or "oui_only" (only the hardware prefix matches). */
  confidence: string;
  ssid: string | null;
  lastSeen: string | null;
  source: "Flock Finder";
}

/** Suspected cameras inside a box. */
export async function suspectedIn(w: number, s: number, e: number, n: number, limit = 5000): Promise<SuspectedCamera[]> {
  const { rows } = await pool.query<{ id: string; lat: number; lon: number; confidence: string; ssid: string | null; last_seen: string | null }>(
    `SELECT id, lat, lon, confidence, ssid, last_seen FROM suspected_cameras
      WHERE lat BETWEEN $2 AND $4 AND lon BETWEEN $1 AND $3 LIMIT $5`, [w, s, e, n, limit]);
  return rows.map((r) => ({ id: r.id, lat: r.lat, lon: r.lon, confidence: r.confidence, ssid: r.ssid, lastSeen: r.last_seen, source: "Flock Finder" }));
}


// ---- Along a planned route (Joseph, 2026-10-18: cameras along the trip "if we toggle the option on") ----

/** Metres from a point to the nearest point of a line ([lon, lat] pairs), on a flat local projection. */
function metresToLine(lat: number, lon: number, line: [number, number][]): number {
  const kx = 111320 * Math.cos((lat * Math.PI) / 180), ky = 110540;
  let best = Infinity;
  for (let i = 1; i < line.length; i++) {
    const ax = (line[i - 1][0] - lon) * kx, ay = (line[i - 1][1] - lat) * ky;
    const bx = (line[i][0] - lon) * kx, by = (line[i][1] - lat) * ky;
    const dx = bx - ax, dy = by - ay;
    const t = dx || dy ? Math.max(0, Math.min(1, -(ax * dx + ay * dy) / (dx * dx + dy * dy))) : 0;
    best = Math.min(best, Math.hypot(ax + t * dx, ay + t * dy));
  }
  return best;
}

/** Cameras (mapped and suspected) within `metres` of a route line, for the trip panel and the map. */
export async function camerasAlong(line: [number, number][], metres = 150):
  Promise<{ cameras: Camera[]; suspected: SuspectedCamera[]; missing: number }> {
  if (line.length < 2) return { cameras: [], suspected: [], missing: 0 };
  // The route's squares, from points along it no more than ~5 km apart.
  const pts: [number, number][] = [];
  for (let i = 1; i < line.length; i++) {
    const [x0, y0] = line[i - 1], [x1, y1] = line[i];
    const steps = Math.max(1, Math.ceil(Math.hypot(x1 - x0, y1 - y0) / 0.045));
    for (let k = 0; k <= steps; k++) pts.push([x0 + ((x1 - x0) * k) / steps, y0 + ((y1 - y0) * k) / steps]);
  }
  const pad = 0.003; // about 300 m, so a camera just across a square's edge is found
  const cells = new Map<string, [number, number, number, number]>();
  for (const [x, y] of pts) {
    for (const [cx, cy] of [[x - pad, y - pad], [x + pad, y + pad], [x - pad, y + pad], [x + pad, y - pad]]) {
      const lat0 = Math.floor(cy / CELL) * CELL, lon0 = Math.floor(cx / CELL) * CELL;
      cells.set(`${lat0}:${lon0}`, [lon0, lat0, lon0 + CELL, lat0 + CELL]);
    }
  }
  const boxes = [...cells.values()].slice(0, 200);
  let missing = 0;
  const cams = new Map<number, Camera>();
  const sus = new Map<string, SuspectedCamera>();
  for (const [w, s2, e, n] of boxes) {
    const r = await camerasIn(w + 1e-9, s2 + 1e-9, e - 1e-9, n - 1e-9);
    missing += r.missing;
    for (const c of r.cameras) if (metresToLine(c.lat, c.lon, line) <= metres) cams.set(c.id, c);
    for (const c of await suspectedIn(w, s2, e, n)) if (metresToLine(c.lat, c.lon, line) <= metres) sus.set(c.id, c);
  }
  return { cameras: [...cams.values()], suspected: [...sus.values()], missing };
}
