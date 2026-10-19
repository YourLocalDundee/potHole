// Slow reports kept in the database (report_cache), so the Reports screen answers at once: the medians over every
// price and the day-of-week patterns over all price history took over a minute once the whole US was loaded
// (2026-10-19). A report older than its age is still returned, and rebuilt in the background for the next visit.
import { pool } from "@/lib/db";

const building = new Map<string, Promise<unknown>>();

export async function cachedReport<T>(key: string, maxAgeMs: number, build: () => Promise<T>): Promise<T> {
  const run = () => {
    let p = building.get(key) as Promise<T> | undefined;
    if (!p) {
      p = build().then(async (body) => {
        await pool.query(
          `INSERT INTO report_cache (key, body, built_at) VALUES ($1, $2, now())
           ON CONFLICT (key) DO UPDATE SET body = EXCLUDED.body, built_at = now()`, [key, JSON.stringify(body)]);
        return body;
      }).finally(() => building.delete(key));
      building.set(key, p);
    }
    return p;
  };
  const { rows } = await pool.query<{ body: T; built_at: string }>(`SELECT body, built_at FROM report_cache WHERE key = $1`, [key]);
  if (!rows[0]) return run();
  if (Date.now() - Date.parse(rows[0].built_at) > maxAgeMs) run().catch(() => {});
  return rows[0].body;
}
