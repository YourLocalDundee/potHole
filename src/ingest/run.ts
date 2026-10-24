// One ingest run: pulls stores (and menus) from a source into the database, records a run
// report in ingest_runs, and recomputes the price flags. Used by `npm run ingest`, the Data
// screen's "Refresh now" button and the scheduled refresh.
import { readFileSync } from "node:fs";
import type { PoolClient } from "pg";
import { pool } from "../lib/db";
import { pointInGeoJSON } from "../lib/geo";
import { BrandFinder } from "../lib/products";
import * as dutchie from "./dutchie";
import * as jane from "./jane";
import * as leafly from "./leafly";
import * as registry from "./registry";
import { OmmaVerify } from "./omma";
import * as weedmaps from "./weedmaps";
import * as websites from "./websites";
import { answeredBy, assertSourceOpen, setCacheHours, SitePausedError } from "./http";
import {
  addEvent, dropLowerMenus, dropMenu, findMatch, flagPinsOutsideState, flagPrices, markMissing, matchScore, MATCH_THRESHOLD,
  menuFromHigher, MISSING_RUNS_FOR_CLOSED,
  saveMenu, SOURCE_NAMES, upsertSourceStore, type MenuResult,
} from "./save";
import type { SourceStore } from "./types";

export type IngestSource = "weedmaps" | "dutchie" | "jane" | "websites" | "leafly" | "omma" | "registry";

export interface IngestArgs {
  /** Weedmaps, Dutchie, Jane and websites: "minLat,minLon,maxLat,maxLon". */
  bbox?: string;
  /** Leafly: state slug ("oklahoma") and comma-separated town slugs. OMMA: state "oklahoma". */
  state?: string;
  towns?: string;
  /** Keep only stores inside these polygons: a GeoJSON object or a path to a .geojson file. */
  area?: GeoJSON.GeoJSON | string;
  /** Box sources: keep only stores inside this state's outline ("OK"), not the neighbors its box takes in. */
  inState?: string;
  noMenus?: boolean;
}

export interface IngestOptions {
  source: IngestSource;
  args: IngestArgs;
  trigger?: "cli" | "manual" | "schedule";
  log?: (line: string) => void;
  /** Spread the stores evenly over this many minutes (scheduled refreshes), on top of the polite delay. */
  spreadMinutes?: number;
  /** Reuse source responses newer than this many hours. */
  cacheHours?: number;
  /** Skip stores this source finished within this many hours, by any area's refresh (overlapping areas, a rerun). */
  skipGotWithinHours?: number;
}

export interface IngestSummary {
  runId: number;
  status: "ok" | "partial" | "failed";
  storesTotal: number;
  storesOk: number;
  storesKept: number;
  storesFailed: number;
  items: number;
  closed: number;
}

// One refresh per source at a time across the CLI, the app and the scheduler; different sources run side by side
// (PLAN-SCALE.md 1b). The phone's database keeps these locks itself (mobile/src/server/db.ts), one number each.
// New sources go at the end, so the others keep their lock numbers.
const SOURCES: IngestSource[] = ["weedmaps", "dutchie", "jane", "websites", "leafly", "omma", "registry"];
export const sourceLockKey = (source: IngestSource) => 4207000 + SOURCES.indexOf(source);
// The price flags and table statistics at the end of a run cover every store, so runs finishing together take turns.
// A literal key, so the phone's lock stand-in leaves it to the database.
const FINISH_LOCK = "4207999";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export class IngestBusyError extends Error {
  constructor(source: IngestSource) {
    super(`A ${source} refresh is already running`);
  }
}

/** Which stores count: inside `area` and, with `inState`, inside that state's outline (the states table). */
async function areaFilter(args: IngestArgs): Promise<(lon: number, lat: number) => boolean> {
  const tests: ((lon: number, lat: number) => boolean)[] = [];
  if (args.area) {
    const gj = typeof args.area === "string" ? JSON.parse(readFileSync(/*turbopackIgnore: true*/ args.area, "utf8")) : args.area;
    tests.push((lon, lat) => pointInGeoJSON(lon, lat, gj));
  }
  if (args.inState) {
    const { rows } = await pool.query<{ g: string }>(`SELECT ST_AsGeoJSON(geom) AS g FROM states WHERE stusps = $1`,
      [args.inState.toUpperCase()]);
    if (!rows[0]) throw new Error(`State ${args.inState} isn't loaded (Data screen, "State outlines")`);
    const gj = JSON.parse(rows[0].g);
    tests.push((lon, lat) => pointInGeoJSON(lon, lat, gj));
  }
  return (lon, lat) => tests.every((t) => t(lon, lat));
}

export function parseBbox(s: string) {
  const [minLat, minLon, maxLat, maxLon] = s.split(",").map(Number);
  if ([minLat, minLon, maxLat, maxLon].some((n) => !Number.isFinite(n)) || minLat >= maxLat || minLon >= maxLon) {
    throw new Error("bbox must be minLat,minLon,maxLat,maxLon");
  }
  return { minLat, minLon, maxLat, maxLon };
}

/** Args as stored in ingest_runs and refresh_areas (no GeoJSON blobs, stable key order). */
export function argsKey(a: IngestArgs): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (a.bbox) out.bbox = a.bbox;
  if (a.state) out.state = a.state;
  if (a.towns) out.towns = a.towns;
  if (a.inState) out.inState = a.inState.toUpperCase();
  if (a.noMenus) out.noMenus = true;
  if (typeof a.area === "string") out.area = a.area;
  else if (a.area) out.area = "drawn area";
  return out;
}

