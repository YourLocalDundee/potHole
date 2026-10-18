// A quick "is this server up, and are its menus fresh" for the phone app, which uses its own data when
// minime is down or its last refresh is old (PLAN-NO-NODE.md, "Phone backup").
import { pool } from "@/lib/db";
import { serverError } from "@/server/errors";

export async function GET() {
  try {
    const { rows: [r] } = await pool.query<{ last_refresh: string | null }>(
      `SELECT max(finished_at) AS last_refresh FROM ingest_runs WHERE status IN ('ok', 'partial')`);
    return Response.json({ ok: true, lastRefresh: r.last_refresh });
  } catch (e) {
    return serverError(e, "Health check");
  }
}
