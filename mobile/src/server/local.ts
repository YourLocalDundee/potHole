// The phone's own mode: its database and its own menu refreshes. With minime set up in Settings it starts
// only when the phone first needs it (minime down), since the database takes several seconds and a lot of
// memory to open (PLAN-NO-NODE.md, "Phone backup", item 2).
import { setSchedulerGate, startScheduler } from "@/server/scheduler";
import { enableOfflineRouting } from "@/server/offline-routing";
import { openDatabase, pool } from "./db";
import { usingOwnData } from "./remote";

let started: Promise<void> | null = null;

export function startLocal(progress?: (line: string) => void): Promise<void> {
  started ??= (async () => {
    await openDatabase(progress);
    // Each refresh keeps a copy of every menu for the day; the phone keeps a week of them.
    await pool.query(`DELETE FROM menu_snapshots WHERE day < current_date - 7`).catch(() => undefined);
    // Nothing is refreshing yet: a refresh still marked running was cut off when Android closed the app.
    await pool.query(`UPDATE ingest_runs SET status = 'failed', finished_at = now(),
                             failures = failures || '[{"store": "(whole run)", "error": "The app was closed during the refresh"}]'::jsonb
                       WHERE status = 'running'`).catch(() => undefined);
    // The phone refreshes its own menus only while it's using its own data.
    setSchedulerGate(usingOwnData);
    startScheduler();
    // With no routing server reachable, trips use the kept areas' drive times.
    enableOfflineRouting();
  })();
  started.catch(() => { started = null; });
  return started;
}
