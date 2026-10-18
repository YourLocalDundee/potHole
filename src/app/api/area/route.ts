// The search area without the search: the drawn shapes grown by the travel distance or drive
// time and cut to the state, for the live preview while dragging the travel slider.
import { z } from "zod";
import { pool } from "@/lib/db";
import { AREA_SQL, Geometry, MILES } from "@/lib/search-sql";
import { areaInputs, SearchError } from "@/server/search";

const Body = z.object({
  area: Geometry.nullable().optional(),
  areas: z.array(Geometry).max(10).optional(),
  travelMiles: z.number().min(0).max(200).default(0),
  travelMinutes: z.number().min(0).max(120).optional(),
  state: z.string().length(2).nullable().default(null),
});

export async function POST(req: Request) {
  const parsed = Body.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const b = parsed.data;
  try {
    const { geom, extra } = await areaInputs({ ...b, nearest: undefined });
    const { rows } = await pool.query<{ geojson: string | null; sq_mi: number | null; stores: number }>(
      `${AREA_SQL}
       SELECT ST_AsGeoJSON(g, 5) AS geojson, ST_Area(g::geography) / ${MILES ** 2} AS sq_mi,
              (SELECT count(*)::int FROM stores st WHERE ST_Covers(area.g, st.geom)
                  AND ($3::text IS NULL OR st.state = $3)) AS stores
         FROM area`,
      [geom, b.travelMiles, b.state ? b.state.toUpperCase() : null, extra],
    );
    const r = rows[0];
    return Response.json({
      area: r?.geojson ? JSON.parse(r.geojson) : null,
      areaSqMi: Math.round(Number(r?.sq_mi ?? 0)),
      stores: r?.stores ?? 0,
    });
  } catch (e) {
    if (e instanceof SearchError) return Response.json({ error: e.message }, { status: e.status });
    throw e;
  }
}
