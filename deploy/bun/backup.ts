// Database backups on minime every 24 hours (Joseph, 2026-10-18): "back up at the 24-hour mark whether or not something
// is being refreshed. If something is being refreshed let that state finish then do the backup pause the other things
// ... so it's a full backup ... then continue everything else". At the mark, no new refresh starts; the running ones
// finish their state; then pg_dump runs and the refreshes carry on. The dump goes to POTHOLE_BACKUP_DIR (minime's media
// drive); a failed backup is tried again every 30 minutes until it works (Joseph, 2026-10-17), with the refreshes
// running in between. The PC then copies the newest one (deploy/pc/pull-backup.ps1). Off when POTHOLE_BACKUP_DIR isn't
// set.
import { readdir, rename, rm, stat } from "node:fs/promises";
import { join } from "node:path";
import { pool } from "../../src/lib/db";
import { holdRefreshes } from "../../src/server/scheduler";

const DIR = process.env.POTHOLE_BACKUP_DIR;
const KEEP = 7; // a week at one a day
const EVERY_MS = 24 * 3600000;
const CHECK_MS = 5 * 60000;
const RETRY_MS = 30 * 60000;

let lastBackupAt = 0;
let retryAt = 0;
let running = false;

// File names in Joseph's time zone (minime's containers run on UTC), e.g. pothole-2026-10-17-1240.dump.
const TZ = process.env.POTHOLE_BACKUP_TZ ?? "America/Chicago";
const stamp = (d: Date) => d.toLocaleString("sv-SE", { timeZone: TZ, hour12: false })
  .slice(0, 16).replace(" ", "-").replace(":", "");

async function backups(): Promise<{ name: string; mtime: number }[]> {
  const names = (await readdir(DIR!)).filter((n) => /^pothole-.*\.dump$/.test(n));
  const out = await Promise.all(names.map(async (name) => ({ name, mtime: (await stat(join(DIR!, name))).mtimeMs })));
  return out.sort((a, b) => b.mtime - a.mtime);
}

async function backUp(): Promise<void> {
  const file = join(DIR!, `pothole-${stamp(new Date())}.dump`);
  const proc = Bun.spawn(["pg_dump", "--format=custom", "--file", `${file}.part`, process.env.DATABASE_URL!], {
    stdout: "ignore", stderr: "pipe",
  });
  const err = await new Response(proc.stderr).text();
  if ((await proc.exited) !== 0) {
    await rm(`${file}.part`, { force: true });
    throw new Error(err.trim().split("\n")[0] || "pg_dump failed");
  }
  await rename(`${file}.part`, file);
  for (const old of (await backups()).slice(KEEP)) await rm(join(DIR!, old.name), { force: true });
  console.log(`backup: saved ${file} (${((await stat(file)).size / 1048576).toFixed(1)} MB)`);
}

async function check() {
  if (running || Date.now() < retryAt || Date.now() - lastBackupAt < EVERY_MS) return;
  // The mark has passed: no new refreshes, and wait for the running ones to finish their state.
  const { rows: [r] } = await pool.query<{ n: number; what: string | null }>(
    `SELECT count(*)::int AS n, string_agg(source || ' ' || COALESCE(args->>'inState', args->>'state', 'area'), ', ') AS what
       FROM ingest_runs WHERE status = 'running'`);
  if (r.n > 0) {
    holdRefreshes(`Backup due: waiting for ${r.what} to finish, then the refreshes carry on`);
    return; // checked again in 5 minutes
  }
  holdRefreshes("Backing up the database; the refreshes carry on right after");
  running = true;
  try {
    await backUp();
    lastBackupAt = Date.now();
    retryAt = 0;
  } catch (e) {
    retryAt = Date.now() + RETRY_MS;
    console.error(`backup failed, trying again in 30 minutes: ${(e as Error).message}`);
  } finally {
    running = false;
    holdRefreshes(null);
  }
}

export async function startBackups() {
  if (!DIR) return;
  // The newest backup on disk counts, so a restart doesn't make an extra one.
  lastBackupAt = (await backups().catch(() => []))[0]?.mtime ?? 0;
  console.log(`backups: every 24 hours (refreshes pause for it), into ${DIR}`);
  const run = () => check().catch((e) => console.error(`backup check failed: ${(e as Error).message}`));
  setTimeout(run, 60000);
  setInterval(run, CHECK_MS);
}
