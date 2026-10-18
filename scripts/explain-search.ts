// Times one price search step by step, for tuning:
//   npx tsx --env-file=.env scripts/explain-search.ts '{"area":{"type":"Point","coordinates":[-94.88,36.87]},"travelMiles":15}'
// Add --plan to print the database's plan for the prices query (EXPLAIN ANALYZE).
import { pool } from "../src/lib/db";
import { search, SearchBody } from "../src/server/search";

async function main() {
  process.env.POTHOLE_DEBUG_SEARCH = "1";
  if (process.argv.includes("--plan")) process.env.POTHOLE_EXPLAIN_SEARCH = "1";
  const body = SearchBody.parse(JSON.parse(process.argv[2] ?? "{}"));
  const t = Date.now();
  const r = await search(body);
  console.log(`search took ${Date.now() - t} ms: ${r.items.length} rows, ${r.total.offers} offers at ${r.total.stores} stores`);
}

main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => pool.end());
