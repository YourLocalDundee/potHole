// An area packed for the phone to keep offline (PLAN-NO-NODE.md "Phone backup"; Joseph, 2026-10-18), on minime.
// POST {area: GeoJSON geometry, the search area}: the stores in it (100 at most), their menus, prices and deals, the
// states' tax rates, and drive times from every store, and from points about 3 miles apart, to every store (minime's
// own road map). The phone loads it with /api/offline/import.
import { z } from "zod";
import { pool } from "@/lib/db";
import { between, type LatLon } from "@/lib/valhalla";
import { serverError } from "@/server/errors";

const MAX_STORES = 100;
const Body = z.object({ area: z.object({ type: z.string(), coordinates: z.unknown() }).passthrough() });

export async function POST(req: Request) {
  const parsed = Body.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: "Send the search area as {area: GeoJSON}" }, { status: 400 });
  const area = JSON.stringify(parsed.data.area);
  try {
    const { rows: ids } = await pool.query<{ id: number; lat: number; lon: number }>(
      `SELECT id, ST_Y(geom) AS lat, ST_X(geom) AS lon FROM stores
        WHERE ST_Covers(ST_SetSRID(ST_GeomFromGeoJSON($1), 4326), geom) ORDER BY id LIMIT ${MAX_STORES + 1}`, [area]);
    if (!ids.length) return Response.json({ error: "No stores in this area" }, { status: 400 });
    if (ids.length > MAX_STORES) {
      return Response.json({ error: `More than ${MAX_STORES} stores here; make the area smaller to keep it on the phone` }, { status: 400 });
    }
    const storeIds = ids.map((r) => r.id);
    const q = async (sql: string, args: unknown[] = [storeIds]) => (await pool.query(sql, args)).rows.map((r) => r.j);
    // The map point as text (EWKT), which the phone stores back as is (a row turned to JSON writes it as GeoJSON).
    const stores = await q(`SELECT to_jsonb(s) || jsonb_build_object('geom', ST_AsEWKT(s.geom)) AS j FROM stores s WHERE s.id = ANY($1)`);
    const sources = await q(`SELECT to_jsonb(ss) - 'raw' AS j FROM store_sources ss WHERE ss.store_id = ANY($1)`);
    const items = await q(`SELECT to_jsonb(m) AS j FROM menu_items m WHERE m.store_id = ANY($1) AND m.removed_at IS NULL`);
    const prices = await q(`SELECT to_jsonb(p) AS j FROM prices p JOIN menu_items m ON m.id = p.menu_item_id
                             WHERE m.store_id = ANY($1) AND m.removed_at IS NULL`);
    const deals = await q(`SELECT to_jsonb(d) AS j FROM store_deals d WHERE d.store_id = ANY($1)`);
    const taxes = await q(`SELECT to_jsonb(t) AS j FROM tax_rates t
                            WHERE t.state IN (SELECT DISTINCT state FROM stores WHERE id = ANY($1))`);

    // Points about 3 miles apart inside the area (300 at most), for drive times from wherever the phone is.
    const { rows: box } = await pool.query<{ w: number; s: number; e: number; n: number }>(
      `SELECT ST_XMin(g) AS w, ST_YMin(g) AS s, ST_XMax(g) AS e, ST_YMax(g) AS n
         FROM (SELECT ST_Envelope(ST_SetSRID(ST_GeomFromGeoJSON($1), 4326)) AS g) x`, [area]);
    let step = 0.045, grid: LatLon[] = [];
    for (;;) {
      const { rows } = await pool.query<{ lat: number; lon: number }>(
        `SELECT ST_Y(p) AS lat, ST_X(p) AS lon FROM (
           SELECT ST_SetSRID(ST_MakePoint(x::float8, y::float8), 4326) AS p
             FROM generate_series($2::numeric, $4::numeric, $6::numeric) x, generate_series($3::numeric, $5::numeric, $6::numeric) y) g
          WHERE ST_Covers(ST_SetSRID(ST_GeomFromGeoJSON($1), 4326), p)`,
        [area, box[0].w, box[0].s, box[0].e, box[0].n, step]);
      grid = rows;
      if (grid.length <= 300) break;
      step *= 1.3;
    }
    const sourcesPts: LatLon[] = [...ids.map((r) => ({ lat: r.lat, lon: r.lon })), ...grid];
    const m = await between(sourcesPts, ids);
    const drive: [number, number, number, number, number][] = [];
    m.sec.forEach((row, i) => row.forEach((sec, j) => {
      if (sec !== null && m.miles[i][j] !== null) {
        drive.push([sourcesPts[i].lat, sourcesPts[i].lon, ids[j].id, Math.round(sec), Math.round((m.miles[i][j] ?? 0) * 100) / 100]);
      }
    }));
    return Response.json({ area: parsed.data.area, stores, sources, items, prices, deals, taxes, drive, exportedAt: new Date().toISOString() });
  } catch (e) {
    return serverError(e, "Offline export");
  }
}
