// Store lookup by name, for picking a store on the Settings screen (your discounts).
import { pool } from "@/lib/db";

export async function GET(req: Request) {
  const q = (new URL(req.url).searchParams.get("q") ?? "").trim();
  if (q.length < 2) return Response.json({ stores: [] });
  const { rows } = await pool.query(
    `SELECT id, name, city, state FROM stores WHERE name ILIKE $1 OR city ILIKE $1 ORDER BY name LIMIT 15`,
    [`%${q.replace(/[%_]/g, "")}%`],
  );
  return Response.json({ stores: rows });
}
