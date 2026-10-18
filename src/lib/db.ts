import { Pool } from "pg";

declare global {
  var __potholePool: Pool | undefined;
}

// One pool per process. In dev, Next reloads modules, so keep it on globalThis.
// JIT is off: compiling the big search query takes longer (1-2 s) than running it.
export const pool: Pool =
  globalThis.__potholePool ??
  new Pool({ connectionString: process.env.DATABASE_URL, options: "-c jit=off" });

if (process.env.NODE_ENV !== "production") globalThis.__potholePool = pool;
