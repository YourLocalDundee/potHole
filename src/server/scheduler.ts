// Scheduled refresh of menus. Every refresh area (each area you've ingested, listed on the Data screen) is
// refreshed when it's due, with its stores spread out over the configured minutes. Areas someone asked for
// ("Refresh now", "Load stores and menus here") are marked in the database (requested_at) and go first, in the
// order they were asked for. Areas of different sources run side by side, one per source, up to `parallel` at
// once (PLAN-SCALE.md 1a, 1b). How often an area comes due depends on its state: the refresh_schedule view in
// db/schema.sql (1c). After each refresh the saved-search alerts are checked.
//
// On minime this runs in its own process (POTHOLE_ROLE=worker, deploy/bun/start.ts): the web server only marks
// areas and reads progress from the database, so it can restart, or run as several copies, without touching a
// refresh. The phone runs it in the app, one area at a time.
import { pool } from "@/lib/db";
import { pruneCache } from "@/ingest/http";
import { IngestBusyError, runIngest, type IngestArgs, type IngestSource } from "@/ingest/run";
import { SitePausedError } from "@/ingest/http";
import { checkAlerts } from "./alerts";
import { getSettings } from "./settings";

interface SchedulerState {
  started: boolean;
  /** This process's row in refresh_workers. */
  id: string;
  /** Source -> the area it's refreshing in this process. */
  running: Map<string, string>;
  lastError: string | null;
  parallel: number;
  kick: () => void;
}

declare global {
  var __potholeScheduler: SchedulerState | undefined;
}

const TICK_MS = 15000;
const HOUSEKEEPING_MS = 5 * 60000;
// A refresh that failed waits this long before its area is tried again, doubling with each failure in a row up to
// MAX_RETRY_MS (2026-10-19: three Leafly areas failing the same way were retried every 5 minutes, 418 times in a day).
const RETRY_MS = 5 * 60000;
const MAX_RETRY_MS = 6 * 3600000;
const failedInARow = new Map<number, number>();
// The daily menu copies kept (Joseph, 2026-10-17: "keep things 7 Days"; PLAN-SCALE.md 1f).
const SNAPSHOT_DAYS = 7;

let gate: () => boolean = () => true;
// Area -> the earliest time it's tried again (after a failure, or while another process has its source).
const notBefore = new Map<number, number>();
let lastHousekeeping = 0;
let alerts: Promise<unknown> = Promise.resolve();

/** The phone app keeps its own refreshes off while it gets its menus from minime. */
/**
 * Holds back new refreshes while `why` is set (the 24-hour backup waits for the running ones to finish, so it never
 * copies a state halfway through; Joseph, 2026-10-18). Running refreshes carry on. Null lets them start again.
 */
let held: string | null = null;
export function holdRefreshes(why: string | null) {
  held = why;
  if (!why) globalThis.__potholeScheduler?.kick();
}

export function setSchedulerGate(fn: () => boolean) {
  gate = fn;
}

/**
 * Marks areas to refresh as soon as their source is free, in this order (Dutchie, Weedmaps, Jane, then Leafly for
 * "Load stores and menus here"). An area already waiting keeps its place. `busy`: the first area's source is refreshing now,
 * so it waits its turn.
 */
export async function requestRefresh(ids: number[]): Promise<{ busy: boolean }> {
  for (const id of ids) {
    await pool.query(`UPDATE refresh_areas SET requested_at = COALESCE(requested_at, clock_timestamp()) WHERE id = $1`, [id]);
  }
  const { rows } = await pool.query<{ busy: boolean }>(
    `SELECT EXISTS (SELECT 1 FROM ingest_runs
                     WHERE status = 'running' AND source = (SELECT source FROM refresh_areas WHERE id = $1)) AS busy`,
    [ids[0]],
  );
  globalThis.__potholeScheduler?.kick();
  return { busy: !!rows[0]?.busy };
}

