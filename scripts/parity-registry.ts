// The TypeScript side of the license lists' live check (PLAN-REWRITE.md milestone 4): each state's list as today's
// reader gives it, for `pothole-cli registry` to be compared with minutes later.
//   npx tsx scripts/parity-registry.ts [MO MI OK ...]
// Writes testdata/parity/registry-ts-<ST>.json.gz.
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { listRegistry, REGISTRY_STATES, type RegistryState } from "../src/ingest/registry";

async function main() {
  const states = (process.argv.length > 2 ? process.argv.slice(2) : [...REGISTRY_STATES]) as RegistryState[];
  for (const st of states) {
    const t = Date.now();
    const stores = await listRegistry(st, (l) => console.log(`  ${l}`));
    writeFileSync(`testdata/parity/registry-ts-${st}.json.gz`, gzipSync(JSON.stringify({ fetchedAt: new Date().toISOString(), stores })));
    console.log(`${st}: ${stores.length} stores in ${Math.round((Date.now() - t) / 1000)} s`);
  }
}

main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
