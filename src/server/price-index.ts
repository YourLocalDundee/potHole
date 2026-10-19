// The price trend (FEATURES.md, 2026-10-19; Joseph: "Number three first"). Once a day the worker works out how the
// prices of the same items moved the day before, by state and category, from price_history (a row only when a price
// changes). Only prices that existed the whole day count, so new stores and states being loaded don't move it. Each
// change counts as a log ratio, averaged over every such price; unchanged prices count as no change. Changes over 3x
// either way are left out as data problems. The Reports screen chains the days into an index (/api/price-index).
// Once a week it also loads WeedBuddy's open dataset of median eighths (github.com/sarmis500-web/cannabis-price-index,
// CC BY 4.0) to check potHole's medians against.
import { pool } from "@/lib/db";
import { politeFetch } from "@/ingest/http";

const ZONE = "America/Chicago";
const WEEKLY_MS = 7 * 24 * 3600000;
const WEEDBUDDY = "https://raw.githubusercontent.com/sarmis500-web/cannabis-price-index/main/data/latest";

const DAY_SQL = `
WITH b AS (SELECT ($1::date)::timestamp AT TIME ZONE '${ZONE}' AS t0, ($1::date + 1)::timestamp AT TIME ZONE '${ZONE}' AS t1),
d AS (
  SELECT DISTINCT ON (h.source, h.source_item_id, h.tier) h.source, h.source_item_id, h.tier, h.weight_g, h.price,
         h.original_price, h.on_sale
    FROM price_history h, b WHERE h.observed_at >= b.t0 AND h.observed_at < b.t1
   ORDER BY h.source, h.source_item_id, h.tier, h.observed_at DESC),
ch AS (
  SELECT d.source, d.source_item_id, d.price / p.price AS paid,
         (CASE WHEN d.on_sale AND d.original_price > d.price THEN d.original_price ELSE d.price END) /
           (CASE WHEN p.on_sale AND p.original_price > p.price THEN p.original_price ELSE p.price END) AS shelf
    FROM d, b, LATERAL (SELECT h.price, h.original_price, h.on_sale, h.weight_g FROM price_history h
                         WHERE h.source = d.source AND h.source_item_id = d.source_item_id AND h.tier = d.tier
                           AND h.observed_at < b.t0
                         ORDER BY h.observed_at DESC LIMIT 1) p
   WHERE p.price > 0 AND d.price > 0 AND d.weight_g IS NOT DISTINCT FROM p.weight_g),
r AS (
  SELECT st.state, index_category_of(mi.product_type) AS category, ln(ch.paid) AS lp, ln(ch.shelf) AS ls
    FROM ch JOIN menu_items mi ON mi.source = ch.source AND mi.source_item_id = ch.source_item_id
    JOIN stores st ON st.id = mi.store_id
   WHERE ch.paid BETWEEN 1 / 3.0 AND 3 AND ch.shelf BETWEEN 1 / 3.0 AND 3
     AND st.state IS NOT NULL AND index_category_of(mi.product_type) IS NOT NULL),
c AS (
  SELECT state, category, sum(lp) AS lp, sum(ls) AS ls,
         count(*) FILTER (WHERE lp > 0)::int AS up, count(*) FILTER (WHERE lp < 0)::int AS down
    FROM r GROUP BY GROUPING SETS ((state, category), (state), (category), ())),
a AS (
  SELECT st.state, index_category_of(mi.product_type) AS category, count(*)::int AS n
    FROM prices p JOIN menu_items mi ON mi.id = p.menu_item_id JOIN stores st ON st.id = mi.store_id, b
   WHERE mi.first_seen_at < b.t0 AND (mi.removed_at IS NULL OR mi.removed_at >= b.t1) AND p.price > 0
     AND st.state IS NOT NULL AND index_category_of(mi.product_type) IS NOT NULL
   GROUP BY GROUPING SETS ((st.state, index_category_of(mi.product_type)), (st.state), (index_category_of(mi.product_type)), ()))
INSERT INTO price_index (day, state, category, items, up, down, log_paid, log_shelf)
SELECT $1::date, COALESCE(a.state, 'US'), COALESCE(a.category, 'All'), a.n, COALESCE(c.up, 0), COALESCE(c.down, 0),
       COALESCE(c.lp, 0) / a.n, COALESCE(c.ls, 0) / a.n
  FROM a LEFT JOIN c ON c.state IS NOT DISTINCT FROM a.state AND c.category IS NOT DISTINCT FROM a.category
 WHERE a.n > 0
ON CONFLICT (state, category, day) DO UPDATE SET items = EXCLUDED.items, up = EXCLUDED.up, down = EXCLUDED.down,
  log_paid = EXCLUDED.log_paid, log_shelf = EXCLUDED.log_shelf`;

