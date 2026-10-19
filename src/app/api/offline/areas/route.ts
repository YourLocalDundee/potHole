// The areas kept on the phone (GET), and removing one (DELETE ?id=): its drive times, and its stores unless another
// kept area has them too. Phone only (mobile/src/server/router.ts).
import { pool } from "@/lib/db";
import { forgetOfflineRoutes } from "@/server/offline-routing";

export async function GET() {
  const { rows } = await pool.query(
    `SELECT id, name, area, cardinality(store_ids) AS stores, items, bytes, downloaded_at FROM offline_areas ORDER BY name`);
  return Response.json({ areas: rows });
}

export async function DELETE(req: Request) {
  const id = Number(new URL(req.url).searchParams.get("id"));
  const db = await pool.connect();
  try {
    await db.query("BEGIN");
    await db.query(
      `DELETE FROM stores WHERE id = ANY((SELECT store_ids FROM offline_areas WHERE id = $1))
          AND NOT EXISTS (SELECT 1 FROM offline_areas o WHERE o.id <> $1 AND stores.id = ANY(o.store_ids))`, [id]);
    await db.query(`DELETE FROM offline_areas WHERE id = $1`, [id]);
    await db.query("COMMIT");
  } catch (e) {
    await db.query("ROLLBACK").catch(() => {});
    throw e;
  } finally {
    db.release();
  }
  forgetOfflineRoutes();
  return Response.json({ ok: true });
}
