// Reads one state's license registry and prints what potHole would add (nothing is saved):
//   npx tsx scripts/registry-check.ts MO
import { geocode, listRegistry, type RegistryState } from "../src/ingest/registry";

const state = (process.argv[2] ?? "MO").toUpperCase() as RegistryState;
const log = (l: string) => console.log(l);
async function main() {
  const stores = await listRegistry(state, log);
  await geocode(stores, log);
  console.log(`${state}: ${stores.length} storefronts, ${stores.filter((s) => s.lat != null).length} with a map position`);
  for (const s of stores.slice(0, 3)) console.log(JSON.stringify(s));
}
main().catch((e) => { console.error(e); process.exit(1); });
