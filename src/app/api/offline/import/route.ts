// The phone keeps an area offline (PLAN-NO-NODE.md "Phone backup" item 3; Joseph, 2026-10-18). POST {name, data} with
// minime's /api/offline/export answer: its stores, menus, deals and tax rates replace what the phone had for them, and
// its drive times are kept for trips with no internet. Runs on the phone's own database only (mobile/src/server/router.ts).
import { pool } from "@/lib/db";
import { forgetOfflineRoutes } from "@/server/offline-routing";

type Rows = Record<string, unknown>[];
interface Export {
  area: unknown; stores: Rows; sources: Rows; items: Rows; prices: Rows; deals: Rows; taxes: Rows;
  drive: [number, number, number, number, number][];
}

const CHUNK = 4000;

export async function POST(req: Request) {
  const b = await req.json().catch(() => null) as { name?: string; data?: Export } | null;
  const d = b?.data;
  if (!b?.name || !d?.stores?.length) return Response.json({ error: "Send {name, data} from /api/offline/export" }, { status: 400 });
  const ids = d.stores.map((s) => Number(s.id));
  const db = await pool.connect();
  try {
    await db.query("BEGIN");
    // The same area downloaded again replaces itself.
    await db.query(`DELETE FROM offline_areas WHERE name = $1`, [b.name]);
    const insert = async (table: string, rows: Rows, conflict = "") => {
      for (let i = 0; i < rows.length; i += CHUNK) {
        await db.query(`INSERT INTO ${table} SELECT * FROM jsonb_populate_recordset(null::${table}, $1::jsonb) ${conflict}`,
          [JSON.stringify(rows.slice(i, i + CHUNK))]);
      }
    };
    // What the phone had for these stores, or under the same source ids, goes first (its own refreshes may have them).
    for (let i = 0; i < d.items.length; i += CHUNK) {
      await db.query(
        `DELETE FROM menu_items m USING jsonb_to_recordset($1::jsonb) AS x(source text, source_item_id text)
          WHERE m.source = x.source AND m.source_item_id = x.source_item_id`, [JSON.stringify(d.items.slice(i, i + CHUNK))]);
    }
    await db.query(
      `DELETE FROM store_sources s USING jsonb_to_recordset($1::jsonb) AS x(source text, source_store_id text)
        WHERE s.source = x.source AND s.source_store_id = x.source_store_id`, [JSON.stringify(d.sources)]);
    await db.query(`DELETE FROM stores WHERE id = ANY($1)`, [ids]);
    await insert("stores", d.stores);
    await insert("store_sources", d.sources);
    await insert("menu_items", d.items);
    await insert("prices", d.prices);
    await insert("store_deals", d.deals, "ON CONFLICT DO NOTHING");
    await insert("tax_rates", d.taxes, "ON CONFLICT DO NOTHING");
    // The phone's own refreshes number new rows after these.
    await db.query(`SELECT setval(pg_get_serial_sequence('stores', 'id'), GREATEST((SELECT max(id) FROM stores), 1))`);
    await db.query(`SELECT setval(pg_get_serial_sequence('menu_items', 'id'), GREATEST((SELECT max(id) FROM menu_items), 1))`);
    const bytes = new TextEncoder().encode(JSON.stringify(d)).length;
    const { rows } = await db.query<{ id: number }>(
      `INSERT INTO offline_areas (name, area, store_ids, items, bytes) VALUES ($1, $2, $3, $4, $5) RETURNING id`,
      [b.name, JSON.stringify(d.area), ids, d.items.length, bytes]);
    for (let i = 0; i < d.drive.length; i += CHUNK) {
      await db.query(
        `INSERT INTO offline_drive (area_id, from_lat, from_lon, to_store, sec, miles)
         SELECT $1, (x->>0)::float8, (x->>1)::float8, (x->>2)::int, (x->>3)::float8, (x->>4)::float8
           FROM jsonb_array_elements($2::jsonb) x`, [rows[0].id, JSON.stringify(d.drive.slice(i, i + CHUNK))]);
    }
    await db.query("COMMIT");
    forgetOfflineRoutes();
    return Response.json({ id: rows[0].id, stores: ids.length, items: d.items.length, bytes });
  } catch (e) {
    await db.query("ROLLBACK").catch(() => {});
    return Response.json({ error: (e as Error).message }, { status: 500 });
  } finally {
    db.release();
  }
}
