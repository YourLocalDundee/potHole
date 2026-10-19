// Suspected Flock license plate cameras from Flock Finder (github.com/simeononsecurity/flock-finder; Joseph, 2026-10-18:
// "Add flock-finder's suspected camera spots as a separate 'suspected' layer? yes"). Flock Finder infers them from WiFi
// networks that WiGLE volunteers logged with Flock's hardware prefixes, so each one is a guess: shown as its own layer,
// labeled suspected, with WiGLE credited as its terms ask (Flock Finder's DATA_LICENSE). WiGLE's license allows personal,
// noncommercial use. The worker loads the newest release once a week (US spots only). The lookup is in cameras.ts
// (this file uses Node-only modules, and the phone bundles the camera routes).
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pool } from "@/lib/db";
import { politeFetch } from "@/ingest/http";

const RELEASES = "https://api.github.com/repos/simeononsecurity/flock-finder/releases?per_page=10";
const EVERY_MS = 7 * 24 * 3600000;

const run = (cmd: string, args: string[]) => new Promise<void>((res, rej) =>
  execFile(cmd, args, { windowsHide: true }, (e) => (e ? rej(e) : res())));

/** Loads the newest Flock Finder snapshot when it's newer than the one loaded. Returns a line for the log. */
export async function loadSuspectedCameras(): Promise<string> {
  const releases = (await (await politeFetch(RELEASES, { headers: { accept: "application/vnd.github+json" } }, 2000)).json()) as
    { tag_name: string; assets: { name: string; browser_download_url: string; size: number }[] }[];
  const rel = releases.find((r) => r.assets.some((a) => /^flock-finder-snapshot-.*\.tar\.gz$/.test(a.name)));
  if (!rel) return "suspected cameras: no Flock Finder snapshot found";
  const { rows } = await pool.query<{ value: string }>(`SELECT value #>> '{}' AS value FROM app_settings WHERE key = 'suspectedCamerasRelease'`);
  if (rows[0]?.value === rel.tag_name) return `suspected cameras: ${rel.tag_name} already loaded`;
  const asset = rel.assets.find((a) => /^flock-finder-snapshot-.*\.tar\.gz$/.test(a.name))!;
  const dir = await mkdtemp(join(tmpdir(), "flockfinder-"));
  try {
    const res = await politeFetch(asset.browser_download_url, {}, 2000);
    if (!res.ok) throw new Error(`${res.status} downloading ${asset.name}`);
    await writeFile(join(dir, "snap.tar.gz"), new Uint8Array(await res.arrayBuffer()));
    await run("tar", ["-xzf", join(dir, "snap.tar.gz"), "-C", dir, "data/flock_cameras.geojson"]);
    const fc = JSON.parse(await readFile(join(dir, "data", "flock_cameras.geojson"), "utf8")) as {
      features: { geometry: { coordinates: [number, number] }; properties: Record<string, string | null> }[];
    };
    const us = fc.features.filter((f) => f.properties.country === "US" && !f.properties.blocked_reason);
    const db = await pool.connect();
    try {
      await db.query("BEGIN");
      await db.query("DELETE FROM suspected_cameras");
      for (let i = 0; i < us.length; i += 2000) {
        const part = us.slice(i, i + 2000).map((f) => ({
          id: f.properties.netid, lon: f.geometry.coordinates[0], lat: f.geometry.coordinates[1],
          confidence: f.properties.confidence, ssid: f.properties.ssid, last_seen: f.properties.lasttime,
        }));
        await db.query(
          `INSERT INTO suspected_cameras (id, lat, lon, confidence, ssid, last_seen)
           SELECT x.id, x.lat, x.lon, x.confidence, x.ssid, x.last_seen
             FROM jsonb_to_recordset($1::jsonb) AS x(id text, lat float8, lon float8, confidence text, ssid text, last_seen timestamptz)
           ON CONFLICT (id) DO NOTHING`, [JSON.stringify(part)]);
      }
      await db.query(
        `INSERT INTO app_settings (key, value) VALUES ('suspectedCamerasRelease', to_jsonb($1::text))
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value`, [rel.tag_name]);
      await db.query("COMMIT");
    } catch (e) {
      await db.query("ROLLBACK");
      throw e;
    } finally {
      db.release();
    }
    return `suspected cameras: loaded ${us.length.toLocaleString()} US spots from ${rel.tag_name} (${fc.features.length.toLocaleString()} worldwide)`;
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

/** Loads a new snapshot once a week in the worker (an hour after it starts, then daily checks). */
export function startSuspectedCameras(log: (l: string) => void = console.log) {
  const tick = async () => {
    try {
      const { rows } = await pool.query<{ n: number }>(`SELECT count(*)::int AS n FROM suspected_cameras`);
      const { rows: at } = await pool.query<{ at: string | null }>(
        `SELECT max(loaded_at) AS at FROM suspected_cameras`);
      if (rows[0].n > 0 && at[0].at && Date.now() - Date.parse(at[0].at) < EVERY_MS) return;
      log(await loadSuspectedCameras());
    } catch (e) {
      log(`suspected cameras: ${(e as Error).message}`);
    }
  };
  setTimeout(() => { void tick(); setInterval(tick, 24 * 3600000); }, 10 * 60000);
}
