// Which states people search, for the refresh tiers (PLAN-SCALE.md 1c): an area elsewhere than Joseph's states
// refreshes weekly while its state is searched, else every two weeks, and a due area in a state someone is searching
// now goes first (the refresh_schedule view in db/schema.sql).
import { pool } from "@/lib/db";

const EVERY_MS = 10 * 60000;
const marked = new Map<string, number>();

/** Marks the states a searched area touches as used. The same place counts once every 10 minutes. */
export async function markStateUse(area: GeoJSON.Geometry) {
  const key = JSON.stringify(area).slice(0, 200);
  const now = Date.now();
  if (now - (marked.get(key) ?? 0) < EVERY_MS) return;
  marked.set(key, now);
  if (marked.size > 5000) for (const [k, t] of marked) if (now - t >= EVERY_MS) marked.delete(k);
  await pool.query(
    `INSERT INTO state_use (stusps, last_used_at)
     SELECT stusps, now() FROM states WHERE ST_Intersects(geom, ST_SetSRID(ST_GeomFromGeoJSON($1), 4326))
     ON CONFLICT (stusps) DO UPDATE SET last_used_at = now()`,
    [JSON.stringify(area)],
  );
}
