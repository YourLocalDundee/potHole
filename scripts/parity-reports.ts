// The TypeScript side of the Reports check: /api/stats and /api/price-index on a database restored from the same dump
// the LMDB store was imported from, for `pothole-cli reports` on that store's state file to be compared with
// (scripts/compare-reports.py).
//   DATABASE_URL=postgres://... npx tsx scripts/parity-reports.ts ST
// Writes testdata/parity/reports-ts.json.gz.
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { pool } from "../src/lib/db";
import { GET as stats } from "../src/app/api/stats/route";
import { GET as priceIndex } from "../src/app/api/price-index/route";

async function main() {
  const st = process.argv[2] ?? "OK";
  const at = new Date().toISOString();
  const s = await (await stats()).json();
  const p = await (await priceIndex(new Request(`http://x/api/price-index?state=${st}`))).json();
  writeFileSync("testdata/parity/reports-ts.json.gz", gzipSync(JSON.stringify({ state: st, at, stats: s, priceIndex: p })));
  console.log(`${st}: ${s.medians.length} medians, ${s.weekdays.length} weekdays, ${s.events.length} events, ${p.weedbuddy.length} WeedBuddy rows`);
}

main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => pool.end());
