// Identical searches answered from memory (PLAN-SCALE.md 1d): the finished reply, kept until a refresh run finishes
// or a price is reported, and 5 minutes at most (store hours and menu ages move on). Capped at 32 MB, least recently
// used out first. Each server process has its own.
import { pool } from "@/lib/db";
import { search, type SearchBodyT } from "./search";

const TTL_MS = 5 * 60000;
const MAX_BYTES = 32 * 1024 * 1024;

interface Entry { json: string; area: GeoJSON.Geometry; version: string; at: number }
const cache = new Map<string, Entry>();
let bytes = 0;

function drop(key: string) {
  const e = cache.get(key);
  if (!e) return;
  cache.delete(key);
  bytes -= e.json.length;
}

/** The search as JSON text, from memory when the same search was answered since the data last changed. */
export async function cachedSearch(body: SearchBodyT): Promise<{ json: string; area: GeoJSON.Geometry; hit: boolean }> {
  const { rows: [v] } = await pool.query<{ v: string }>(
    `SELECT COALESCE((SELECT max(id) FROM ingest_runs WHERE status <> 'running'), 0) || ':' ||
            COALESCE((SELECT max(id) FROM price_reports), 0) AS v`,
  );
  const key = JSON.stringify(body);
  const e = cache.get(key);
  if (e && e.version === v.v && Date.now() - e.at < TTL_MS) {
    cache.delete(key);
    cache.set(key, e); // most recently used last
    return { json: e.json, area: e.area, hit: true };
  }
  drop(key);
  const result = await search(body);
  const json = JSON.stringify(result);
  if (json.length < MAX_BYTES / 8) {
    cache.set(key, { json, area: result.area, version: v.v, at: Date.now() });
    bytes += json.length;
    for (const k of cache.keys()) {
      if (bytes <= MAX_BYTES) break;
      drop(k);
    }
  }
  return { json, area: result.area, hit: false };
}
