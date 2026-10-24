// The TypeScript side of the search check (PLAN-REWRITE.md milestone 7): today's search on a database restored from
// the same dump the LMDB store was imported from, for `pothole-cli search` on that store's state file to be compared
// with (scripts/compare-search.py).
//   DATABASE_URL=postgres://... npx tsx scripts/parity-search.ts
// Writes testdata/parity/search-ts.json.gz: each search's body, the time it ran and its result.
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { pool } from "../src/lib/db";
import { search, SearchBody } from "../src/server/search";

const MIAMI = { type: "Point", coordinates: [-94.88, 36.87] };
const TULSA = { type: "Point", coordinates: [-95.9928, 36.154] };

const SEARCHES: Record<string, unknown> = {
  "miami-15": { area: MIAMI, travelMiles: 15, state: "OK", limit: 499 },
  "miami-15-grouped": { area: MIAMI, travelMiles: 15, state: "OK", group: true, limit: 499 },
  "tulsa-25-grouped": { area: TULSA, travelMiles: 25, state: "OK", group: true, limit: 499 },
  "tulsa-25-flower-cheapest": { area: TULSA, travelMiles: 25, state: "OK", filters: { productTypes: ["Flower"] }, sort: "price", limit: 499 },
  "miami-15-discounts": {
    area: MIAMI, travelMiles: 15, state: "OK", limit: 499, eligibility: ["veteran"],
    discounts: [{ pct: 15 }, { brand: "Cookies", pct: 25 }], filters: { license: "medical" },
  },
};

async function main() {
  const out: Record<string, unknown> = {};
  for (const [name, body] of Object.entries(SEARCHES)) {
    const at = new Date().toISOString();
    const t = Date.now();
    const result = await search(SearchBody.parse(body));
    out[name] = { body, at, result };
    console.log(`${name}: ${result.items.length} rows, ${result.total.offers} offers at ${result.total.stores} stores in ${Date.now() - t} ms`);
  }
  writeFileSync("testdata/parity/search-ts.json.gz", gzipSync(JSON.stringify(out)));
}

main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => pool.end());
