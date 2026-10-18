// First-run setup. GET: what's loaded. POST {action: "load-states"}: load the state outlines.
// POST {action: "starter-areas"}: add the northeast Oklahoma test areas to the refresh list (the
// scheduler, or "Refresh now" on the Data screen, then pulls them).
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { argsKey } from "@/ingest/run";
import { loadStates, setupStatus, STARTER_AREAS } from "@/server/setup";

export async function GET() {
  await connection();
  return Response.json({ status: await setupStatus(), starterAreas: STARTER_AREAS });
}

export async function POST(req: Request) {
  const body = (await req.json().catch(() => null)) as { action?: string } | null;
  if (body?.action === "load-states") {
    try {
      const n = await loadStates();
      return Response.json({ ok: true, states: n });
    } catch (e) {
      return Response.json({ error: (e as Error).message }, { status: 502 });
    }
  }
  if (body?.action === "starter-areas") {
    for (const a of STARTER_AREAS) {
      await pool.query(
        `INSERT INTO refresh_areas (source, args) VALUES ($1, $2) ON CONFLICT (source, args) DO NOTHING`,
        [a.source, argsKey(a.args)],
      );
    }
    return Response.json({ ok: true });
  }
  return Response.json({ error: "unknown action" }, { status: 400 });
}
