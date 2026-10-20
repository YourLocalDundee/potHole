// Product page: one menu item, every store's current price for the same product (same master
// key or same source catalog id), likely matches (similar name, or the same photo), and the
// item's price history. A shared photo is only a suggestion: brands reuse one photo for every
// flavor or strain.
import { pool } from "@/lib/db";

// With the whole US loaded (7 million menu items) the look-alike lookups took up to a minute (2026-10-19 feature scan).
// The name lookup asks the trigram index only for close names (the threshold below, instead of pg_trgm's default 0.3,
// which matched over 100,000 rows), and the photo lookup starts from the items with that photo.
const SIMILAR = 0.72;

export async function GET(req: Request, ctx: RouteContext<"/api/product/[id]">) {
  const id = Number((await ctx.params).id);
  if (!Number.isInteger(id)) return Response.json({ error: "bad id" }, { status: 400 });
  const tierParam = new URL(req.url).searchParams.get("tier");

  const item = await pool.query(
    `SELECT mi.id, mi.source, mi.source_item_id, mi.name, mi.brand, mi.product_type, mi.subtype, mi.form,
            mi.strain_type, mi.thc::float8, mi.thc_unit, mi.cbd::float8, mi.cbd_unit, mi.item_url, mi.image_url,
            mi.name_parts, mi.catalog_id, mi.removed_at, mi.first_seen_at, mi.fetched_at, mi.terpenes,
            COALESCE(pm.to_key, mi.product_key) AS pkey, mi.product_key,
            st.id AS store_id, st.name AS store_name, st.city
       FROM menu_items mi JOIN stores st ON st.id = mi.store_id
       LEFT JOIN product_merges pm ON pm.from_key = mi.product_key
      WHERE mi.id = $1`,
    [id],
  );
  const it = item.rows[0];
  if (!it) return Response.json({ error: "not found" }, { status: 404 });

  // Every store's live price for the same product, any size.
  const offers = await pool.query(
    `SELECT mi.id, mi.name, mi.brand, mi.item_url, mi.image_url, mi.fetched_at, st.id AS store_id, st.name AS store_name,
            st.city, ST_Y(st.geom) AS lat, ST_X(st.geom) AS lon, p.tier, p.price::float8, p.original_price::float8,
            p.on_sale, p.weight_g::float8, p.label, p.price_per_g::float8, p.price_per_100mg_thc::float8,
            cardinality(p.flags) + cardinality(p.auto_flags) AS problems,
            CASE WHEN COALESCE(pm.to_key, mi.product_key) = $1 THEN 'same product' ELSE 'same catalog id' END AS matched_by
       FROM menu_items mi
       JOIN stores st ON st.id = mi.store_id
       JOIN prices p ON p.menu_item_id = mi.id AND p.hidden_by_report IS NULL
       LEFT JOIN product_merges pm ON pm.from_key = mi.product_key
      WHERE mi.removed_at IS NULL
        -- The key and the keys merged into it, so the product key index is used.
        AND (mi.product_key = ANY (ARRAY[$1::text] || ARRAY(SELECT from_key FROM product_merges WHERE to_key = $1))
             OR mi.catalog_id = $2)
      ORDER BY p.weight_g NULLS LAST, p.price`,
    [it.pkey, it.catalog_id],
  );

  // Look-alikes that aren't merged yet: a similar key (same type and brand, similar product words),
  // or the same photo. A photo that one store uses for two different products is the brand's
  // generic photo and says nothing. Edibles and drinks with a known dose (the key's last part) must have the same one.
  const db = await pool.connect();
  let similar;
  try {
    await db.query("BEGIN");
    await db.query(`SELECT set_config('pg_trgm.similarity_threshold', '${SIMILAR}', true)`);
    similar = await db.query(
      `WITH c AS MATERIALIZED (
         SELECT mi.product_key, mi.name, mi.brand, mi.product_type, mi.removed_at FROM menu_items mi WHERE mi.product_key % $1)
       SELECT DISTINCT ON (c.product_key) c.product_key AS key, c.name, c.brand, similarity(c.product_key, $1) AS score,
              'similar name' AS reason, count(*) OVER (PARTITION BY c.product_key)::int AS items
         FROM c
        WHERE c.removed_at IS NULL AND c.product_type = $2 AND c.product_key <> $1
          AND (split_part(c.product_key, '|', 4) IN (split_part($1, '|', 4), '') OR split_part($1, '|', 4) = '')
          AND NOT EXISTS (SELECT 1 FROM product_merges pm WHERE pm.from_key = c.product_key AND pm.to_key = $1)
        ORDER BY c.product_key, score DESC
        LIMIT 10`,
      [it.pkey, it.product_type],
    );
    await db.query("COMMIT");
  } catch (e) {
    await db.query("ROLLBACK").catch(() => {});
    throw e;
  } finally {
    db.release();
  }
  const samePhoto = it.image_url ? await pool.query(
    `WITH mi AS MATERIALIZED (SELECT * FROM menu_items WHERE image_url = $2 AND removed_at IS NULL)
     SELECT DISTINCT ON (mi.product_key) mi.product_key AS key, mi.name, mi.brand, similarity(mi.product_key, $1) AS score,
            'same photo' AS reason, count(*) OVER (PARTITION BY mi.product_key)::int AS items
       FROM mi
       LEFT JOIN product_merges pm ON pm.from_key = mi.product_key
      WHERE COALESCE(pm.to_key, mi.product_key) <> $1
        AND ($3::text IS NULL OR mi.catalog_id IS DISTINCT FROM $3)
        AND (split_part(mi.product_key, '|', 4) IN (split_part($1, '|', 4), '') OR split_part($1, '|', 4) = '')
        AND NOT EXISTS (SELECT 1 FROM menu_items g WHERE g.image_url = $2 AND g.removed_at IS NULL
                         GROUP BY g.store_id HAVING count(DISTINCT g.product_key) > 1)
      ORDER BY mi.product_key
      LIMIT 10`,
    [it.pkey, it.image_url, it.catalog_id],
  ) : { rows: [] };
  const suggestions = [...similar.rows, ...samePhoto.rows.filter((r) => !similar.rows.some((s) => s.key === r.key))];

  const history = await pool.query(
    `SELECT tier, weight_g::float8, price::float8, original_price::float8, on_sale, observed_at
       FROM price_history WHERE source = $1 AND source_item_id = $2 ${tierParam ? "AND tier = $3" : ""}
      ORDER BY tier, observed_at`,
    tierParam ? [it.source, it.source_item_id, Number(tierParam)] : [it.source, it.source_item_id],
  );

  return Response.json({
    item: it,
    offers: offers.rows,
    stores: new Set(offers.rows.map((o) => o.store_id)).size,
    similar: suggestions.sort((a, b) => b.score - a.score),
    history: history.rows,
  });
}
