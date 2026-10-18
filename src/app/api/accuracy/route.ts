// Random accuracy checks (src/server/accuracy.ts): each source's score over the last 7 days and the latest checks.
import { connection } from "next/server";
import { pool } from "@/lib/db";

export async function GET() {
  await connection();
  const scores = await pool.query(
    `SELECT source, kind, count(*)::int AS checks, round(avg(score), 1)::float8 AS score,
            sum(missing)::int AS missing, sum(extra)::int AS extra, sum(price_diff)::int AS price_diff
       FROM accuracy_checks WHERE checked_at > now() - interval '7 days' AND score IS NOT NULL
      GROUP BY source, kind ORDER BY kind, source`);
  const checks = await pool.query(
    `SELECT id, checked_at, kind, source, label, matched, missing, extra, price_diff, changed, score::float8, samples
       FROM accuracy_checks ORDER BY checked_at DESC LIMIT 22`);
  return Response.json({ scores: scores.rows, checks: checks.rows });
}
