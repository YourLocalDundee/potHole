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
  // Typed text: the name, subtype and brand words, and free text read into filters (parseQuery).
  "tulsa-25-text": { area: TULSA, travelMiles: 25, state: "OK", filters: { text: "blue dream" }, limit: 499 },
  "tulsa-25-text-grouped": { area: TULSA, travelMiles: 25, state: "OK", group: true, filters: { text: "cookies gelato" }, limit: 499 },
  "tulsa-25-q-eighth": { area: TULSA, travelMiles: 25, state: "OK", q: "sativa eighth under 40", limit: 499 },
  "tulsa-25-q-carts": { area: TULSA, travelMiles: 25, state: "OK", q: "live resin carts best deals", limit: 499 },
  "miami-15-q-gummies": { area: MIAMI, travelMiles: 15, state: "OK", q: "gummies under 20", limit: 499 },
  "miami-15-q-shelf": { area: MIAMI, travelMiles: 15, state: "OK", q: "top shelf indica on sale", filters: { productTypes: ["Flower"] }, limit: 499 },
  "tulsa-25-q-text": { area: TULSA, travelMiles: 25, state: "OK", q: "gary payton 1g", sort: "price", limit: 499 },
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
