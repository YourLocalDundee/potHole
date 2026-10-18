// Brings an existing database up to date with db/schema.sql (every statement in it
// can run more than once). A brand-new database container runs the file by itself.
import { readFileSync } from "node:fs";
import { pool } from "../src/lib/db";

async function main() {
  const sql = readFileSync(new URL("../db/schema.sql", import.meta.url), "utf8");
  await pool.query(sql);
  console.log("database is up to date");
  await pool.end();
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
