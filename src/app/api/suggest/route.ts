// Type-ahead suggestions for the name/strain/brand box: brands, product names and stores that
// match what's been typed so far.
import { pool } from "@/lib/db";

export async function GET(req: Request) {
  const q = (new URL(req.url).searchParams.get("q") ?? "").trim();
  if (q.length < 2) return Response.json({ suggestions: [] });
  const like = `%${q.replace(/[%_]/g, "")}%`;
  const { rows } = await pool.query<{ kind: string; value: string; n: number }>(
    `(SELECT 'brand' AS kind, brand AS value, count(*)::int AS n FROM menu_items
       WHERE removed_at IS NULL AND brand ILIKE $1 GROUP BY brand ORDER BY count(*) DESC LIMIT 5)
     UNION ALL
     (SELECT 'product', name, count(*)::int FROM menu_items
       WHERE removed_at IS NULL AND name ILIKE $1 GROUP BY name ORDER BY count(*) DESC, name LIMIT 8)
     UNION ALL
     (SELECT 'store', name, 1 FROM stores WHERE name ILIKE $1 ORDER BY name LIMIT 4)`,
    [like],
  );
  return Response.json({ suggestions: rows });
}