export async function runIngest(opts: IngestOptions): Promise<IngestSummary> {
  const lockKey = sourceLockKey(opts.source);
  const lock = await pool.connect();
  const got = await lock.query<{ ok: boolean }>(`SELECT pg_try_advisory_lock($1) AS ok`, [lockKey]);
  if (!got.rows[0].ok) {
    lock.release();
    throw new IngestBusyError(opts.source);
  }
  setCacheHours(opts.cacheHours ?? 0);
  const lines: string[] = [];
  const say = (line: string) => {
    lines.push(line);
    opts.log?.(line);
  };
  const key = argsKey(opts.args);
  let run: { id: number };
  try {
    ({ rows: [run] } = await pool.query<{ id: number }>(
      `INSERT INTO ingest_runs (source, args, trigger) VALUES ($1, $2, $3) RETURNING id`,
      [opts.source, key, opts.trigger ?? "manual"],
    ));
  } catch (e) {
    // Without a run row there's nothing to report into; let go of the lock so later refreshes can run.
    await lock.query(`SELECT pg_advisory_unlock($1)`, [lockKey]).catch(() => {});
    lock.release();
    throw e;
  }
  const sum: IngestSummary = {
    runId: run.id, status: "ok", storesTotal: 0, storesOk: 0, storesKept: 0, storesFailed: 0, items: 0, closed: 0,
  };
  const failures: { store: string; error: string }[] = [];
  const progress = () =>
    pool.query(
      `UPDATE ingest_runs SET stores_total = $2, stores_ok = $3, stores_kept = $4, stores_failed = $5, items = $6,
              failures = $7, log = $8 WHERE id = $1`,
      [run.id, sum.storesTotal, sum.storesOk, sum.storesKept, sum.storesFailed, sum.items,
       JSON.stringify(failures), lines.slice(-400).join("\n")],
    );

  try {
    const prior = await pool.query(
      `SELECT 1 FROM ingest_runs WHERE source = $1 AND args = $2 AND status IN ('ok', 'partial') AND id <> $3 LIMIT 1`,
      [opts.source, key, run.id],
    );
    const knownArea = (prior.rowCount ?? 0) > 0;
    const ctx = { knownArea };

    if (opts.source === "weedmaps") await ingestWeedmaps(opts, ctx, sum, failures, say, progress);
    else if (opts.source === "dutchie") await ingestDutchie(opts, ctx, sum, failures, say, progress);
    else if (opts.source === "jane") await ingestJane(opts, ctx, sum, failures, say, progress);
    else if (opts.source === "websites") await ingestWebsites(opts, ctx, sum, failures, say, progress);
    else if (opts.source === "omma") await ingestOmma(opts, sum, failures, say, progress);
    else if (opts.source === "registry") await ingestRegistry(opts, ctx, sum, failures, say, progress);
    else await ingestLeafly(opts, ctx, sum, failures, say, progress);

    // Sites that refuse Node's fetch: which program got through, so a change on their side shows up.
    for (const [host, client] of answeredBy) say(`${host} answered ${client}`);
    answeredBy.clear();
    const db = await pool.connect();
    try {
      await db.query(`SELECT pg_advisory_lock(${FINISH_LOCK})`);
      await flagPinsOutsideState(db);
      // flagPrices rewrites flags across every price, so a refresh saving menus at the same time can deadlock with it
      // and Postgres stops one of them (2026-10-24, after the backlog: 5 runs failed that way). This run's menus are
      // saved by now, so it's tried again, and after that left to the next run's finish.
      for (let attempt = 1; ; attempt++) {
        try {
          await flagPrices(db);
          break;
        } catch (e) {
          if ((e as { code?: string }).code !== "40P01") throw e;
          if (attempt === 3) {
            say("price flags not refreshed: deadlocked 3 times with other refreshes (the next run redoes them)");
            break;
          }
          await sleep(5000 * attempt);
        }
      }
      // Fresh table statistics, so searches get good query plans for the new menus.
      await db.query(`ANALYZE stores, menu_items, prices, price_history, store_deals`);
    } finally {
      await db.query(`SELECT pg_advisory_unlock(${FINISH_LOCK})`).catch(() => {});
      db.release();
    }
    sum.status = sum.storesFailed === 0 ? "ok" : sum.storesOk + sum.storesKept > 0 ? "partial" : "failed";
  } catch (e) {
    sum.status = "failed";
    failures.push({ store: "(whole run)", error: (e as Error).message });
    say(`FAILED: ${(e as Error).message}`);
    // The source's site refused it again and again: rest the source (the scheduler leaves its areas until then).
    if (e instanceof SitePausedError) {
      await pool.query(
        `INSERT INTO source_pauses (source, until, reason) VALUES ($1, $2, $3)
         ON CONFLICT (source) DO UPDATE SET until = EXCLUDED.until, reason = EXCLUDED.reason`,
        [opts.source, new Date(e.until), `${e.site}: ${e.reason}`]).catch(() => {});
    }
    throw e;
  } finally {
    await progress();
    await pool.query(`UPDATE ingest_runs SET status = $2, finished_at = now() WHERE id = $1`, [run.id, sum.status]);
    await lock.query(`SELECT pg_advisory_unlock($1)`, [lockKey]);
    lock.release();
  }
  return sum;
}

/** menuFromHigher on its own connection, for checks made before a store's transaction. */
async function menuFromHigherNow(storeId: number) {
  const db = await pool.connect();
  try {
    return await menuFromHigher(db, storeId, "weedmaps");
  } finally {
    db.release();
  }
}

/** Brands other menus list, for finding a brand inside product names that come with none. */
async function knownBrands(): Promise<BrandFinder> {
  const { rows } = await pool.query<{ brand: string }>(
    `SELECT brand FROM menu_items WHERE brand IS NOT NULL AND removed_at IS NULL
      GROUP BY brand HAVING count(DISTINCT store_id) >= 2`);
  return new BrandFinder(rows.map((r) => r.brand));
}

