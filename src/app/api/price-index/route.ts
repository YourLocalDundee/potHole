// The price trend for the Reports screen (src/server/price-index.ts builds it): for one state (or US), each category's
// index by day (100 on the day before the first), changes over 7 and 30 days and since the start, and potHole's median
// eighth against WeedBuddy's published one where WeedBuddy has the state.
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { cachedReport } from "@/server/report-cache";

interface Row { day: string; category: string; items: number; up: number; down: number; log_paid: number; log_shelf: number }

const pct = (log: number) => Math.round((Math.exp(log) - 1) * 1000) / 10;
const dayBefore = (d: string) => new Date(Date.parse(`${d}T12:00:00Z`) - 86400000).toISOString().slice(0, 10);

// The comparison reads every eighth in WeedBuddy's states, so it's kept for 6 hours (src/server/report-cache.ts).
async function compare() {
  // WeedBuddy's rules: recreational menus, an eighth between $8 and $120, at least 50 prices for a state and 15 for a city.
  const { rows } = await pool.query(
    `WITH o AS (SELECT state, city, median::float8 AS theirs, sample, as_of FROM outside_medians
                 WHERE source = 'weedbuddy' AND size = '3.5 g'),
     ours AS (
       SELECT st.state, COALESCE(lower(st.city), '') AS city, GROUPING(lower(st.city)) AS whole,
              percentile_cont(0.5) WITHIN GROUP (ORDER BY p.price)::float8 AS ours,
              count(*)::int AS prices, count(DISTINCT st.id)::int AS stores
         FROM prices p
         JOIN menu_items mi ON mi.id = p.menu_item_id AND mi.removed_at IS NULL
         JOIN stores st ON st.id = mi.store_id
        WHERE mi.product_type = 'Flower' AND abs(p.weight_g - 3.5) < 0.01 AND p.price BETWEEN 8 AND 120
          AND p.auto_flags = '{}' AND p.hidden_by_report IS NULL AND mi.license_type IS DISTINCT FROM 'medical'
          AND st.state IN (SELECT state FROM o)
        GROUP BY GROUPING SETS ((st.state), (st.state, lower(st.city))))
     SELECT o.state, o.city, o.theirs, o.sample, to_char(o.as_of, 'YYYY-MM-DD') AS as_of,
            ours.ours, ours.prices, ours.stores
       FROM o JOIN ours ON ours.state = o.state
        AND ((o.city = '' AND ours.whole = 1) OR (o.city <> '' AND ours.whole = 0 AND ours.city = lower(o.city)))
      WHERE ours.prices >= CASE WHEN o.city = '' THEN 50 ELSE 15 END
      ORDER BY o.state, o.city <> '', ours.prices DESC`);
  return rows;
}

export async function GET(req: Request) {
  await connection();
  const state = (new URL(req.url).searchParams.get("state") ?? "US").toUpperCase();
  const { rows: states } = await pool.query<{ state: string }>(
    `SELECT state FROM price_index
      WHERE category = 'All' AND day = (SELECT max(day) FROM price_index) ORDER BY state <> 'US', items DESC`);
  const { rows } = await pool.query<Row>(
    `SELECT to_char(day, 'YYYY-MM-DD') AS day, category, items, up, down, log_paid, log_shelf
       FROM price_index WHERE state = $1 ORDER BY category, day`, [state]);
  const byCat = new Map<string, Row[]>();
  for (const r of rows) byCat.set(r.category, [...(byCat.get(r.category) ?? []), r]);
  const sum = (rs: Row[], k: "log_paid" | "log_shelf") => rs.reduce((a, r) => a + r[k], 0);
  const categories = [...byCat].map(([category, rs]) => {
    let paid = 0, shelf = 0;
    const last7 = rs.slice(-7), last30 = rs.slice(-30);
    return {
      category,
      items: rs[rs.length - 1].items,
      // 100 on the day before the first.
      points: [{ day: dayBefore(rs[0].day), paid: 100, shelf: 100 }, ...rs.map((r) => {
        paid += r.log_paid;
        shelf += r.log_shelf;
        return { day: r.day, paid: Math.round(10000 * Math.exp(paid)) / 100, shelf: Math.round(10000 * Math.exp(shelf)) / 100 };
      })],
      change7: pct(sum(last7, "log_paid")), change30: pct(sum(last30, "log_paid")), sinceStart: pct(sum(rs, "log_paid")),
      shelfSinceStart: pct(sum(rs, "log_shelf")),
      up7: last7.reduce((a, r) => a + r.up, 0), down7: last7.reduce((a, r) => a + r.down, 0),
    };
  }).sort((a, b) => (a.category === "All" ? -1 : b.category === "All" ? 1 : b.items - a.items));
  return Response.json({
    state, states: states.map((s) => s.state), start: rows[0] ? dayBefore(rows[0].day) : null, categories, weedbuddy: await cachedReport("weedbuddy-compare", 6 * 3600000, compare),
  });
}
