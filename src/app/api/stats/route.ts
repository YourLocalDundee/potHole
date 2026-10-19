// Reports: median prices by state and city, day-of-week price patterns, each state's program,
// and recent store openings, closings and changes.
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { PROGRAMS, PROGRAMS_AS_OF } from "@/lib/programs";
import { STATES } from "@/lib/states";
import { cachedReport } from "@/server/report-cache";

// Sizes compared in the median table.
const SIZES = `(VALUES ('Flower', 1), ('Flower', 3.5), ('Flower', 7), ('Flower', 14), ('Flower', 28),
  ('Pre-rolls', 1), ('Concentrates', 1), ('Vape Pens', 0.5), ('Vape Pens', 1))`;

export async function GET() {
  await connection();
  // The medians and patterns read every price, so they're kept for 6 hours (src/server/report-cache.ts).
  const slow = await cachedReport("stats", 6 * 3600000, async () => {
    const medians = await pool.query(
      `WITH s(product_type, weight_g) AS ${SIZES}
       SELECT st.state, COALESCE(st.city, '') AS city, mi.product_type, p.weight_g::float8,
              round(percentile_cont(0.5) WITHIN GROUP (ORDER BY p.price_per_g)::numeric, 2)::float8 AS median_ppg,
              count(*)::int AS prices, count(DISTINCT st.id)::int AS stores,
              GROUPING(st.city)::int AS state_total
         FROM prices p
         JOIN menu_items mi ON mi.id = p.menu_item_id AND mi.removed_at IS NULL
         JOIN stores st ON st.id = mi.store_id
         JOIN s ON s.product_type = mi.product_type AND abs(p.weight_g - s.weight_g) < 0.01
        WHERE p.price_per_g IS NOT NULL AND p.auto_flags = '{}' AND p.hidden_by_report IS NULL
        GROUP BY GROUPING SETS ((st.state, mi.product_type, p.weight_g), (st.state, st.city, mi.product_type, p.weight_g))
       HAVING count(*) >= 3
        ORDER BY st.state, state_total DESC, city, mi.product_type, p.weight_g`,
    );

    // Price changes by local day of the week: how many prices dropped or rose, and sales that started.
    const weekdays = await pool.query(
      `WITH h AS (
         SELECT h.*, lag(h.price) OVER w AS prev_price, lag(h.on_sale) OVER w AS prev_sale,
                extract(dow FROM h.observed_at AT TIME ZONE COALESCE(st.timezone, 'America/Chicago'))::int AS dow
           FROM price_history h
           JOIN menu_items mi ON mi.source = h.source AND mi.source_item_id = h.source_item_id
           JOIN stores st ON st.id = mi.store_id
         WINDOW w AS (PARTITION BY h.source, h.source_item_id, h.tier ORDER BY h.observed_at))
       SELECT dow, count(*) FILTER (WHERE price < prev_price)::int AS drops,
              count(*) FILTER (WHERE price > prev_price)::int AS rises,
              count(*) FILTER (WHERE on_sale AND prev_sale IS NOT TRUE AND prev_price IS NOT NULL)::int AS sales_started,
              round(avg((price - prev_price) / NULLIF(prev_price, 0) * 100) FILTER (WHERE price <> prev_price), 1)::float8 AS avg_change_pct
         FROM h WHERE prev_price IS NOT NULL
        GROUP BY dow ORDER BY dow`,
    );
    const tracked = await pool.query<{ since: string | null; changes: number }>(
      `SELECT min(observed_at) AS since, count(*) FILTER (WHERE price <> prev)::int AS changes
         FROM (SELECT observed_at, price, lag(price) OVER (PARTITION BY source, source_item_id, tier ORDER BY observed_at) AS prev
                 FROM price_history) h`);
    return { medians: medians.rows, weekdays: weekdays.rows, tracking: tracked.rows[0], builtAt: new Date().toISOString() };
  });

  const events = await pool.query(
    `SELECT e.kind, e.detail, e.at, st.id AS store_id, st.name AS store_name, st.city
       FROM store_events e JOIN stores st ON st.id = e.store_id ORDER BY e.at DESC LIMIT 100`,
  );
  const storesByState = await pool.query<{ state: string; n: number }>(
    `SELECT state, count(*)::int AS n FROM stores WHERE state IS NOT NULL GROUP BY state`);
  const loaded = new Map(storesByState.rows.map((r) => [r.state, r.n]));

  return Response.json({
    ...slow,
    events: events.rows,
    programs: {
      asOf: PROGRAMS_AS_OF,
      states: STATES.map((s) => ({ ...s, ...(PROGRAMS[s.code] ?? { program: "none" }), stores: loaded.get(s.code) ?? 0 })),
    },
  });
}
