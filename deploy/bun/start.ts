// Starts potHole on minime under Bun: brings the database up to date with db/schema.sql, then by POTHOLE_ROLE
// (PLAN-SCALE.md 1a):
// - web: the gateway (the only port other machines reach; src/lan/proxy.ts) and the server on 127.0.0.1;
// - worker: the timed refreshes (POTHOLE_REFRESH_PARALLEL sources at once, default 3), the backups and the daily
//   accuracy checks;
// - all (the default): both in one process.
// With POTHOLE_OPEN=1 the gateway lets everyone in and asks for the access key only for the owner's changes.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import pg from "pg";
import { sourceLockKey, type IngestSource } from "../../src/ingest/run";
import { startLanProxy } from "../../src/lan/proxy";
import { startBackups } from "./backup";
import { startServer } from "./server";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function migrate() {
  const sql = readFileSync(join(import.meta.dir, "..", "..", "db", "schema.sql"), "utf8");
  let last: unknown;
  for (let i = 0; i < 60; i++) {
    const client = new pg.Client({ connectionString: process.env.DATABASE_URL });
    try {
      await client.connect();
      await client.query(sql);
      await client.end();
      console.log("database is up to date");
      return;
    } catch (e) {
      last = e;
      await client.end().catch(() => undefined);
      await sleep(2000);
    }
  }
  throw new Error(`The database didn't start: ${(last as Error)?.message}`);
}

/**
 * A refresh still marked running whose source lock is free was cut off by a restart (an update). Its area keeps its
 * old last_run_at (and its place in the queue), so it runs again. A refresh another process still runs holds its
 * lock and is left alone.
 */
async function markCutOff() {
  const db = new pg.Client({ connectionString: process.env.DATABASE_URL });
  await db.connect();
  try {
    const { rows } = await db.query<{ source: IngestSource }>(`SELECT DISTINCT source FROM ingest_runs WHERE status = 'running'`);
    for (const { source } of rows) {
      const key = sourceLockKey(source);
      const { rows: [got] } = await db.query<{ ok: boolean }>(`SELECT pg_try_advisory_lock($1) AS ok`, [key]);
      if (!got.ok) continue;
      const r = await db.query(
        `UPDATE ingest_runs SET status = 'failed', finished_at = now(),
                failures = failures || '[{"store": "(whole run)", "error": "The server restarted during the refresh"}]'::jsonb
          WHERE status = 'running' AND source = $1`, [source]);
      await db.query(`SELECT pg_advisory_unlock($1)`, [key]);
      if (r.rowCount) console.log(`${r.rowCount} ${source} refresh(es) cut off by the restart marked failed`);
    }
  } finally {
    await db.end();
  }
}

const role = process.env.POTHOLE_ROLE ?? "all";
if (!["web", "worker", "all"].includes(role)) throw new Error(`POTHOLE_ROLE must be web, worker or all, not ${role}`);
const key = process.env.POTHOLE_ACCESS_KEY;
if (role !== "worker" && (!key || key.length < 16)) throw new Error("POTHOLE_ACCESS_KEY must be set (16 characters or more)");
await migrate();
if (role !== "worker") {
  const port = Number(process.env.PORT || 3000);
  startServer(port);
  startLanProxy({
    port: Number(process.env.GATEWAY_PORT || 8380), targetHost: "127.0.0.1", targetPort: port,
    key: key!, open: process.env.POTHOLE_OPEN === "1", log: console.log,
  });
}
if (role !== "web" && process.env.POTHOLE_SCHEDULER !== "off") {
  await markCutOff();
  const { startScheduler } = await import("../../src/server/scheduler");
  startScheduler({ parallel: Number(process.env.POTHOLE_REFRESH_PARALLEL || 3) });
  console.log(`refreshes: this process runs them (${role})`);
  // A backup after each full round of refreshes (deploy/bun/backup.ts).
  await startBackups();
  // Random accuracy checks, once a day (PLAN-SCALE.md step 4).
  const { startAccuracyChecks } = await import("../../src/server/accuracy");
  startAccuracyChecks();
  // The price trend, each finished day, and WeedBuddy's medians to check against, each week.
  const { startPriceIndex } = await import("../../src/server/price-index");
  startPriceIndex();
  // Flock Finder's suspected camera spots, a new snapshot each week.
  const { startSuspectedCameras } = await import("../../src/server/suspected-cameras");
  startSuspectedCameras();
}
