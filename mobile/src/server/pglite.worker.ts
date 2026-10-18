// The database engine, in a worker so queries don't hold up the screen: PostgreSQL with PostGIS
// and pg_trgm, compiled to WebAssembly (PGlite). db.ts says where its files live.
import { PGlite } from "@electric-sql/pglite";
import { pg_trgm } from "@electric-sql/pglite/contrib/pg_trgm";
import { worker } from "@electric-sql/pglite/worker";
import { postgis } from "@electric-sql/pglite-postgis";

// Sized for a phone: PGlite's defaults (160 MB of buffers, up to 1 GB of write-ahead log) are for
// a desktop. The whole database lives in memory here, so the log and buffers count twice.
const PHONE_SETTINGS = [
  "-c", "shared_buffers=16MB", "-c", "wal_buffers=1MB", "-c", "temp_buffers=2MB",
  "-c", "min_wal_size=32MB", "-c", "max_wal_size=64MB",
];

worker({
  async init(options) {
    return PGlite.create(options.dataDir, {
      extensions: { postgis, pg_trgm },
      relaxedDurability: true,
      startParams: [...PGlite.defaultStartParams, ...PHONE_SETTINGS],
    });
  },
});
