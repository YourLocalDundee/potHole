// One-time repair of the frozen Postgres (2026-11-11) for the Weedmaps edible fix in src/ingest/weedmaps.ts.
// Weedmaps' compliance amount on edibles and drinks is the package's THC, not its weight, and its THC number is one
// piece's. Rows saved before the fix show "0.01 g" sizes, prices per 100 mg THC up to 10 times too high, and "name says
// 3.5 g" flags from words like "Eighth" in a brand. This works out each price per 100 mg THC with `packThcMg`, drops the
// gram sizes the fix no longer reads, removes "name says N g" flags on edibles and drinks from every source, then
// rebuilds the automatic flags. Run inside pothole-server-1: `bun scripts/repair-dose-prices.ts [--apply]`.
import { pool } from "../src/lib/db";
import { packThcMg, pricePer100mg } from "../src/lib/normalize";
import { flagPrices } from "../src/ingest/save";

const apply = process.argv.includes("--apply");
const db = await pool.connect();
try {
  await db.query("SET max_parallel_workers_per_gather = 0");
  const { rows } = await db.query(`
    SELECT p.menu_item_id, p.tier, p.price::float8 AS price, p.weight_g::float8 AS weight_g, p.weight_source,
           p.price_per_100mg_thc::float8 AS ppm, mi.name, mi.product_type, mi.thc_mg::float8 AS thc_mg
      FROM prices p JOIN menu_items mi ON mi.id = p.menu_item_id
     WHERE mi.source = 'weedmaps' AND mi.product_type IN ('Edibles', 'Drinks')`);
  const ids: number[] = [], tiers: number[] = [], ppms: (number | null)[] = [], drops: boolean[] = [];
  for (const r of rows) {
    const compliance = r.weight_source === "compliance net weight" && r.weight_g ? r.weight_g * 1000 : null;
    const ppm = pricePer100mg(r.price, packThcMg(compliance, r.thc_mg, r.name), r.product_type);
    const drop = r.weight_source === "compliance net weight" || r.weight_source === "parsed from name";
    if (ppm === r.ppm && !drop) continue;
    ids.push(r.menu_item_id); tiers.push(r.tier); ppms.push(ppm); drops.push(drop);
  }
  console.log(`${rows.length} Weedmaps edible and drink prices; ${ids.length} to change`);
  if (!apply) {
    console.log("dry run; --apply to write");
  } else {
    await db.query("BEGIN");
    const u = await db.query(`
      UPDATE prices p SET price_per_100mg_thc = f.ppm,
             weight_g = CASE WHEN f.drop THEN NULL ELSE p.weight_g END,
             weight_source = CASE WHEN f.drop THEN '' ELSE p.weight_source END
        FROM unnest($1::bigint[], $2::int[], $3::numeric[], $4::bool[]) AS f(id, tier, ppm, drop)
       WHERE p.menu_item_id = f.id AND p.tier = f.tier`, [ids, tiers, ppms, drops]);
    const fl = await db.query(`
      UPDATE prices p SET flags = ARRAY(SELECT x FROM unnest(p.flags) x WHERE x !~ '^name says .* g but price is for ')
        FROM menu_items mi
       WHERE mi.id = p.menu_item_id AND mi.product_type IN ('Edibles', 'Drinks')
         AND EXISTS (SELECT 1 FROM unnest(p.flags) x WHERE x ~ '^name says .* g but price is for ')`);
    await db.query("COMMIT");
    console.log(`${u.rowCount} prices updated, ${fl.rowCount} "name says" flags removed; rebuilding automatic flags`);
    await flagPrices(db);
    console.log("done");
  }
} catch (e) {
  await db.query("ROLLBACK").catch(() => {});
  throw e;
} finally {
  db.release();
  await pool.end();
}