/** For the Data screen: whether anything runs the refreshes, what's refreshing (any process), and the last error. */
export async function schedulerStatus(): Promise<{
  started: boolean; running: string | null; lastError: string | null; held: string | null;
}> {
  const local = globalThis.__potholeScheduler;
  const { rows: [w] } = await pool.query<{ seen: boolean | null; last_error: string | null; held: string | null }>(
    `SELECT bool_or(seen_at > now() - interval '2 minutes') AS seen,
            (SELECT last_error FROM refresh_workers ORDER BY seen_at DESC LIMIT 1) AS last_error,
            (SELECT held FROM refresh_workers WHERE seen_at > now() - interval '2 minutes' AND held IS NOT NULL
              ORDER BY seen_at DESC LIMIT 1) AS held
       FROM refresh_workers`,
  );
  const { rows: runs } = await pool.query<{ source: string; args: unknown }>(
    `SELECT source, args FROM ingest_runs WHERE status = 'running' ORDER BY started_at`,
  );
  return {
    started: !!local?.started || !!w?.seen,
    running: runs.length ? runs.map((r) => `${r.source} ${JSON.stringify(r.args)}`).join("; ") : null,
    lastError: local ? local.lastError : w?.last_error ?? null,
    held: held ?? w?.held ?? null,
  };
}

async function refreshArea(state: SchedulerState, id: number, requested: boolean) {
  const { rows } = await pool.query<{
    source: IngestSource; args: IngestArgs; last_run_at: string | null; hours: number; pass_hours: number | null;
  }>(
    `SELECT a.source, a.args, a.last_run_at, s.hours::float8 AS hours,
            extract(epoch FROM now() - a.pass_requested_at)::float8 / 3600 AS pass_hours
       FROM refresh_areas a JOIN refresh_schedule s ON s.id = a.id WHERE a.id = $1`, [id]);
  const area = rows[0];
  if (!area) return; // removed meanwhile
  const settings = await getSettings();
  try {
    await runIngest({
      source: area.source, args: area.args, trigger: requested ? "manual" : "schedule",
      // An area's first load, or one somebody is waiting for, isn't spread out.
      spreadMinutes: !requested && area.pass_hours === null && area.last_run_at ? settings.spreadMinutes : 0,
      // Stores another area (or this one, cut off) already got are skipped: on a scheduled pass, those got within this
      // area's own interval less an hour; when someone asked for the refresh, only those got in the last hour; in a
      // whole-US refresh, only those got since it started.
      skipGotWithinHours: requested ? 1
        : area.pass_hours !== null ? Math.max(1 / 60, area.pass_hours)
        : Math.max(1, area.hours - 1),
    });
    await pool.query(
      `UPDATE refresh_areas SET last_run_at = now(), requested_at = NULL, pass_requested_at = NULL WHERE id = $1`, [id]);
    notBefore.delete(id);
    failedInARow.delete(id);
    state.lastError = null;
    alerts = alerts.then(checkAlerts).catch(() => undefined);
  } catch (e) {
    // Busy: another process (or `npm run ingest`) has this source. The area keeps its place and runs after it.
    if (e instanceof IngestBusyError) {
      notBefore.set(id, Date.now() + TICK_MS);
      return;
    }
    // Its site is refusing: the area keeps its place (and a request stays queued) until the pause ends.
    if (e instanceof SitePausedError) {
      notBefore.set(id, e.until);
      throw e;
    }
    const n = (failedInARow.get(id) ?? 0) + 1;
    failedInARow.set(id, n);
    notBefore.set(id, Date.now() + Math.min(RETRY_MS * 2 ** (n - 1), MAX_RETRY_MS));
    await pool.query(`UPDATE refresh_areas SET requested_at = NULL WHERE id = $1`, [id]).catch(() => undefined);
    throw e;
  }
}