async function ingestWeedmaps(
  opts: IngestOptions, ctx: { knownArea: boolean }, sum: IngestSummary,
  failures: { store: string; error: string }[], say: (l: string) => void, progress: () => Promise<unknown>,
) {
  if (!opts.args.bbox) throw new Error("--bbox minLat,minLon,maxLat,maxLon is required");
  const bbox = parseBbox(opts.args.bbox);
  const inside = await areaFilter(opts.args);
  const all = await weedmaps.listStores(bbox);
  const listings = all.filter((l) => inside(l.longitude, l.latitude));
  sum.storesTotal = listings.length;
  say(`weedmaps: ${all.length} stores in box, ${listings.length} inside the area`);
  const withMenus = !opts.args.noMenus;
  const brands = await knownBrands();
  const got = await gotRecently("weedmaps", opts.skipGotWithinHours);
  const skipping = listings.filter((l) => got.has(String(l.id))).length;
  if (skipping) say(`weedmaps: ${skipping} stores were got by a refresh in the last ${opts.skipGotWithinHours} h, skipped`);
  const spreadMs = opts.spreadMinutes
    ? (opts.spreadMinutes * 60000) / Math.max(1, listings.length - skipping) : 0;

  // Weedmaps' own deals, by store. When the feed can't be read, stores keep their last feed deals.
  let feed: Map<string, ReturnType<typeof weedmaps.feedDeals>> | null = null;
  try {
    const deals = await weedmaps.fetchDeals(bbox);
    feed = new Map();
    for (const d of deals) {
      const id = d.listing?.id != null ? String(d.listing.id) : null;
      if (id) feed.set(id, [...(feed.get(id) ?? []), ...weedmaps.feedDeals(d)]);
    }
    const here = listings.filter((l) => feed!.has(String(l.id))).length;
    say(`weedmaps: ${deals.length} deals in the feed, ${here} of the area's stores have some`);
  } catch (e) {
    say(`weedmaps: deals feed failed, keeping the last deals: ${(e as Error).message}`);
  }

  for (const [n, l] of listings.entries()) {
    assertSourceOpen("weedmaps");
    const started = Date.now();
    const tag = `[${n + 1}/${listings.length}] ${l.name}`;
    if (got.has(String(l.id))) {
      sum.storesOk++;
      say(`  ${tag} (got ${agoText(got.get(String(l.id))!)} ago, skipped)`);
      if ((n + 1) % 5 === 0) await progress();
      continue;
    }
    // Fetch first (outside the transaction), then save. A failed menu fetch keeps the last good menu.
    let detail: unknown = null;
    try {
      detail = await weedmaps.fetchDetail(l.slug);
    } catch (e) {
      say(`  ${tag}: store details failed: ${(e as Error).message}`);
    }
    let menu: MenuResult | null = null;
    let taxesIncluded: boolean | null = null;
    // A store that already has a menu from a higher source (Dutchie) isn't fetched again here.
    const linked = await pool.query<{ store_id: number }>(
      `SELECT store_id FROM store_sources WHERE source = 'weedmaps' AND source_store_id = $1`, [String(l.id)]);
    const higherBefore = linked.rows[0] ? await menuFromHigherNow(linked.rows[0].store_id) : null;
    if (withMenus && !higherBefore && (l.menu_items_count ?? 0) > 0) {
      try {
        const m = await weedmaps.fetchMenu(l.slug);
        taxesIncluded = m.meta.has_taxes_included ?? null;
        menu = { ok: true, items: m.items.map((i) => weedmaps.normalizeItem(i, l.slug, brands)) };
      } catch (e) {
        menu = { ok: false, error: (e as Error).message };
      }
    }
    const db = await pool.connect();
    try {
      await db.query("BEGIN");
      const src = weedmaps.toSourceStore(l, {
        taxesIncludedFlag: taxesIncluded,
        saysOutTheDoor: detail ? weedmaps.saysOutTheDoor(detail) : null,
        detail,
        feedDeals: feed ? feed.get(String(l.id)) ?? [] : null,
      });
      const storeId = await upsertSourceStore(db, src, ctx);
      const higher = withMenus ? await menuFromHigher(db, storeId, "weedmaps") : null;
      let what: Saved = { status: "none", text: "no menu", items: 0 };
      if (higher) {
        const note = `menu taken from ${SOURCE_NAMES[higher]}`;
        await dropMenu(db, storeId, "weedmaps", "elsewhere", note);
        what = { status: "none", text: note, items: 0 };
        menu = null;
      } else if (menu) {
        what = await saveMenu(db, storeId, "weedmaps", src.sourceStoreId, menu);
        // A store with a Weedmaps menu doesn't also list its menu from lower sources.
        if (what.status === "fresh" && what.items > 0) await dropLowerMenus(db, storeId, "weedmaps");
      }
      await db.query("COMMIT");
      if (menu && !menu.ok && what.status !== "fresh") {
        failures.push({ store: l.name, error: menu.error });
        if (what.status === "kept") sum.storesKept++;
        else sum.storesFailed++;
      } else if (what.status === "kept") sum.storesKept++;
      else sum.storesOk++;
      sum.items += what.status === "fresh" ? what.items : 0;
      await markGot("weedmaps", src.sourceStoreId, menu);
      say(`  ${tag} (${what.text})`);
    } catch (e) {
      await db.query("ROLLBACK");
      sum.storesFailed++;
      failures.push({ store: l.name, error: (e as Error).message });
      say(`  ${tag} FAILED: ${(e as Error).message}`);
    } finally {
      db.release();
    }
    if ((n + 1) % 5 === 0) await progress();
    if (spreadMs) await sleep(Math.max(0, spreadMs - (Date.now() - started)));
  }

  // Stores listed here before but not now: count toward "closed".
  const db = await pool.connect();
  try {
    sum.closed = await markMissing(db, "weedmaps", all.map((l) => String(l.id)), bbox);
    if (sum.closed) say(`weedmaps: ${sum.closed} stores no longer listed (closed)`);
  } finally {
    db.release();
  }
}

/**
 * Leafly's state page stops at 300 stores, the ones nearest the middle of the state (2026-10-19). The rest come from its
 * town pages: each town where potHole has stores (from any source or the state's license list), biggest first, unless
 * a town page fetched already reached it. A town Leafly doesn't know (404) is skipped.
 */
