// First-run setup steps the app can do by itself: load the US state outlines (Census 1:500k
// cartographic boundaries) and add a starting area to refresh.
import { unzipSync } from "fflate";
import * as shapefile from "shapefile";
import { pool } from "@/lib/db";
import { outFetch } from "@/lib/net";

const STATES_URL = "https://www2.census.gov/geo/tiger/GENZ2023/shp/cb_2023_us_state_500k.zip";

export async function loadStates(log: (line: string) => void = () => undefined): Promise<number> {
  log(`Downloading ${STATES_URL}`);
  const res = await outFetch(STATES_URL, { headers: { "user-agent": "potHole/0.1 (personal price comparison)" } });
  if (!res.ok) throw new Error(`Census download failed: ${res.status}`);
  const zip = unzipSync(new Uint8Array(await res.arrayBuffer()), { filter: (f) => /\.(shp|dbf)$/.test(f.name) });
  const file = (ext: string) => {
    const name = Object.keys(zip).find((n) => n.endsWith(ext));
    if (!name) throw new Error(`missing ${ext} in zip`);
    const b = zip[name];
    return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength) as ArrayBuffer;
  };
  const fc = await shapefile.read(file(".shp"), file(".dbf"), { encoding: "utf-8" });

  const db = await pool.connect();
  try {
    await db.query("BEGIN");
    let n = 0;
    for (const f of fc.features) {
      const props = f.properties as { STUSPS: string; NAME: string };
      await db.query(
        `INSERT INTO states (stusps, name, geom)
         VALUES ($1, $2, ST_Multi(ST_SetSRID(ST_GeomFromGeoJSON($3), 4326)))
         ON CONFLICT (stusps) DO UPDATE SET name = EXCLUDED.name, geom = EXCLUDED.geom`,
        [props.STUSPS, props.NAME, JSON.stringify(f.geometry)],
      );
      n++;
    }
    await db.query("COMMIT");
    log(`Loaded ${n} state outlines`);
    return n;
  } catch (e) {
    await db.query("ROLLBACK");
    throw e;
  } finally {
    db.release();
  }
}

export interface SetupStatus {
  states: number;
  stores: number;
  items: number;
  areas: number;
  runs: number;
}

export async function setupStatus(): Promise<SetupStatus> {
  const { rows } = await pool.query<SetupStatus>(
    `SELECT (SELECT count(*)::int FROM states) AS states, (SELECT count(*)::int FROM stores) AS stores,
            (SELECT count(*)::int FROM menu_items WHERE removed_at IS NULL) AS items,
            (SELECT count(*)::int FROM refresh_areas) AS areas, (SELECT count(*)::int FROM ingest_runs) AS runs`);
  return rows[0];
}

/** The README's northeast Oklahoma test area, as a starting point. */
export const STARTER_AREAS = [
  { source: "weedmaps", args: { bbox: "36.0,-96.6,37.1,-94.4" }, label: "Weedmaps: northeast Oklahoma (Tulsa to Miami)" },
  { source: "leafly", args: { state: "oklahoma", towns: "miami,grove,vinita,nowata,bartlesville" }, label: "Leafly: Miami, Grove, Vinita, Nowata, Bartlesville" },
] as const;