async function tick(state: SchedulerState) {
  await pool.query(
    `INSERT INTO refresh_workers (id, seen_at, last_error, held) VALUES ($1, now(), $2, $3)
     ON CONFLICT (id) DO UPDATE SET seen_at = now(), last_error = EXCLUDED.last_error, held = EXCLUDED.held`,
    [state.id, state.lastError, held],
  );
  if (Date.now() - lastHousekeeping > HOUSEKEEPING_MS) {
    lastHousekeeping = Date.now();
    await pool.query(`DELETE FROM refresh_workers WHERE seen_at < now() - interval '1 day'`);
    await pool.query(`DELETE FROM menu_snapshots WHERE day < current_date - ${SNAPSHOT_DAYS}`);
    await pruneCache(48);
  }
  // Each area's state, for its refresh tier: its inState, the middle of its box (which can be a lake, as Michigan's is),
  // or Leafly's and OMMA's state name.
  await pool.query(
    `UPDATE refresh_areas a SET state = COALESCE(
       upper(a.args->>'inState'),
       (SELECT s.stusps FROM states s WHERE a.args ? 'bbox' AND ST_Contains(s.geom, ST_SetSRID(ST_MakePoint(
          (split_part(a.args->>'bbox', ',', 2)::float8 + split_part(a.args->>'bbox', ',', 4)::float8) / 2,
          (split_part(a.args->>'bbox', ',', 1)::float8 + split_part(a.args->>'bbox', ',', 3)::float8) / 2), 4326)) LIMIT 1),
       (SELECT s.stusps FROM states s WHERE lower(replace(s.name, ' ', '-')) = lower(a.args->>'state') LIMIT 1))
      WHERE a.state IS NULL`,
  );
  if (!gate() || held || state.running.size >= state.parallel) return;
  const settings = await getSettings();
  const { rows } = await pool.query<{ id: number; source: string; requested: boolean }>(
    `SELECT a.id, a.source, a.requested_at IS NOT NULL AS requested
       FROM refresh_areas a JOIN refresh_schedule s ON s.id = a.id
      WHERE (a.requested_at IS NOT NULL
             OR ($1 AND a.enabled AND (a.last_run_at IS NULL OR a.last_run_at < now() - s.hours * interval '1 hour'
                                      OR a.pass_requested_at IS NOT NULL)))
        -- "Load stores and menus here" asks for Dutchie, Weedmaps, Jane, then Leafly: an area waits for the same place's earlier ones.
        -- A source resting after refusals (2e) waits.
        AND NOT EXISTS (SELECT 1 FROM source_pauses p WHERE p.source = a.source AND p.until > now())
        AND NOT EXISTS (SELECT 1 FROM refresh_areas b
                         WHERE b.id <> a.id AND b.args = a.args AND b.requested_at IS NOT NULL
                           AND (a.requested_at IS NULL OR b.requested_at < a.requested_at))
      -- Asked for first, then Joseph's states (so loading the rest of the US doesn't hold up their 12-hour refreshes),
      -- then due areas in a state someone is searching now ("it needs to refresh when they actually get on it"), then
      -- the longest waiting. A whole-US refresh's areas count as due, so they come after those.
      ORDER BY a.requested_at NULLS LAST, s.core DESC, s.recent DESC, a.last_run_at NULLS FIRST`,
    [settings.scheduleEnabled],
  );
  for (const r of rows) {
    if (state.running.size >= state.parallel) break;
    if (state.running.has(r.source) || Date.now() < (notBefore.get(r.id) ?? 0)) continue;
    state.running.set(r.source, String(r.id));
    refreshArea(state, r.id, r.requested)
      .catch((e) => { state.lastError = (e as Error).message; })
      .finally(() => {
        state.running.delete(r.source);
        state.kick(); // the next area, without waiting for the tick
      });
  }
}

/** Starts the scheduler once per process. `parallel`: how many sources may refresh at once (the phone: 1). */
export function startScheduler(opts: { parallel?: number } = {}) {
  if (globalThis.__potholeScheduler?.started) return;
  let ticking = false;
  const state: SchedulerState = {
    started: true,
    id: `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`,
    running: new Map(),
    lastError: null,
    parallel: Math.max(1, Math.floor(opts.parallel ?? 1)),
    kick: () => {
      if (ticking) return;
      ticking = true;
      tick(state)
        .catch((e) => { state.lastError = (e as Error).message; })
        .finally(() => { ticking = false; });
    },
  };
  globalThis.__potholeScheduler = state;
  setTimeout(state.kick, 30000);
  setInterval(state.kick, TICK_MS);
}
