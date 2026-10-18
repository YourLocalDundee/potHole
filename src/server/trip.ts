// Pieces both trip planners use: the shopping-list one (/api/trip) and the cart's fixed stops (/api/trip/stops).
import { pool } from "@/lib/db";

/** A Google Maps directions link through the stops (opens the maps app on a phone). */
export function mapsLink(start: { lat: number; lon: number }, stops: { lat: number; lon: number }[]): string {
  const p = (x: { lat: number; lon: number }) => `${x.lat.toFixed(6)},${x.lon.toFixed(6)}`;
  const dest = stops[stops.length - 1];
  const via = stops.slice(0, -1).map(p).join("|");
  return `https://www.google.com/maps/dir/?api=1&origin=${p(start)}&destination=${p(dest)}` +
    `${via ? `&waypoints=${encodeURIComponent(via)}` : ""}&travelmode=driving`;
}

/** For each route line: whether more than half a kilometer of it is outside the state (border roads wobble). */
export async function routesLeaveState(lines: (GeoJSON.LineString | null)[], state: string): Promise<boolean[]> {
  const { rows } = await pool.query<{ i: string; outside: boolean | null }>(
    `SELECT x.i, CASE WHEN x.g IS NULL THEN NULL
                      ELSE ST_Length(ST_Difference(ST_SetSRID(ST_GeomFromGeoJSON(x.g), 4326), s.geom)::geography) > 500
                 END AS outside
       FROM unnest($1::text[]) WITH ORDINALITY AS x(g, i), states s WHERE s.stusps = $2`,
    [lines.map((l) => (l ? JSON.stringify(l) : null)), state],
  );
  const out = lines.map(() => false);
  for (const r of rows) out[Number(r.i) - 1] = !!r.outside;
  return out;
}
