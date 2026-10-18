// Pulls stores and menus from the sources into the database.
//
//   npm run ingest -- weedmaps --bbox 36.0,-96.6,37.1,-94.4
//   npm run ingest -- weedmaps --bbox 36.0,-96.6,37.1,-94.4 --no-menus
//   npm run ingest -- dutchie --bbox 36.0,-96.6,37.1,-94.4
//   npm run ingest -- jane --bbox 36.7738,-93.8364,37.6442,-92.7482
//   npm run ingest -- websites --bbox 36.0,-96.6,37.1,-94.4   (store websites: platform, Dutchie link, menu)
//   npm run ingest -- leafly --state oklahoma --towns miami,grove,vinita
//   npm run ingest -- leafly --state oklahoma --in-state OK      (the whole state)
//   npm run ingest -- registry --in-state MO                     (the state's license list: MO, MI, OK)
//   npm run ingest -- omma --state oklahoma   (checks the license numbers potHole has in OMMA Verify)
//
// Add --area some.geojson to keep only stores inside its polygons, --cache-hours 6 to reuse
// source responses fetched in the last 6 hours, and --no-schedule to leave the area out of
// the scheduled refresh (by default every area you ingest is refreshed daily while the app runs).
//
// --bbox is minLat,minLon,maxLat,maxLon; --in-state OK keeps only the stores inside that state's outline
import { pool } from "../src/lib/db";
import { argsKey, runIngest, type IngestArgs, type IngestSource } from "../src/ingest/run";
import { checkAlerts } from "../src/server/alerts";

function arg(name: string): string | undefined {
  const i = process.argv.indexOf(`--${name}`);
  return i >= 0 ? process.argv[i + 1] : undefined;
}
const has = (name: string) => process.argv.includes(`--${name}`);

async function main() {
  const source = process.argv[2] as IngestSource;
  if (!["weedmaps", "dutchie", "jane", "websites", "leafly", "omma", "registry"].includes(source)) {
    throw new Error("usage: ingest weedmaps|dutchie|jane|websites|leafly|omma|registry ...");
  }
  const args: IngestArgs = {
    bbox: arg("bbox"), state: arg("state"), towns: arg("towns"), area: arg("area"), inState: arg("in-state"),
    noMenus: has("no-menus"),
  };
  const sum = await runIngest({
    source, args, trigger: "cli", log: (l) => console.log(l), cacheHours: Number(arg("cache-hours") ?? 0),
  });
  console.log(`run ${sum.runId}: ${sum.status}, ${sum.storesOk} stores ok, ${sum.storesKept} kept last menu, ` +
    `${sum.storesFailed} failed, ${sum.items} menu items`);
  if (!has("no-schedule")) {
    await pool.query(
      `INSERT INTO refresh_areas (source, args, last_run_at) VALUES ($1, $2, now())
       ON CONFLICT (source, args) DO UPDATE SET last_run_at = now()`,
      [source, argsKey(args)],
    );
  }
  const raised = await checkAlerts();
  if (raised) console.log(`${raised} new alerts`);
}

main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => pool.end());
