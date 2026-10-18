// Runs today's random accuracy checks now (src/server/accuracy.ts) instead of waiting for the worker's daily run:
//   bun scripts/accuracy.ts [stores]
import { runAccuracyChecks } from "../src/server/accuracy";

async function main() {
  await runAccuracyChecks(console.log, Number(process.argv[2] ?? 10));
  process.exit(0);
}
main().catch((e) => { console.error(e); process.exit(1); });
