// State outlines for the map (FEATURES.md "Clear state borders"): every state, simplified to about a kilometer,
// as GeoJSON. The map draws them as bold lines and dims everything outside the locked state.
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { serverError } from "@/server/errors";

export async function GET() {
  await connection();
  try {
    const { rows } = await pool.query<{ fc: unknown }>(
      `SELECT json_build_object('type', 'FeatureCollection', 'features', COALESCE(json_agg(json_build_object(
                'type', 'Feature', 'properties', json_build_object('stusps', stusps, 'name', name),
                'geometry', ST_AsGeoJSON(ST_SimplifyPreserveTopology(geom, 0.01), 4)::json)), '[]'::json)) AS fc
         FROM states`);
    return Response.json(rows[0].fc, { headers: { "cache-control": "public, max-age=86400" } });
  } catch (e) {
    return serverError(e, "State outlines");
  }
}
