// The phone app's database, standing in for src/lib/db.ts so the server code runs unchanged: the
// same `pool.query()` and `pool.connect()` as node-postgres, on PGlite (pglite.worker.ts).
//
// PGlite is one database session, where node-postgres hands out a connection per caller. So:
// - a transaction (BEGIN ... COMMIT/ROLLBACK on a connect()ed client) holds the session, and every
//   other query waits for it, instead of running inside it;
// - the ingest's advisory lock (only one refresh at a time) is kept here, since one session always
//   gets its own lock again;
// - values come back as node-postgres returns them: bigint as a string, a date as local midnight.
import { types } from "@electric-sql/pglite";
import { PGliteWorker } from "@electric-sql/pglite/worker";
import schema from "../../../db/schema.sql?raw";

interface Result<R> { rows: R[]; rowCount: number; fields: { name: string; dataTypeID: number }[] }

let opened: Promise<PGliteWorker> | null = null;

/** FNV-1a: tells whether db/schema.sql changed since it was last run on this phone. */
function hash(s: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193);
  return (h >>> 0).toString(16);
}

const localDate = (v: string) => {
  const [y, m, d] = v.split("-").map(Number);
  return new Date(y, m - 1, d);
};

/** Starts the database; runs db/schema.sql the first time and whenever it changes. */
export function openDatabase(say: (line: string) => void = () => undefined): Promise<PGliteWorker> {
  opened ??= (async () => {
    say("Starting the database…");
    // Kept in IndexedDB. (PGlite's faster file storage, OPFS, gave wrong answers in testing.)
    const db = await PGliteWorker.create(new Worker(new URL("./pglite.worker.ts", import.meta.url), { type: "module" }),
      { dataDir: "idb://pothole" });
    Object.assign(db.parsers, { [types.INT8]: (v: string) => v, [types.DATE]: localDate });
    const want = hash(schema);
    // Looked up rather than tried, so a fresh install doesn't log a missing-table error.
    const known = await db.query<{ t: string | null }>(`SELECT to_regclass('public.phone_schema')::text AS t`);
    const have = known.rows[0]?.t
      ? (await db.query<{ hash: string }>(`SELECT hash FROM phone_schema`)).rows[0]?.hash ?? null
      : null;
    if (have !== want) {
      say(have ? "Updating the database…" : "Setting up the database (first start only)…");
      await db.exec(schema);
      await db.exec(`CREATE TABLE IF NOT EXISTS phone_schema (hash text NOT NULL); DELETE FROM phone_schema;`);
      await db.query(`INSERT INTO phone_schema (hash) VALUES ($1)`, [want]);
    }
    return db;
  })();
  return opened;
}

/** One holder at a time: a transaction, or a single query. */
class Gate {
  private tail: Promise<void> = Promise.resolve();
  enter(): Promise<() => void> {
    let leave!: () => void;
    const next = new Promise<void>((r) => { leave = r; });
    const turn = this.tail.then(() => leave);
    this.tail = this.tail.then(() => next);
    return turn;
  }
}
const gate = new Gate();
const advisoryLocks = new Set<number>();

async function run<R>(text: string, params?: unknown[]): Promise<Result<R>> {
  const db = await openDatabase();
  if (params?.length) {
    const r = await db.query<R>(text, params);
    return { rows: r.rows, rowCount: r.affectedRows ?? r.rows.length, fields: r.fields };
  }
  // No parameters: the simple protocol, which (like node-postgres) takes several statements at once.
  const all = await db.exec(text);
  const r = all[all.length - 1] ?? { rows: [], fields: [], affectedRows: 0 };
  return { rows: r.rows as R[], rowCount: r.affectedRows || r.rows.length, fields: r.fields };
}

async function once<R>(text: string, params?: unknown[]): Promise<Result<R>> {
  const leave = await gate.enter();
  try {
    return await run<R>(text, params);
  } finally {
    leave();
  }
}

const statement = (text: string) => text.trim().replace(/;$/, "").toUpperCase();

export class PoolClient {
  private leave: (() => void) | null = null;

  async query<R = Record<string, unknown>>(text: string, params?: unknown[]): Promise<Result<R>> {
    const s = statement(text);
    if (s === "BEGIN") {
      this.leave = await gate.enter();
      try {
        return await run<R>(text);
      } catch (e) {
        this.end();
        throw e;
      }
    }
    if (this.leave) {
      try {
        return await run<R>(text, params);
      } finally {
        if (s === "COMMIT" || s === "ROLLBACK") this.end();
      }
    }
    if (s === "ROLLBACK" || s === "COMMIT") return { rows: [], rowCount: 0, fields: [] };
    const lock = /^SELECT PG_TRY_ADVISORY_LOCK\(\$1\)/.exec(s);
    if (lock) {
      const key = Number(params?.[0]);
      const ok = !advisoryLocks.has(key);
      if (ok) advisoryLocks.add(key);
      return { rows: [{ ok } as R], rowCount: 1, fields: [] };
    }
    if (/^SELECT PG_ADVISORY_UNLOCK\(\$1\)/.test(s)) {
      advisoryLocks.delete(Number(params?.[0]));
      return { rows: [{ pg_advisory_unlock: true } as R], rowCount: 1, fields: [] };
    }
    return once<R>(text, params);
  }

  private end() {
    const leave = this.leave;
    this.leave = null;
    leave?.();
  }

  /** Like node-postgres: a client handed back mid-transaction has it rolled back. */
  release() {
    if (!this.leave) return;
    run("ROLLBACK").catch(() => undefined).finally(() => this.end());
  }
}

export const pool = {
  query<R = Record<string, unknown>>(text: string, params?: unknown[]): Promise<Result<R>> {
    return once<R>(text, params);
  },
  async connect(): Promise<PoolClient> {
    return new PoolClient();
  },
  async end() {
    // the database stays open while the app runs
  },
};
