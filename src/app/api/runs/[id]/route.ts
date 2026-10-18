// One ingest run's report: counts, failures and the log.
import { pool } from "@/lib/db";

export async function GET(_req: Request, ctx: RouteContext<"/api/runs/[id]">) {
  const { rows } = await pool.query(`SELECT * FROM ingest_runs WHERE id = $1`, [Number((await ctx.params).id)]);
  if (!rows[0]) return Response.json({ error: "not found" }, { status: 404 });
  return Response.json({ run: rows[0] });
}
