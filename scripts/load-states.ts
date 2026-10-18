// Loads US state outlines (Census 1:500k cartographic boundaries) into the states table.
// Run once:  npm run load-states   (the desktop app does this on its first start)
import { pool } from "../src/lib/db";
import { loadStates } from "../src/server/setup";

loadStates(console.log)
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => pool.end());
