// Recomputes every stored item's product key and name parts with the current rules, without
// fetching menus again. Run it after changing how product keys are made:
//   npm run rekey
import { pool } from "../src/lib/db";
import { BrandFinder, productKey, splitName } from "../src/lib/products";

async function main() {
  const { rows: brandRows } = await pool.query<{ brand: string }>(
    `SELECT brand FROM menu_items WHERE brand IS NOT NULL AND removed_at IS NULL
      GROUP BY brand HAVING count(DISTINCT store_id) >= 2`);
  const brands = new BrandFinder(brandRows.map((r) => r.brand));
  const { rows } = await pool.query<{ id: string; name: string; brand: string | null; product_type: string; thc_mg: string | null; product_key: string | null }>(
    `SELECT id, name, brand, product_type, thc_mg, product_key FROM menu_items`);
  const changed: { id: string; key: string; parts: unknown }[] = [];
  for (const r of rows) {
    const keyBrand = r.brand ?? brands.find(r.name);
    const key = productKey(r.name, keyBrand, r.product_type ?? "Other", r.thc_mg === null ? null : Number(r.thc_mg));
    if (key !== r.product_key) changed.push({ id: r.id, key, parts: splitName(r.name, keyBrand, r.product_type) });
  }
  for (let i = 0; i < changed.length; i += 2000) {
    const batch = changed.slice(i, i + 2000);
    await pool.query(
      `UPDATE menu_items mi SET product_key = x.key, name_parts = x.parts
         FROM jsonb_to_recordset($1::jsonb) AS x(id bigint, key text, parts jsonb) WHERE mi.id = x.id`,
      [JSON.stringify(batch)],
    );
  }
  console.log(`${changed.length} of ${rows.length} items got a new product key (${brandRows.length} known brands)`);
}

main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => pool.end());