async function leaflyByTown(stateSlug: string, seen: Map<string, unknown>, say: (l: string) => void, box: ReturnType<typeof parseBbox> | null) {
  const { rows: towns } = await pool.query<{ city: string; lat: number; lon: number; n: number }>(
    `SELECT st.city, avg(ST_Y(st.geom))::float8 AS lat, avg(ST_X(st.geom))::float8 AS lon, count(*)::int AS n
       FROM stores st JOIN states s ON s.stusps = st.state
      WHERE lower(replace(s.name, ' ', '-')) = $1 AND st.city IS NOT NULL AND st.geom IS NOT NULL
        AND ($2::float8 IS NULL OR ST_Intersects(st.geom, ST_MakeEnvelope($3, $2, $5, $4, 4326)))
      GROUP BY st.city ORDER BY n DESC LIMIT 400`,
    [stateSlug, box?.minLat ?? null, box?.minLon ?? null, box?.maxLat ?? null, box?.maxLon ?? null]);
  const miles = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) =>
    69 * Math.hypot(a.lat - b.lat, (a.lon - b.lon) * Math.cos((a.lat * Math.PI) / 180));
  const reached: { lat: number; lon: number; miles: number }[] = [];
  let pages = 0, unknown = 0;
  const before = seen.size;
  for (const t of towns) {
    if (reached.some((c) => miles(c, t) < c.miles * 0.8)) continue;
    const slug = t.city.toLowerCase().replace(/[.'’]/g, "").trim().replace(/\s+/g, "-");
    try {
      const { stores, reachMiles } = await leafly.townStores(stateSlug, slug, 25, 3);
      pages++;
      for (const s of stores as { id: number }[]) seen.set(String(s.id), s);
      reached.push({ lat: t.lat, lon: t.lon, miles: reachMiles });
    } catch (e) {
      if (/^404 /.test((e as Error).message)) { unknown++; continue; }
      throw e;
    }
  }
  say(`leafly: ${stateSlug} is over Leafly's 300-store page; ${pages} town pages added ${seen.size - before} stores ` +
    `(${unknown} towns not on Leafly)`);
}

async function ingestLeafly(
  opts: IngestOptions, ctx: { knownArea: boolean }, sum: IngestSummary,
  failures: { store: string; error: string }[], say: (l: string) => void, progress: () => Promise<unknown>,
) {
  const towns = opts.args.towns?.split(",").map((t) => t.trim()).filter(Boolean) ?? [];
  // A box ("Load stores and menus here"): the Leafly pages of the states it touches, kept to the box below.
  let states = opts.args.state ? [opts.args.state] : [];
  if (!states.length && opts.args.bbox) {
    const b = parseBbox(opts.args.bbox);
    const { rows } = await pool.query<{ slug: string }>(
      `SELECT lower(replace(name, ' ', '-')) AS slug FROM states
        WHERE ST_Intersects(geom, ST_MakeEnvelope($1, $2, $3, $4, 4326))`, [b.minLon, b.minLat, b.maxLon, b.maxLat]);
    states = rows.map((r) => r.slug);
  }
  if (!states.length) throw new Error("--state, or --bbox for Leafly's stores in a box");
  if (!towns.length && !opts.args.inState && !opts.args.bbox) throw new Error("--towns, --bbox, or --in-state for the whole state");
  const state = states[0];
  const seen = new Map<string, unknown>();
  // A whole state, or the states under a box: each state's Leafly page lists every store (Joseph, 2026-10-18: all four
  // sources everywhere).
  if (!towns.length) {
    for (const st of states) {
      const { stores, capped } = await leafly.listStoresInState(st, say);
      for (const s of stores as { id: number }[]) seen.set(String(s.id), s);
      say(`leafly: ${seen.size} stores on ${states.join(", ")} pages so far`);
      if (capped) await leaflyByTown(st, seen, say, opts.args.bbox ? parseBbox(opts.args.bbox) : null);
    }
  }
  for (const town of towns) {
    try {
      const stores = await leafly.listStoresNearTown(state, town);
      for (const s of stores as { id: number }[]) seen.set(String(s.id), s);
      say(`leafly: ${town} -> ${stores.length} results, ${seen.size} unique so far`);
    } catch (e) {
      failures.push({ store: `town ${town}`, error: (e as Error).message });
      say(`leafly: ${town} FAILED: ${(e as Error).message}`);
    }
  }
  const inside = await areaFilter(opts.args);
  const keep = [...seen.values()].filter((s) => {
    const a = (s as { address?: { lat: number; lon: number } }).address;
    return a ? inside(a.lon, a.lat) : false;
  });
  sum.storesTotal = keep.length;
  say(`leafly: ${keep.length} of ${seen.size} stores inside the area`);
  const withMenus = !opts.args.noMenus;
  const brands = withMenus ? await knownBrands() : undefined;
  const got = await gotRecently("leafly", opts.skipGotWithinHours);
  for (const [n, s] of keep.entries()) {
    assertSourceOpen("leafly");
    let src = leafly.toSourceStore(s);
    const tag = `[${n + 1}/${keep.length}] ${src.name}`;
    if (got.has(src.sourceStoreId)) {
      sum.storesOk++;
      if ((n + 1) % 5 === 0) await progress();
      continue;
    }
    const db: PoolClient = await pool.connect();
    try {
      // The store from the city page first, so it's matched to the store Weedmaps lists.
      await db.query("BEGIN");
      const storeId = await upsertSourceStore(db, src, ctx);
      await db.query("COMMIT");

      // Leafly's menu page adds deals, license and website. Its items are only pulled for stores
      // without a menu from a higher source (MENU_PRIORITY), so a store isn't listed twice. A menu Leafly hasn't seen
      // updated in STALE_MENU_DAYS is skipped (and an old copy taken down); a failed fetch keeps the
      // last good menu.
      let menu: MenuResult | null = null;
      let skip: { status: string; note: string } | null = null;
      if (withMenus && src.hasMenu) {
        try {
          const page = await leafly.fetchMenuPage(src.slug);
          src = leafly.withMenuPage(src, page);
          const age = leafly.menuAgeDays(page);
          const higher = await menuFromHigher(db, storeId, "leafly");
          if (higher) {
            skip = { status: "elsewhere", note: `menu taken from ${SOURCE_NAMES[higher]}` };
          } else if (age !== null && age > leafly.STALE_MENU_DAYS) {
            skip = { status: "stale", note: `Leafly menu last updated ${String(page.dispensary.lastMenuUpdate).slice(0, 10)}` };
          } else {
            const raw = await leafly.fetchMenuItems(src.slug, page.totalItems);
            menu = { ok: true, items: raw.map((i) => leafly.normalizeItem(i, src.slug, brands)) };
          }
        } catch (e) {
          menu = { ok: false, error: (e as Error).message };
        }
      }

      await db.query("BEGIN");
      await upsertSourceStore(db, src, ctx);
      let what: Awaited<ReturnType<typeof saveMenu>> = { status: "none", text: "no menu", items: 0 };
      if (skip) {
        await dropMenu(db, storeId, "leafly", skip.status, skip.note);
        what = { status: "none", text: skip.note, items: 0 };
      } else if (menu) {
        what = await saveMenu(db, storeId, "leafly", src.sourceStoreId, menu);
      }
      await db.query("COMMIT");
      if (menu && !menu.ok && what.status !== "fresh") {
        failures.push({ store: src.name, error: menu.error });
        if (what.status === "kept") sum.storesKept++;
        else sum.storesFailed++;
      } else if (what.status === "kept") sum.storesKept++;
      else sum.storesOk++;
      sum.items += what.status === "fresh" ? what.items : 0;
      await markGot("leafly", src.sourceStoreId, menu);
      if (src.hasMenu || n % 10 === 0) say(`  ${tag} (${what.text})`);
    } catch (e) {
      await db.query("ROLLBACK");
      sum.storesFailed++;
      failures.push({ store: src.name, error: (e as Error).message });
      say(`  ${tag} FAILED: ${(e as Error).message}`);
    } finally {
      db.release();
    }
    if ((n + 1) % 5 === 0) await progress();
  }
  if (failures.length && !sum.storesOk) throw new Error(failures[0].error);
}

type Failures = { store: string; error: string }[];
type Saved = Awaited<ReturnType<typeof saveMenu>>;

/**
 * The stores this source finished within the last `hours` (store_sources.got_at), by source store id, with how long
 * ago. Read once at the start: a source runs one area at a time, so no other area adds to it meanwhile.
 */
async function gotRecently(source: IngestSource, hours: number | undefined): Promise<Map<string, number>> {
  if (!hours) return new Map();
  const { rows } = await pool.query<{ id: string; mins: number }>(
    `SELECT source_store_id AS id, extract(epoch FROM now() - got_at)::int / 60 AS mins FROM store_sources
      WHERE source = $1 AND got_at > now() - make_interval(secs => $2::float8 * 3600)`, [source, hours]);
  return new Map(rows.map((r) => [r.id, r.mins]));
}

const agoText = (mins: number) => (mins < 90 ? `${mins} min` : `${Math.round(mins / 60)} h`);

/** Notes that this source finished the store, unless its menu fetch failed (then the next refresh tries again). */
async function markGot(source: IngestSource, sourceStoreId: string, menu: MenuResult | null) {
  if (menu && !menu.ok) return;
  await pool.query(`UPDATE store_sources SET got_at = now() WHERE source = $1 AND source_store_id = $2`,
    [source, sourceStoreId]);
}

/** Counts one store's result in the run summary. */
function tally(sum: IngestSummary, failures: Failures, name: string, menu: MenuResult | null, what: Saved) {
  if (menu && !menu.ok && what.status !== "fresh") {
    failures.push({ store: name, error: menu.error });
    if (what.status === "kept") sum.storesKept++;
    else sum.storesFailed++;
  } else if (what.status === "kept") sum.storesKept++;
  else sum.storesOk++;
  sum.items += what.status === "fresh" ? what.items : 0;
}

/**
 * Saves one Dutchie store: its details and specials, and its menu unless a higher source in
 * MENU_PRIORITY already has one. `storeId` links it to that store without matching (found on the
 * store's own website).
 */
async function saveDutchieStore(
  raw: Parameters<typeof dutchie.toSourceStore>[0], ctx: { knownArea: boolean }, withMenus: boolean,
  brands: Awaited<ReturnType<typeof knownBrands>>, say: (l: string) => void, storeId?: number,
): Promise<{ menu: MenuResult | null; what: Saved; storeId: number }> {
  let specials: SourceStore["deals"] | null = null;
  try {
    specials = await dutchie.fetchSpecials(raw);
  } catch (e) {
    say(`  ${raw.name}: specials failed, keeping the last ones: ${(e as Error).message}`);
  }
  // An empty prefix keeps every saved special when they couldn't be read.
  const src: SourceStore = { ...dutchie.toSourceStore(raw, specials ?? []), keepDealsPrefix: specials ? null : "", storeId };
  const db = await pool.connect();
  try {
    await db.query("BEGIN");
    const id = await upsertSourceStore(db, src, ctx);
    await db.query("COMMIT");
    let menu: MenuResult | null = null;
    const higher = withMenus ? await menuFromHigher(db, id, "dutchie") : null;
    if (withMenus && !higher) {
      try {
        menu = { ok: true, items: (await dutchie.fetchMenu(raw)).flatMap((p) => dutchie.normalizeItem(p, raw, brands)) };
      } catch (e) {
        menu = { ok: false, error: (e as Error).message };
      }
    }
    await db.query("BEGIN");
    let what: Saved = { status: "none", text: "no menu", items: 0 };
    if (higher) {
      const note = `menu taken from ${SOURCE_NAMES[higher]}`;
      await dropMenu(db, id, "dutchie", "elsewhere", note);
      what = { status: "none", text: note, items: 0 };
    } else if (menu) {
      what = await saveMenu(db, id, "dutchie", src.sourceStoreId, menu);
      if (what.status === "fresh" && what.items > 0) await dropLowerMenus(db, id, "dutchie");
    }
    await db.query("COMMIT");
    return { menu, what, storeId: id };
  } catch (e) {
    await db.query("ROLLBACK");
    throw e;
  } finally {
    db.release();
  }
}

async function ingestDutchie(
  opts: IngestOptions, ctx: { knownArea: boolean }, sum: IngestSummary,
  failures: Failures, say: (l: string) => void, progress: () => Promise<unknown>,
) {
  if (!opts.args.bbox) throw new Error("--bbox minLat,minLon,maxLat,maxLon is required");
  const bbox = parseBbox(opts.args.bbox);
  const inside = await areaFilter(opts.args);
  const all = await dutchie.listStores(bbox);
  const stores = all.filter((s) => {
    const [lon, lat] = s.location.geometry.coordinates;
    return inside(lon, lat);
  });
  sum.storesTotal = stores.length;
  say(`dutchie: ${all.length} stores in box, ${stores.length} inside the area`);
  const brands = await knownBrands();
  const got = await gotRecently("dutchie", opts.skipGotWithinHours);
  const skipping = stores.filter((s) => got.has(String(s.id))).length;
  if (skipping) say(`dutchie: ${skipping} stores were got by a refresh in the last ${opts.skipGotWithinHours} h, skipped`);
  const spreadMs = opts.spreadMinutes ? (opts.spreadMinutes * 60000) / Math.max(1, stores.length - skipping) : 0;
  for (const [n, s] of stores.entries()) {
    assertSourceOpen("dutchie");
    const started = Date.now();
    const tag = `[${n + 1}/${stores.length}] ${s.name}`;
    if (got.has(String(s.id))) {
      sum.storesOk++;
      say(`  ${tag} (got ${agoText(got.get(String(s.id))!)} ago, skipped)`);
      if ((n + 1) % 5 === 0) await progress();
      continue;
    }
    try {
      const { menu, what } = await saveDutchieStore(s, ctx, !opts.args.noMenus, brands, say);
      tally(sum, failures, s.name, menu, what);
      await markGot("dutchie", String(s.id), menu);
      say(`  ${tag} (${what.text})`);
    } catch (e) {
      sum.storesFailed++;
      failures.push({ store: s.name, error: (e as Error).message });
      say(`  ${tag} FAILED: ${(e as Error).message}`);
    }
    if ((n + 1) % 5 === 0) await progress();
    if (spreadMs) await sleep(Math.max(0, spreadMs - (Date.now() - started)));
  }
  const db = await pool.connect();
  try {
    sum.closed = await markMissing(db, "dutchie", all.map((s) => String(s.id)), bbox);
    if (sum.closed) say(`dutchie: ${sum.closed} stores no longer listed (closed)`);
  } finally {
    db.release();
  }
}

/**
 * Jane stores in an area, with their menus (unless a higher source in MENU_PRIORITY has one) and the
 * specials those menus carry.
 */
async function ingestJane(
  opts: IngestOptions, ctx: { knownArea: boolean }, sum: IngestSummary,
  failures: Failures, say: (l: string) => void, progress: () => Promise<unknown>,
) {
  if (!opts.args.bbox) throw new Error("--bbox minLat,minLon,maxLat,maxLon is required");
  const bbox = parseBbox(opts.args.bbox);
  const inside = await areaFilter(opts.args);
  const all = await jane.listStores(bbox);
  const stores = all.filter((s) => inside(s._geoloc.lng, s._geoloc.lat));
  sum.storesTotal = stores.length;
  say(`jane: ${all.length} stores in box, ${stores.length} inside the area`);
  const withMenus = !opts.args.noMenus;
  const brands = await knownBrands();
  const got = await gotRecently("jane", opts.skipGotWithinHours);
  for (const [n, s] of stores.entries()) {
    assertSourceOpen("jane");
    const tag = `[${n + 1}/${stores.length}] ${s.name}`;
    if (got.has(String(s.objectID))) {
      sum.storesOk++;
      say(`  ${tag} (got ${agoText(got.get(String(s.objectID))!)} ago, skipped)`);
      continue;
    }
    const db = await pool.connect();
    try {
      // The store first (its saved specials kept), so it's matched before the menu check.
      await db.query("BEGIN");
      const storeId = await upsertSourceStore(db, { ...jane.toSourceStore(s), keepDealsPrefix: "" }, ctx);
      await db.query("COMMIT");
      const higher = withMenus ? await menuFromHigher(db, storeId, "jane") : null;
      let menu: MenuResult | null = null;
      let deals: SourceStore["deals"] | null = null;
      if (withMenus && !higher && s.product_count > 0) {
        try {
          const raw = await jane.fetchMenu(s);
          deals = jane.specialsFrom(raw);
          menu = { ok: true, items: raw.map((p) => jane.normalizeItem(p, s, brands)) };
        } catch (e) {
          menu = { ok: false, error: (e as Error).message };
        }
      }
      await db.query("BEGIN");
      await upsertSourceStore(db, { ...jane.toSourceStore(s, deals ?? []), keepDealsPrefix: deals ? null : "" }, ctx);
      let what: Saved = { status: "none", text: "no menu", items: 0 };
      if (higher) {
        const note = `menu taken from ${SOURCE_NAMES[higher]}`;
        await dropMenu(db, storeId, "jane", "elsewhere", note);
        what = { status: "none", text: note, items: 0 };
      } else if (menu) {
        what = await saveMenu(db, storeId, "jane", String(s.objectID), menu);
        if (what.status === "fresh" && what.items > 0) await dropLowerMenus(db, storeId, "jane");
      }
      await db.query("COMMIT");
      tally(sum, failures, s.name, menu, what);
      await markGot("jane", String(s.objectID), menu);
      say(`  ${tag} (${what.text}${deals?.length ? `, ${deals.length} specials` : ""})`);
    } catch (e) {
      await db.query("ROLLBACK");
      sum.storesFailed++;
      failures.push({ store: s.name, error: (e as Error).message });
      say(`  ${tag} FAILED: ${(e as Error).message}`);
    } finally {
      db.release();
    }
    if ((n + 1) % 5 === 0) await progress();
  }
  const db = await pool.connect();
  try {
    sum.closed = await markMissing(db, "jane", all.map((s) => String(s.objectID)), bbox);
    if (sum.closed) say(`jane: ${sum.closed} stores no longer listed (closed)`);
  } finally {
    db.release();
  }
}

/** "recreational", "medical" or "hybrid" from a storefront's license types, when they say. */
function registryLicenseType(licenses: registry.RegistryStore["licenses"]): string | null {
  const rec = licenses.some((l) => /Retailer|Microbusiness/i.test(l.type ?? ""));
  const med = licenses.some((l) => /Provisioning|^Dispensary$/i.test(l.type ?? ""));
  return rec && med ? "hybrid" : rec ? "recreational" : med ? "medical" : null;
}

/**
 * A state's license list: every licensed storefront, matched to the stores the apps list (the same store scoring), and
 * the rest added as stores with no menu online. Map positions are kept from earlier runs, so only new or moved
 * addresses go to the geocoder.
 */
async function ingestRegistry(
  opts: IngestOptions, ctx: { knownArea: boolean }, sum: IngestSummary,
  failures: Failures, say: (l: string) => void, progress: () => Promise<unknown>,
) {
  const st = (opts.args.inState ?? "").toUpperCase() as registry.RegistryState;
  if (!registry.REGISTRY_STATES.includes(st)) throw new Error(`No license list for ${st || "that state"} yet`);
  const list = await registry.listRegistry(st, say);
  if (!list.length) throw new Error(`${st}'s license list came back empty`);
  const { rows: known } = await pool.query<{ id: string; address: string | null; lat: number; lon: number }>(
    `SELECT source_store_id AS id, address, lat, lon FROM store_sources WHERE source = 'registry' AND state = $1`, [st]);
  const placed = new Map(known.map((k) => [k.id, k]));
  for (const s of list) {
    const k = placed.get(s.id);
    if (s.lat == null && k && k.address === s.address && k.lat) { s.lat = k.lat; s.lon = k.lon; }
  }
  await registry.geocode(list, say);
  sum.storesTotal = list.length;
  let added = 0, matched = 0, unplaced = 0;
  for (const [n, s] of list.entries()) {
    const tag = `[${n + 1}/${list.length}] ${s.name}`;
    const src: SourceStore = {
      source: "registry", sourceStoreId: s.id, slug: s.id, name: s.name, address: s.address, city: s.city, state: st,
      zip: s.zip, phone: s.phone, lat: s.lat ?? 0, lon: s.lon ?? 0, menuUrl: null, hasMenu: false,
      taxesIncludedFlag: null, saysOutTheDoor: null, hours: null, timezone: null,
      licenseType: registryLicenseType(s.licenses), licenseNumber: s.licenses[0]?.number ?? null, services: null,
      paidPlacement: null, website: s.website, deals: [], raw: { licenses: s.licenses },
    };
    const db = await pool.connect();
    try {
      await db.query("BEGIN");
      const linked = await db.query<{ store_id: number }>(
        `SELECT store_id FROM store_sources WHERE source = 'registry' AND source_store_id = $1`, [s.id]);
      if (s.lat == null && !linked.rows[0]) {
        // No map position: only link it to a store an app lists at the same address, never add it on its own.
        const m = await findMatch(db, src);
        if (!m) {
          await db.query("ROLLBACK");
          unplaced++;
          sum.storesOk++;
          say(`  ${tag}: the geocoder couldn't place "${s.address}, ${s.city}", not added`);
          continue;
        }
        const g = await db.query<{ lat: number; lon: number }>(
          `SELECT ST_Y(geom) AS lat, ST_X(geom) AS lon FROM stores WHERE id = $1`, [m.c.id]);
        Object.assign(src, { lat: g.rows[0].lat, lon: g.rows[0].lon, storeId: m.c.id });
      }
      const storeId = await upsertSourceStore(db, src, ctx);
      // New to potHole when no app lists the store it landed on.
      const others = await db.query(`SELECT 1 FROM store_sources WHERE store_id = $1 AND source <> 'registry' LIMIT 1`, [storeId]);
      await db.query("COMMIT");
      const isNew = !linked.rows[0] && !others.rowCount;
      if (isNew) added++;
      else if (!linked.rows[0]) matched++;
      sum.storesOk++;
      if (isNew || !linked.rows[0]) say(`  ${tag} (${isNew ? "added, no menu online" : `matched store ${storeId}`})`);
    } catch (e) {
      await db.query("ROLLBACK").catch(() => {});
      sum.storesFailed++;
      failures.push({ store: s.name, error: (e as Error).message });
      say(`  ${tag} FAILED: ${(e as Error).message}`);
    } finally {
      db.release();
    }
    if ((n + 1) % 25 === 0) await progress();
  }
  say(`registry ${st}: ${list.length} licensed storefronts; ${matched} newly matched to app stores, ${added} added with ` +
    `no menu online, ${unplaced} without a map position`);
  // Storefronts no longer on the list: after two lists in a row without them, the store is noted as closed.
  const db = await pool.connect();
  try {
    const { rows } = await db.query<{ store_id: number; name: string; missing_count: number }>(
      `UPDATE store_sources SET missing_count = missing_count + 1
        WHERE source = 'registry' AND state = $1 AND NOT (source_store_id = ANY($2::text[]))
        RETURNING store_id, name, missing_count`, [st, list.map((s) => s.id)]);
    for (const r of rows) {
      if (r.missing_count !== MISSING_RUNS_FOR_CLOSED) continue;
      await addEvent(db, r.store_id, "registry", "closed", `${r.name} is no longer on ${st}'s license list`);
      sum.closed++;
    }
  } finally {
    db.release();
  }
}

const milesBetween = (lat1: number, lon1: number, lat2: number, lon2: number) => {
  const r = Math.PI / 180;
  const a = Math.sin(((lat2 - lat1) * r) / 2) ** 2 +
    Math.cos(lat1 * r) * Math.cos(lat2 * r) * Math.sin(((lon2 - lon1) * r) / 2) ** 2;
  return 7917.5 * Math.asin(Math.sqrt(a));
};

/**
 * Store websites in an area: records what each runs its menu on (store_websites), links the Dutchie
 * store behind it (named on the site, or the nearby Dutchie store that matches) and saves that menu, or
 * reads the menu from the site's own pages when they list Dutchie storefront products.
 */
async function ingestWebsites(
  opts: IngestOptions, ctx: { knownArea: boolean }, sum: IngestSummary,
  failures: Failures, say: (l: string) => void, progress: () => Promise<unknown>,
) {
  if (!opts.args.bbox) throw new Error("--bbox minLat,minLon,maxLat,maxLon is required");
  const bbox = parseBbox(opts.args.bbox);
  const inside = await areaFilter(opts.args);
  const { rows } = await pool.query<{
    id: number; name: string; address: string | null; city: string | null; state: string | null; zip: string | null;
    phone: string | null; license_type: string | null; lat: number; lon: number; website: string | null; on_dutchie: boolean;
  }>(
    `SELECT s.id, s.name, s.address, s.city, s.state, s.zip, s.phone, s.license_type, ST_Y(s.geom) AS lat, ST_X(s.geom) AS lon,
            (SELECT website FROM store_sources ss WHERE ss.store_id = s.id AND ss.website IS NOT NULL AND ss.source <> 'website'
              ORDER BY array_position(ARRAY['weedmaps', 'dutchie', 'leafly'], ss.source) LIMIT 1) AS website,
            EXISTS (SELECT 1 FROM store_sources ss WHERE ss.store_id = s.id AND ss.source = 'dutchie') AS on_dutchie
       FROM stores s
      WHERE s.geom && ST_MakeEnvelope($1, $2, $3, $4, 4326)
      ORDER BY s.name`,
    [bbox.minLon, bbox.minLat, bbox.maxLon, bbox.maxLat],
  );
  const stores = rows.filter((r) => r.website && inside(r.lon, r.lat));
  sum.storesTotal = stores.length;
  say(`websites: ${stores.length} stores in the area have a website (${rows.length} stores in the box)`);
  const withMenus = !opts.args.noMenus;
  const brands = await knownBrands();
  for (const [n, st] of stores.entries()) {
    const tag = `[${n + 1}/${stores.length}] ${st.name}`;
    try {
      const url = /^https?:\/\//i.test(st.website!) ? st.website! : `https://${st.website}`;
      let check: websites.SiteCheck;
      try {
        check = await websites.checkSite(url);
      } catch (e) {
        check = { url, platform: "unreachable", dutchieId: null, storefrontUrl: null, note: (e as Error).message.slice(0, 200) };
      }
      let text = check.platform;
      let menu: MenuResult | null = null;
      let what: Saved = { status: "none", text: "no menu", items: 0 };

      // The Dutchie store behind the site, when the Dutchie refresh hasn't linked one.
      let dutchieId = check.dutchieId;
      if (!st.on_dutchie && (dutchieId || /dutchie/i.test(check.platform))) {
        let raw = dutchieId ? await dutchie.storeById(dutchieId) : null;
        if (!raw) {
          const here = { ...st, sources: [], miles: 0 };
          let best: { d: typeof raw; score: number } | null = null;
          for (const d of await dutchie.storesNear(st.lat, st.lon, 1)) {
            const [lon, lat] = d.location.geometry.coordinates;
            const { score } = matchScore(dutchie.toSourceStore(d), { ...here, miles: milesBetween(st.lat, st.lon, lat, lon) });
            if (score >= MATCH_THRESHOLD && (!best || score > best.score)) best = { d, score };
          }
          raw = best?.d ?? null;
        }
        if (raw) {
          dutchieId = String(raw.id);
          ({ menu, what } = await saveDutchieStore(raw, ctx, withMenus, brands, say, st.id));
          text += `, Dutchie store ${raw.name}: ${what.text}`;
        } else text += ", no Dutchie store found";
      } else if ((check.storefrontUrl || check.platform === "Sweed" || check.platform === "Shopify") && withMenus) {
        // The site's own menu (Dutchie storefront products, Sweed or Shopify), for a store with no menu from a higher
        // source.
        const db = await pool.connect();
        try {
          const higher = await menuFromHigher(db, st.id, "website");
          if (higher) text += `, menu taken from ${SOURCE_NAMES[higher]}`;
          else {
            let menuUrl = check.storefrontUrl ?? check.url;
            try {
              const got = await websites.readMenu(check, st.license_type, brands);
              if (got) menuUrl = got.menuUrl;
              menu = got ? { ok: true, items: got.items } : { ok: false, error: `no ${check.platform} menu items on the site` };
            } catch (e) {
              menu = { ok: false, error: (e as Error).message };
            }
            const site = new URL(menuUrl);
            const src: SourceStore = {
              source: "website", sourceStoreId: menuUrl, slug: site.host, name: st.name, address: st.address,
              city: st.city, state: st.state, zip: st.zip, phone: st.phone, lat: st.lat, lon: st.lon,
              menuUrl, hasMenu: true, taxesIncludedFlag: null, saysOutTheDoor: null, hours: null,
              timezone: null, licenseType: null, licenseNumber: null, services: null, paidPlacement: null,
              website: site.origin, deals: [], raw: { platform: check.platform }, storeId: st.id,
            };
            await db.query("BEGIN");
            await upsertSourceStore(db, src, ctx);
            what = await saveMenu(db, st.id, "website", src.sourceStoreId, menu);
            if (what.status === "fresh" && what.items > 0) await dropLowerMenus(db, st.id, "website");
            await db.query("COMMIT");
            text += `, menu from the site: ${what.text}`;
          }
        } catch (e) {
          await db.query("ROLLBACK");
          throw e;
        } finally {
          db.release();
        }
      }
      await pool.query(
        `INSERT INTO store_websites (store_id, url, platform, dutchie_id, storefront_url, note, checked_at)
         VALUES ($1, $2, $3, $4, $5, $6, now())
         ON CONFLICT (store_id) DO UPDATE SET url = EXCLUDED.url, platform = EXCLUDED.platform,
           dutchie_id = EXCLUDED.dutchie_id, storefront_url = EXCLUDED.storefront_url, note = EXCLUDED.note, checked_at = now()`,
        [st.id, check.url, check.platform, dutchieId, check.storefrontUrl, check.note],
      );
      tally(sum, failures, st.name, menu, what);
      say(`  ${tag}: ${text}${check.note ? ` (${check.note})` : ""}`);
    } catch (e) {
      sum.storesFailed++;
      failures.push({ store: st.name, error: (e as Error).message });
      say(`  ${tag} FAILED: ${(e as Error).message}`);
    }
    if ((n + 1) % 5 === 0) await progress();
  }
}

// Store flags from the license check all start with this, so a new check replaces the old ones.
const OMMA_FLAG = "OMMA ";

/**
 * Looks up every Oklahoma dispensary license number potHole has (from Weedmaps and Leafly) in OMMA
 * Verify, saves the records in `licenses`, and flags stores whose license isn't active, has passed its
 * expiration date, or isn't in OMMA Verify at all.
 */
async function ingestOmma(
  opts: IngestOptions, sum: IngestSummary, failures: { store: string; error: string }[],
  say: (l: string) => void, progress: () => Promise<unknown>,
) {
  if ((opts.args.state ?? "oklahoma").toLowerCase() !== "oklahoma") throw new Error("OMMA covers Oklahoma only");
  const { rows } = await pool.query<{ n: string }>(
    `SELECT DISTINCT upper(n) AS n FROM (
       SELECT license_number AS n FROM stores WHERE state = 'OK'
       UNION SELECT ss.license_number FROM store_sources ss JOIN stores s ON s.id = ss.store_id WHERE s.state = 'OK'
     ) x WHERE upper(n) LIKE 'DAAA-%' ORDER BY 1`);
  sum.storesTotal = rows.length;
  say(`omma: ${rows.length} dispensary license numbers to check`);
  const verify = new OmmaVerify();
  const today = new Date().toISOString().slice(0, 10);
  let notFound = 0, inactive = 0;
  for (const [i, { n }] of rows.entries()) {
    try {
      const r = await verify.lookup(n);
      let flag: string | null = null;
      if (!r) flag = `${OMMA_FLAG}Verify has no license ${n}`;
      else if (!/^active/i.test(r.status ?? "")) flag = `${OMMA_FLAG}license ${n} is ${r.status ?? "unknown"}`;
      else if (r.expiresOn && r.expiresOn < today) {
        flag = `${OMMA_FLAG}license ${n} expired ${r.expiresOn} (OMMA still lists it as ${r.status})`;
      }
      const db = await pool.connect();
      try {
        await db.query("BEGIN");
        await db.query(
          `INSERT INTO licenses (license_number, state, found, license_type, status, legal_name, trade_name, address,
                                 phone, hours, expires_on, checked_at)
           VALUES ($1, 'OK', $2, $3, $4, $5, $6, $7, $8, $9, $10, now())
           ON CONFLICT (license_number) DO UPDATE SET found = EXCLUDED.found, license_type = EXCLUDED.license_type,
             status = EXCLUDED.status, legal_name = EXCLUDED.legal_name, trade_name = EXCLUDED.trade_name,
             address = EXCLUDED.address, phone = EXCLUDED.phone, hours = EXCLUDED.hours,
             expires_on = EXCLUDED.expires_on, checked_at = now()`,
          [n, !!r, r?.licenseType ?? null, r?.status ?? null, r?.legalName ?? null, r?.tradeName ?? null,
           r?.address ?? null, r?.phone ?? null, r?.hours ?? null, r?.expiresOn ?? null],
        );
        const stores = `SELECT id FROM stores WHERE upper(license_number) = $1
                        UNION SELECT store_id FROM store_sources WHERE upper(license_number) = $1`;
        await db.query(
          `DELETE FROM store_flags WHERE store_id IN (${stores}) AND starts_with(flag, '${OMMA_FLAG}')
              AND flag LIKE '%' || $1 || '%'`,
          [n],
        );
        if (flag) {
          await db.query(`INSERT INTO store_flags (store_id, flag) SELECT id, $2 FROM (${stores}) s ON CONFLICT DO NOTHING`, [n, flag]);
        }
        await db.query("COMMIT");
      } catch (e) {
        await db.query("ROLLBACK");
        throw e;
      } finally {
        db.release();
      }
      if (!r) notFound++;
      else if (flag) inactive++;
      sum.storesOk++;
      if (flag || i % 20 === 0) say(`  [${i + 1}/${rows.length}] ${n}: ${r ? `${r.tradeName ?? r.legalName}, ${r.status}, expires ${r.expiresOn}` : "not found"}`);
    } catch (e) {
      sum.storesFailed++;
      failures.push({ store: n, error: (e as Error).message });
      say(`  [${i + 1}/${rows.length}] ${n} FAILED: ${(e as Error).message}`);
    }
    if ((i + 1) % 10 === 0) await progress();
  }
  say(`omma: ${sum.storesOk} checked, ${inactive} not active or past expiration, ${notFound} not found`);
  if (sum.storesFailed && !sum.storesOk) throw new Error(failures[0].error);
}
