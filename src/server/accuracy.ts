// Random accuracy checks (PLAN-SCALE.md step 4; Joseph: "test random stores or random towns at random from manual pulls
// to what our app is pulling up", defaults confirmed 2026-10-17). Once a day: 10 random stores, mostly in Joseph's
// states, each menu fetched fresh from its source and compared item by item with what potHole shows; and 1 random
// town, the stores Weedmaps lists there against the ones potHole has. A menu item the source changed after potHole's
// last refresh isn't counted as a mismatch.
import { pool } from "@/lib/db";
import * as dutchie from "@/ingest/dutchie";
import * as jane from "@/ingest/jane";
import * as weedmaps from "@/ingest/weedmaps";
import type { NormalizedItem } from "@/ingest/types";
import { getSettings } from "./settings";

const STORES_PER_DAY = 10;
const EVERY_MS = 24 * 3600000;
/** Mismatches kept per check, for the Data screen. */
const SAMPLES = 12;
/** Fewer comparable items than this and the store isn't scored (2026-10-19: a Jane store with 1,011 of 1,024 items
 * changed since potHole's copy scored 0% on the 13 left). */
const MIN_COMPARED = 20;

type Raw = Record<string, unknown>;

interface Ours { name: string; price: number; original: number | null; weight: number | null; label: string | null }

async function freshMenu(source: string, slug: string | null, raw: Raw): Promise<NormalizedItem[]> {
  if (source === "weedmaps") {
    const m = await weedmaps.fetchMenu(slug ?? String(raw.slug));
    return m.items.map((i) => weedmaps.normalizeItem(i, slug ?? String(raw.slug)));
  }
  if (source === "dutchie") return (await dutchie.fetchMenu(raw)).flatMap((p) => dutchie.normalizeItem(p, raw));
  return (await jane.fetchMenu(raw)).map((p) => jane.normalizeItem(p, raw));
}

/** One store: potHole's menu against a fresh copy from the same source. */
async function checkStore(r: {
  store_id: number; name: string; state: string | null; source: string; slug: string | null; raw: Raw; menu_fetched_at: string;
}) {
  const { rows } = await pool.query<{ id: string; tier: number; name: string; price: string; original_price: string | null;
    weight_g: string | null; label: string | null }>(
    `SELECT m.source_item_id AS id, p.tier, m.name, p.price, p.original_price, p.weight_g, p.label
       FROM menu_items m JOIN prices p ON p.menu_item_id = m.id
      WHERE m.store_id = $1 AND m.source = $2 AND m.removed_at IS NULL`, [r.store_id, r.source]);
  const ours = new Map<string, Ours>(rows.map((x) => [`${x.id}|${x.tier}`, {
    name: x.name, price: Number(x.price), original: x.original_price === null ? null : Number(x.original_price),
    weight: x.weight_g === null ? null : Number(x.weight_g), label: x.label,
  }]));
  const fetchedAt = Date.parse(r.menu_fetched_at);
  const theirs = await freshMenu(r.source, r.slug, r.raw);
  let matched = 0, changed = 0;
  const missing: string[] = [], extra: string[] = [], price: string[] = [], sales: string[] = [];
  const seen = new Set<string>();
  const size = (w: number | null, l: string | null) => (w ? `${w} g` : l ?? "");
  for (const it of theirs) {
    // Changed at the source after potHole's copy: not potHole's mistake.
    const later = it.sourceUpdatedAt && Date.parse(it.sourceUpdatedAt) > fetchedAt;
    for (const p of it.prices) {
      const key = `${it.sourceItemId}|${p.tier}`;
      seen.add(key);
      const o = ours.get(key);
      if (later) { changed++; continue; }
      if (!o) { extra.push(`${it.name} ${size(p.weightG, p.label)} $${p.price}`); continue; }
      // Same regular price, only the sale differs: a sale started or ended since potHole's copy (stores change them
      // daily, and Dutchie's specials don't touch the item's update time). The store's change, not potHole's mistake.
      const regular = (price: number, original: number | null) => (original && original > price ? original : price);
      const priceDiffers = Math.abs(o.price - p.price) > 0.01 || Math.abs((o.original ?? 0) - (p.originalPrice ?? 0)) > 0.01;
      if (priceDiffers && Math.abs(regular(o.price, o.original) - regular(p.price, p.originalPrice ?? null)) <= 0.01) {
        changed++;
        sales.push(`${it.name} ${size(p.weightG, p.label)}: potHole $${o.price}, ${r.source} $${p.price} (regular $${regular(p.price, p.originalPrice ?? null)})`);
      } else if (priceDiffers) {
        price.push(`${it.name} ${size(p.weightG, p.label)}: potHole $${o.price}${o.original ? ` (was $${o.original})` : ""}, ` +
          `${r.source} $${p.price}${p.originalPrice ? ` (was $${p.originalPrice})` : ""}`);
      } else matched++;
    }
  }
  for (const [key, o] of ours) if (!seen.has(key)) missing.push(`${o.name} ${size(o.weight, o.label)} $${o.price}`);
  // A store that changed most of its menu since potHole's copy also took items off in that time, so items gone from it
  // are its change too (2026-10-20: a Jane store with all 358 items changed scored 0% on 25 sold-out ones).
  const mostlyChanged = changed > 0.5 * seen.size;
  const mismatches = (mostlyChanged ? 0 : missing.length) + extra.length + price.length;
  const score = matched + mismatches >= MIN_COMPARED ? Math.round((1000 * matched) / (matched + mismatches)) / 10 : null;
  await pool.query(
    `INSERT INTO accuracy_checks (kind, source, store_id, label, matched, missing, extra, price_diff, changed, score, samples)
     VALUES ('store', $1, $2, $3, $4, $5, $6, $7, $8, $9, $10)`,
    [r.source, r.store_id, `${r.name}${r.state ? `, ${r.state}` : ""}`, matched, missing.length, extra.length, price.length,
     changed, score, JSON.stringify({
       missing: missing.slice(0, SAMPLES), extra: extra.slice(0, SAMPLES), price: price.slice(0, SAMPLES),
       sales: sales.slice(0, SAMPLES), salesChanged: sales.length, mostlyChanged,
       menuAgeHours: Math.round((Date.now() - fetchedAt) / 360000) / 10,
     })]);
  return `${r.name} (${r.source}): ${matched} match, ${missing.length} gone, ${extra.length} new, ${price.length} price, ${changed} changed since`;
}