/** Works out every finished day not done yet (from the day after price history starts to yesterday). */
export async function runPriceIndex(log: (l: string) => void = () => {}) {
  const { rows } = await pool.query<{ day: string }>(
    `SELECT to_char(d, 'YYYY-MM-DD') AS day
       FROM generate_series(
              (SELECT (min(observed_at) AT TIME ZONE '${ZONE}')::date + 1 FROM price_history),
              (now() AT TIME ZONE '${ZONE}')::date - 1, interval '1 day') d
      WHERE NOT EXISTS (SELECT 1 FROM price_index i WHERE i.state = 'US' AND i.category = 'All' AND i.day = d::date)
      ORDER BY d`);
  for (const { day } of rows) {
    const t = Date.now();
    await pool.query(DAY_SQL, [day]);
    const { rows: us } = await pool.query<{ items: number; up: number; down: number; log_paid: number }>(
      `SELECT items, up, down, log_paid FROM price_index WHERE day = $1 AND state = 'US' AND category = 'All'`, [day]);
    const u = us[0];
    log(`price trend: ${day}: ${u ? `${u.items.toLocaleString()} prices, ${u.up} up, ${u.down} down, ` +
      `${((Math.exp(u.log_paid) - 1) * 100).toFixed(2)}%` : "no prices"} (${Math.round((Date.now() - t) / 1000)} s)`);
  }
}

/** A small CSV reader (quoted fields allowed). */
function csv(text: string): Record<string, string>[] {
  const lines = text.trim().split(/\r?\n/).map((l) => {
    const out: string[] = [];
    let cur = "", q = false;
    for (let i = 0; i < l.length; i++) {
      const ch = l[i];
      if (q) {
        if (ch === '"' && l[i + 1] === '"') { cur += '"'; i++; } else if (ch === '"') q = false; else cur += ch;
      } else if (ch === '"') q = true; else if (ch === ",") { out.push(cur); cur = ""; } else cur += ch;
    }
    out.push(cur);
    return out;
  });
  const [head, ...rest] = lines;
  return rest.map((r) => Object.fromEntries(head.map((h, i) => [h, r[i] ?? ""])));
}

/** WeedBuddy's latest state and city medians. Returns a line for the log. */
export async function loadWeedBuddy(): Promise<string> {
  const get = async (f: string) => {
    const res = await politeFetch(`${WEEDBUDDY}/${f}`, {}, 2000);
    if (!res.ok) throw new Error(`${res.status} for ${f}`);
    return csv(await res.text());
  };
  const states = await get("state_medians.csv");
  const cities = await get("city_medians.csv");
  const rows: [string, string, string, string, number, number | null][] = [];
  const num = (s: string) => (s === "" ? null : Number(s));
  for (const r of states) {
    if (num(r.median_eighth_usd)) rows.push([r.date, r.state, "", "3.5 g", Number(r.median_eighth_usd), num(r.flower_price_sample)]);
    if (num(r.median_ounce_usd)) rows.push([r.date, r.state, "", "28 g", Number(r.median_ounce_usd), null]);
  }
  for (const r of cities) {
    if (num(r.median_eighth_usd)) rows.push([r.date, r.state, r.city, "3.5 g", Number(r.median_eighth_usd), num(r.price_sample)]);
  }
  if (!rows.length) return "WeedBuddy: no rows";
  const db = await pool.connect();
  try {
    await db.query("BEGIN");
    await db.query(`DELETE FROM outside_medians WHERE source = 'weedbuddy'`);
    await db.query(
      `INSERT INTO outside_medians (source, as_of, state, city, size, median, sample)
       SELECT 'weedbuddy', (x->>0)::date, x->>1, x->>2, x->>3, (x->>4)::numeric, (x->>5)::int
         FROM jsonb_array_elements($1::jsonb) x ON CONFLICT DO NOTHING`, [JSON.stringify(rows)]);
    await db.query("COMMIT");
  } catch (e) {
    await db.query("ROLLBACK").catch(() => {});
    throw e;
  } finally {
    db.release();
  }
  return `WeedBuddy: ${states.length} states and ${cities.length} cities as of ${states[0]?.date}`;
}

/** In the worker: the trend for each finished day (checked hourly), and WeedBuddy's medians once a week. */
export function startPriceIndex(log: (l: string) => void = console.log) {
  let running = false;
  const tick = async () => {
    if (running) return;
    running = true;
    try {
      await runPriceIndex(log);
      const { rows } = await pool.query<{ at: string | null }>(
        `SELECT max(loaded_at) AS at FROM outside_medians WHERE source = 'weedbuddy'`);
      if (!rows[0].at || Date.now() - Date.parse(rows[0].at) > WEEKLY_MS) log(await loadWeedBuddy());
    } catch (e) {
      log(`price trend: ${(e as Error).message}`);
    } finally {
      running = false;
    }
  };
  setTimeout(() => { void tick(); setInterval(tick, 3600000); }, 5 * 60000);
}
