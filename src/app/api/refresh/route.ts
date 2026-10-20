// The refresh schedule. GET: areas, scheduler state and recent runs. POST {areaId} or {areaIds}: refresh areas
// as soon as their source is free (marked in the database; whichever process runs the refreshes takes them first,
// src/server/scheduler.ts). POST {source, args}: add an area. PATCH {id, enabled?, everyHours?}: change one.
// DELETE ?id=: remove one.
import { z } from "zod";
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { argsKey, parseBbox } from "@/ingest/run";
import { REGISTRY_STATES } from "@/ingest/registry";
import { requestRefresh, schedulerStatus } from "@/server/scheduler";

export async function GET() {
  await connection();
  const areas = await pool.query(
    `SELECT a.id, a.source, a.args, a.every_hours::float8, a.enabled, a.last_run_at, a.requested_at, a.state,
            s.hours::float8 AS due_hours, s.core, s.used,
            a.last_run_at + s.hours * interval '1 hour' AS next_run_at,
            -- How long its last finished refresh took, for the queue's time estimate (PLAN-SCALE.md step 5).
            (SELECT extract(epoch FROM r.finished_at - r.started_at)::float8 / 60 FROM ingest_runs r
              WHERE r.source = a.source AND r.args = a.args AND r.status IN ('ok', 'partial')
              ORDER BY r.id DESC LIMIT 1) AS last_minutes
       FROM refresh_areas a JOIN refresh_schedule s ON s.id = a.id ORDER BY a.id`,
  );
  const runs = await pool.query(
    `SELECT id, source, args, trigger, started_at, finished_at, status, stores_total, stores_ok, stores_kept,
            stores_failed, items, jsonb_array_length(failures) AS failure_count
       FROM ingest_runs ORDER BY started_at DESC LIMIT 30`,
  );
  const stats = await pool.query(
    `SELECT (SELECT count(*)::int FROM stores) AS stores,
            (SELECT count(*)::int FROM menu_items WHERE removed_at IS NULL) AS items,
            (SELECT max(menu_fetched_at) FROM store_sources) AS newest_menu,
            (SELECT min(menu_fetched_at) FROM store_sources WHERE menu_fetched_at IS NOT NULL) AS oldest_menu`,
  );
  const pauses = await pool.query(`SELECT source, until, reason FROM source_pauses WHERE until > now() ORDER BY until`);
  const pass = await pool.query<{ left: number; started: string | null }>(
    `SELECT count(*)::int AS left, min(pass_requested_at) AS started FROM refresh_areas WHERE pass_requested_at IS NOT NULL`);
  return Response.json({
    areas: areas.rows, runs: runs.rows, scheduler: await schedulerStatus(), stats: stats.rows[0], pauses: pauses.rows,
    wholeUsPass: pass.rows[0].left ? pass.rows[0] : null,
  });
}

const Add = z.object({
  source: z.enum(["weedmaps", "dutchie", "jane", "websites", "leafly", "omma", "registry"]),
  args: z.object({
    bbox: z.string().optional(),
    state: z.string().optional(),
    towns: z.string().optional(),
    inState: z.string().length(2).optional(),
    noMenus: z.boolean().optional(),
  }),
  everyHours: z.number().min(1).max(24 * 30).default(12),
});

export async function POST(req: Request) {
  const body = await req.json().catch(() => null);
  // Several areas, one after another (the Search screen's "Load stores and menus here": Dutchie, Weedmaps, Jane, then Leafly).
  if (body && Array.isArray(body.areaIds) && body.areaIds.length && body.areaIds.every(Number.isInteger)) {
    // Queued: the first area's source is refreshing another area now, so these run right after it.
    const { busy } = await requestRefresh(body.areaIds as number[]);
    return Response.json({ started: !busy, queued: busy });
  }
  if (body && Number.isInteger(body.areaId)) {
    // Runs in the background; the Data screen polls GET for progress.
    const { busy } = await requestRefresh([body.areaId]);
    return Response.json({ started: !busy, queued: busy });
  }
  const parsed = Add.safeParse(body);
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const a = parsed.data;
  if (["weedmaps", "dutchie", "jane", "websites"].includes(a.source)) {
    try {
      parseBbox(a.args.bbox ?? "");
    } catch (e) {
      return Response.json({ error: (e as Error).message }, { status: 400 });
    }
  } else if (a.source === "registry") {
    if (!(REGISTRY_STATES as readonly string[]).includes((a.args.inState ?? "").toUpperCase())) {
      return Response.json({ error: `State license lists: ${REGISTRY_STATES.join(", ")} so far` }, { status: 400 });
    }
  } else if (a.source === "omma") {
    if ((a.args.state ?? "").toLowerCase() !== "oklahoma") {
      return Response.json({ error: "OMMA covers Oklahoma only" }, { status: 400 });
    }
  } else if (a.args.bbox) {
    try {
      parseBbox(a.args.bbox); // Leafly in a box: the states it touches, kept to the box
    } catch (e) {
      return Response.json({ error: (e as Error).message }, { status: 400 });
    }
  } else if (!a.args.state || (!a.args.towns && !a.args.inState)) {
    return Response.json({ error: "Leafly needs a state, and towns or inState for the whole state, or a bbox" }, { status: 400 });
  }
  const { rows } = await pool.query<{ id: number }>(
    `INSERT INTO refresh_areas (source, args, every_hours) VALUES ($1, $2, $3)
     ON CONFLICT (source, args) DO UPDATE SET every_hours = EXCLUDED.every_hours, enabled = true RETURNING id`,
    [a.source, argsKey(a.args), a.everyHours],
  );
  return Response.json({ id: rows[0].id });
}

const Patch = z.object({ id: z.number().int(), enabled: z.boolean().optional(), everyHours: z.number().min(1).optional() });

export async function PATCH(req: Request) {
  const parsed = Patch.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const p = parsed.data;
  await pool.query(
    `UPDATE refresh_areas SET enabled = COALESCE($2, enabled), every_hours = COALESCE($3, every_hours) WHERE id = $1`,
    [p.id, p.enabled ?? null, p.everyHours ?? null],
  );
  return Response.json({ ok: true });
}

export async function DELETE(req: Request) {
  const id = Number(new URL(req.url).searchParams.get("id"));
  await pool.query(`DELETE FROM refresh_areas WHERE id = $1`, [id]);
  return Response.json({ ok: true });
}