/** One town: the stores Weedmaps lists within about 4 miles of a random town against the ones potHole has there. */
async function checkTown(core: string[]) {
  const { rows } = await pool.query<{ city: string; state: string; lat: number; lon: number }>(
    `SELECT st.city, st.state, avg(ST_Y(st.geom)) AS lat, avg(ST_X(st.geom)) AS lon
       FROM stores st JOIN store_sources ss ON ss.store_id = st.id AND ss.source = 'weedmaps'
      WHERE st.city IS NOT NULL AND st.state = ANY($1)
      GROUP BY st.city, st.state ORDER BY random() LIMIT 1`, [core]);
  const t = rows[0];
  if (!t) return null;
  const d = 0.06;
  const bbox = { minLat: t.lat - d, minLon: t.lon - d, maxLat: t.lat + d, maxLon: t.lon + d };
  const listed = await weedmaps.listStores(bbox);
  const inside = listed.filter((l) => Number(l.latitude) >= bbox.minLat && Number(l.latitude) <= bbox.maxLat &&
    Number(l.longitude) >= bbox.minLon && Number(l.longitude) <= bbox.maxLon);
  const { rows: have } = await pool.query<{ id: string; name: string }>(
    `SELECT source_store_id AS id, name FROM store_sources
      WHERE source = 'weedmaps' AND missing_count = 0 AND lat BETWEEN $1 AND $3 AND lon BETWEEN $2 AND $4`,
    [bbox.minLat, bbox.minLon, bbox.maxLat, bbox.maxLon]);
  const haveIds = new Set(have.map((h) => h.id));
  const listedIds = new Set(inside.map((l) => String(l.id)));
  const missingStores = inside.filter((l) => !haveIds.has(String(l.id))).map((l) => String(l.name));
  const extraStores = have.filter((h) => !listedIds.has(h.id)).map((h) => h.name);
  const matched = inside.length - missingStores.length;
  const total = matched + missingStores.length + extraStores.length;
  await pool.query(
    `INSERT INTO accuracy_checks (kind, source, label, matched, missing, extra, price_diff, changed, score, samples)
     VALUES ('town', 'weedmaps', $1, $2, $3, $4, 0, 0, $5, $6)`,
    [`${t.city}, ${t.state}`, matched, extraStores.length, missingStores.length,
     total ? Math.round((1000 * matched) / total) / 10 : null,
     JSON.stringify({ missing: extraStores.slice(0, SAMPLES), extra: missingStores.slice(0, SAMPLES), price: [] })]);
  return `${t.city}, ${t.state}: ${matched} stores match, ${missingStores.length} listed on Weedmaps but not in potHole, ` +
    `${extraStores.length} in potHole but no longer listed`;
}

/** Today's checks. Stores with a fresh menu from Dutchie, Weedmaps or Jane; Joseph's states four times as likely. */
export async function runAccuracyChecks(log: (l: string) => void = () => {}, stores = STORES_PER_DAY) {
  const core = (await getSettings()).coreStates;
  const { rows } = await pool.query(
    `SELECT ss.store_id, st.name, st.state, ss.source, ss.slug, ss.raw, ss.menu_fetched_at
       FROM store_sources ss JOIN stores st ON st.id = ss.store_id
      WHERE ss.source IN ('weedmaps', 'dutchie', 'jane') AND ss.menu_status = 'fresh' AND ss.raw IS NOT NULL
        AND EXISTS (SELECT 1 FROM menu_items m WHERE m.store_id = ss.store_id AND m.source = ss.source AND m.removed_at IS NULL)
      ORDER BY random() * CASE WHEN st.state = ANY($1) THEN 1 ELSE 4 END
      LIMIT $2`, [core, stores]);
  for (const r of rows) {
    try {
      log(`accuracy: ${await checkStore(r)}`);
    } catch (e) {
      log(`accuracy: ${r.name} (${r.source}) couldn't be fetched: ${(e as Error).message}`);
    }
  }
  try {
    const town = await checkTown(core);
    if (town) log(`accuracy: ${town}`);
  } catch (e) {
    log(`accuracy: town check failed: ${(e as Error).message}`);
  }
}

/** Runs the checks once a day in the worker: an hour after it starts, then a day after the last checks. */
export function startAccuracyChecks(log: (l: string) => void = console.log) {
  const due = async () => {
    const { rows } = await pool.query<{ last: string | null }>(`SELECT max(checked_at) AS last FROM accuracy_checks`);
    return !rows[0].last || Date.now() - Date.parse(rows[0].last) > EVERY_MS;
  };
  let running = false;
  const tick = async () => {
    if (running) return;
    running = true;
    try {
      if (await due()) await runAccuracyChecks(log);
    } catch (e) {
      log(`accuracy: ${(e as Error).message}`);
    } finally {
      running = false;
    }
  };
  setTimeout(() => {
    void tick();
    setInterval(tick, 3600000);
  }, 3600000);
}
