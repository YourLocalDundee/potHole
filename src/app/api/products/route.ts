// Products screen: find product keys by name and merge two that are the same product.
// GET ?q= lists keys with how many items and stores carry them; POST {fromKey, toKey} merges;
// DELETE ?fromKey= undoes a merge.
import { z } from "zod";
import { pool } from "@/lib/db";

export async function GET(req: Request) {
  const u = new URL(req.url);
  const q = (u.searchParams.get("q") ?? "").trim();
  const type = u.searchParams.get("type");
  const keys = q.length >= 2
    ? await pool.query(
        `SELECT COALESCE(pm.to_key, mi.product_key) AS key, mi.product_type,
                (array_agg(mi.name ORDER BY mi.fetched_at DESC))[1] AS example, (array_agg(mi.brand))[1] AS brand,
                count(*)::int AS items, count(DISTINCT mi.store_id)::int AS stores,
                array_agg(DISTINCT mi.product_key) FILTER (WHERE pm.to_key IS NOT NULL) AS merged_from,
                (array_agg(mi.image_url) FILTER (WHERE mi.image_url IS NOT NULL))[1] AS image_url
           FROM menu_items mi LEFT JOIN product_merges pm ON pm.from_key = mi.product_key
          WHERE mi.removed_at IS NULL AND (mi.name ILIKE $1 OR mi.brand ILIKE $1 OR mi.product_key ILIKE $1)
            AND ($2::text IS NULL OR mi.product_type = $2)
          GROUP BY 1, 2 ORDER BY count(DISTINCT mi.store_id) DESC, 1 LIMIT 100`,
        [`%${q}%`, type],
      )
    : { rows: [] };
  const merges = await pool.query(`SELECT from_key, to_key, merged_at FROM product_merges ORDER BY merged_at DESC LIMIT 100`);
  return Response.json({ keys: keys.rows, merges: merges.rows });
}

const Merge = z.object({ fromKey: z.string().min(1), toKey: z.string().min(1) });

export async function POST(req: Request) {
  const parsed = Merge.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const { fromKey, toKey } = parsed.data;
  if (fromKey === toKey) return Response.json({ error: "Pick two different products" }, { status: 400 });
  // Merge into the final target so chains don't form, and point earlier merges at it too.
  const target = (await pool.query<{ to_key: string }>(`SELECT to_key FROM product_merges WHERE from_key = $1`, [toKey]))
    .rows[0]?.to_key ?? toKey;
  await pool.query(
    `INSERT INTO product_merges (from_key, to_key) VALUES ($1, $2)
     ON CONFLICT (from_key) DO UPDATE SET to_key = EXCLUDED.to_key, merged_at = now()`,
    [fromKey, target],
  );
  await pool.query(`UPDATE product_merges SET to_key = $2 WHERE to_key = $1`, [fromKey, target]);
  return Response.json({ ok: true, toKey: target });
}

export async function DELETE(req: Request) {
  const fromKey = new URL(req.url).searchParams.get("fromKey");
  await pool.query(`DELETE FROM product_merges WHERE from_key = $1`, [fromKey]);
  return Response.json({ ok: true });
}
