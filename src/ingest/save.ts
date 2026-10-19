// Writes source data into the database and merges the same storefront across sources.
import type { PoolClient } from "pg";
import type { NormalizedItem, Source, SourceStore } from "./types";
import { coreName, normalizeAddress, phoneDigits, similarity, streetNumber } from "../lib/normalize";
import { canonicalZone } from "../lib/hours";

// When two sources disagree, the store's main details come from the higher one.
// The state's license list comes last: its map positions are geocoded street addresses, the apps' are the stores' own.
const SOURCE_PRIORITY: Source[] = ["weedmaps", "dutchie", "jane", "leafly", "website", "registry"];

/** One menu per store: the first source in this order that has one, so a store isn't listed twice. */
// Dutchie first (Joseph, 2026-10-16): it hides sold-out sizes and shows stock.
export const MENU_PRIORITY: Source[] = ["dutchie", "weedmaps", "jane", "website", "leafly"];

export const SOURCE_NAMES: Record<Source, string> = {
  weedmaps: "Weedmaps", dutchie: "Dutchie", jane: "Jane", leafly: "Leafly", website: "the store's website",
  registry: "the state's license list",
};

const MILES = 1609.344;

export interface Candidate {
  id: number;
  name: string;
  address: string | null;
  city: string | null;
  state: string | null;
  phone: string | null;
  miles: number;
  sources: string[];
}

// A candidate store is the same storefront when its score reaches this.
export const MATCH_THRESHOLD = 0.5;

/**
 * How likely a source listing and a stored store are the same storefront, from 0 to about 1,
 * with the reasons. Phone, street number, street name, store name, distance and city each add
 * or take away points (the way record-linkage tools like Splink weigh evidence), instead of
 * one pass/fail rule.
 */
export function matchScore(s: Pick<SourceStore, "source" | "name" | "address" | "city" | "phone">, c: Candidate): {
  score: number; why: string[];
} {
  if (c.sources.includes(s.source)) return { score: 0, why: ["already has a listing from this source"] };
  let score = 0;
  const why: string[] = [];
  const p1 = phoneDigits(s.phone), p2 = phoneDigits(c.phone);
  if (p1 && p2) {
    if (p1 === p2) { score += 0.45; why.push("same phone"); } else score -= 0.05;
  }
  const n1 = streetNumber(s.address), n2 = streetNumber(c.address);
  if (n1 && n2) {
    if (n1 === n2) { score += 0.2; why.push("same street number"); } else { score -= 0.3; why.push("different street number"); }
  }
  const street = similarity(normalizeAddress(s.address), normalizeAddress(c.address));
  score += 0.2 * street;
  if (street > 0.6) why.push(`address ${Math.round(street * 100)}% alike`);
  const name = similarity(coreName(s.name, s.city), coreName(c.name, c.city));
  score += 0.2 * name;
  if (name > 0.6) why.push(`name ${Math.round(name * 100)}% alike`);
  const sameCity = !!(s.city ?? "").trim() && (s.city ?? "").toLowerCase() === (c.city ?? "").toLowerCase();
  if (sameCity) score += 0.05;
  // The same street address in the same city outweighs map pins, which are often wrong.
  const sameAddress = n1 !== null && n1 === n2 && street > 0.8 && sameCity;
  if (sameAddress) { score += 0.15; why.push("same address"); }
  // Two suites at one street address are two stores.
  const u1 = unitOf(s.address), u2 = unitOf(c.address);
  if (u1 && u2 && u1 !== u2) { score -= 0.4; why.push(`suite ${u1} vs ${u2}`); }
  if (c.miles < 0.1) score += 0.15;
  else if (c.miles < 0.5) score += 0.1;
  else if (c.miles < 1) score += 0.05;
  else if (c.miles > 3 && !sameAddress) { score -= 0.2; why.push(`${c.miles.toFixed(1)} mi apart`); }
  return { score: Math.round(score * 1000) / 1000, why };
}

/** "Suite 4", "Ste. B", "#12", "Unit 3" -> "4", "b", "12", "3". */
function unitOf(a: string | null | undefined): string | null {
  const m = (a ?? "").match(/(?:\bsuite|\bste\.?|\bunit|\bapt\.?|\bbldg\.?|#)\s*([a-z0-9-]+)\b/i);
  return m ? m[1].toLowerCase() : null;
}

/** Matches a listing against nearby stored stores. Returns the best candidate at or above the threshold. */
export async function findMatch(db: PoolClient, s: SourceStore): Promise<{ c: Candidate; score: number; why: string[] } | null> {
  const point = `ST_SetSRID(ST_MakePoint($1, $2), 4326)`;
  const { rows } = await db.query<Candidate>(
    `SELECT st.id, st.name, st.address, st.city, st.state, st.phone,
            ST_Distance(st.geom::geography, ${point}::geography) / ${MILES} AS miles,
            COALESCE(array_agg(ss.source) FILTER (WHERE ss.source IS NOT NULL), '{}') AS sources
       FROM stores st
       LEFT JOIN store_sources ss ON ss.store_id = st.id
      WHERE ST_DWithin(st.geom::geography, ${point}::geography, ${MILES})
         OR (lower(st.city) = lower($3) AND st.state = $4)
         OR ($5::text IS NOT NULL AND right(regexp_replace(st.phone, '\\D', '', 'g'), 10) = $5)
      GROUP BY st.id
      ORDER BY miles`,
    [s.lon, s.lat, s.city ?? "", s.state ?? "", phoneDigits(s.phone)],
  );
  let best: { c: Candidate; score: number; why: string[] } | null = null;
  for (const c of rows) {
    const { score, why } = matchScore(s, c);
    if (score >= MATCH_THRESHOLD && (!best || score > best.score)) best = { c, score, why };
  }
  return best;
}

export interface UpsertContext {
  /** True when this source has refreshed this area before, so a new listing is a newly opened store. */
  knownArea?: boolean;
}

export async function upsertSourceStore(db: PoolClient, s: SourceStore, ctx: UpsertContext = {}): Promise<number> {
  const point = `ST_SetSRID(ST_MakePoint($1, $2), 4326)`;

  // Already linked from an earlier run?
  const linked = await db.query<{
    store_id: number; name: string | null; license_number: string | null; missing_count: number;
  }>(
    `SELECT store_id, name, license_number, missing_count FROM store_sources WHERE source = $1 AND source_store_id = $2`,
    [s.source, s.sourceStoreId],
  );
  const before = linked.rows[0];
  let storeId = before?.store_id;

  if (!storeId && s.storeId) {
    storeId = s.storeId;
  } else if (!storeId) {
    const match = await findMatch(db, s);
    if (match) {
      storeId = match.c.id;
      if (similarity(coreName(match.c.name, match.c.city), coreName(s.name, s.city)) < 0.6) {
        await addFlag(db, storeId, `listed as "${match.c.name}" and as "${s.name}" (${s.source})`);
      }
      if (match.c.miles > 0.5) {
        await addFlag(db, storeId, `${s.source} map pin is ${match.c.miles.toFixed(1)} mi from the other source's pin`);
      }
    } else {
      const ins = await db.query<{ id: number }>(
        `INSERT INTO stores (name, address, city, state, zip, phone, geom)
         VALUES ($3, $4, $5, $6, $7, $8, ${point}) RETURNING id`,
        [s.lon, s.lat, s.name, s.address, s.city, s.state, s.zip, s.phone],
      );
      storeId = ins.rows[0].id;
      if (ctx.knownArea) await addEvent(db, storeId, s.source, "opened", `new ${s.source} listing: ${s.name}`);
    }
  } else {
    if (before.name && before.name !== s.name) {
      await addEvent(db, storeId, s.source, "renamed", `${s.source} name changed from "${before.name}" to "${s.name}"`);
    }
    if (before.license_number && s.licenseNumber && before.license_number !== s.licenseNumber) {
      await addEvent(db, storeId, s.source, "license_changed",
        `license number changed from ${before.license_number} to ${s.licenseNumber} (often a new owner)`);
    }
    if (before.missing_count >= MISSING_RUNS_FOR_CLOSED) {
      await addEvent(db, storeId, s.source, "reopened", `listed on ${s.source} again`);
    }
  }

  await db.query(
    `INSERT INTO store_sources (source, source_store_id, store_id, slug, name, address, city, state, zip, phone,
                                lat, lon, menu_url, has_menu, taxes_included_flag, says_out_the_door, raw,
                                hours, timezone, license_type, license_number, services, paid_placement, website,
                                fetched_at, last_seen_at, missing_count)
     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24, now(), now(), 0)
     ON CONFLICT (source, source_store_id) DO UPDATE SET
       store_id = EXCLUDED.store_id, slug = EXCLUDED.slug, name = EXCLUDED.name, address = EXCLUDED.address,
       city = EXCLUDED.city, state = EXCLUDED.state, zip = EXCLUDED.zip, phone = EXCLUDED.phone,
       lat = EXCLUDED.lat, lon = EXCLUDED.lon, menu_url = EXCLUDED.menu_url, has_menu = EXCLUDED.has_menu,
       taxes_included_flag = COALESCE(EXCLUDED.taxes_included_flag, store_sources.taxes_included_flag),
       says_out_the_door = COALESCE(EXCLUDED.says_out_the_door, store_sources.says_out_the_door),
       raw = EXCLUDED.raw, fetched_at = now(), last_seen_at = now(), missing_count = 0,
       hours = COALESCE(EXCLUDED.hours, store_sources.hours),
       timezone = COALESCE(EXCLUDED.timezone, store_sources.timezone),
       license_type = COALESCE(EXCLUDED.license_type, store_sources.license_type),
       license_number = COALESCE(EXCLUDED.license_number, store_sources.license_number),
       services = COALESCE(EXCLUDED.services, store_sources.services),
       paid_placement = EXCLUDED.paid_placement,
       website = COALESCE(EXCLUDED.website, store_sources.website)`,
    [s.source, s.sourceStoreId, storeId, s.slug, s.name, s.address, s.city, s.state, s.zip, s.phone,
     s.lat, s.lon, s.menuUrl, s.hasMenu, s.taxesIncludedFlag, s.saysOutTheDoor, JSON.stringify(s.raw),
     s.hours ? JSON.stringify(s.hours) : null, canonicalZone(s.timezone), s.licenseType, s.licenseNumber, s.services,
     s.paidPlacement, s.website],
  );

  // The store's main details follow the highest-priority source that lists it.
  await db.query(
    `UPDATE stores st SET name = ss.name, address = ss.address, city = ss.city, state = ss.state, zip = ss.zip,
            phone = ss.phone, geom = ST_SetSRID(ST_MakePoint(ss.lon, ss.lat), 4326), updated_at = now()
       FROM (SELECT * FROM store_sources WHERE store_id = $1
              ORDER BY array_position($2::text[], source) LIMIT 1) ss
      WHERE st.id = $1`,
    [storeId, SOURCE_PRIORITY],
  );
  // Hours, time zone, license and services: first source in priority order that has them.
  const first = (col: string) =>
    `(SELECT ${col} FROM store_sources WHERE store_id = $1 AND ${col} IS NOT NULL
       ORDER BY array_position($2::text[], source) LIMIT 1)`;
  await db.query(
    `UPDATE stores st SET hours = ${first("hours")}, timezone = ${first("timezone")},
            license_type = ${first("license_type")}, license_number = ${first("license_number")},
            services = ${first("services")}
      WHERE st.id = $1`,
    [storeId, SOURCE_PRIORITY],
  );

  await saveDeals(db, storeId, s);
  return storeId;
}

/** Replaces this source's deals for the store with the ones in the listing. */
async function saveDeals(db: PoolClient, storeId: number, s: SourceStore) {
  const ids = s.deals.map((d) => d.sourceDealId);
  await db.query(
    `DELETE FROM store_deals WHERE source = $1 AND store_id = $2 AND NOT (source_deal_id = ANY($3::text[]))
        AND ($4::text IS NULL OR NOT starts_with(source_deal_id, $4))`,
    [s.source, storeId, ids, s.keepDealsPrefix ?? null],
  );
  if (!s.deals.length) return;
  await db.query(
    `INSERT INTO store_deals (source, source_deal_id, store_id, title, discount_label, kind, pct, amount,
                              eligibility, weekdays, ends_at, detail, fetched_at)
     SELECT $1, x.source_deal_id, $2, x.title, x.discount_label, x.kind, x.pct, x.amount,
            COALESCE(x.eligibility, '{}'), COALESCE(x.weekdays, '{}'), x.ends_at, x.detail, now()
       FROM jsonb_to_recordset($3::jsonb) AS x(source_deal_id text, title text, discount_label text, kind text,
            pct numeric, amount numeric, eligibility text[], weekdays int[], ends_at timestamptz, detail text)
     ON CONFLICT (source, source_deal_id) DO UPDATE SET store_id = EXCLUDED.store_id, title = EXCLUDED.title,
       discount_label = EXCLUDED.discount_label, kind = EXCLUDED.kind, pct = EXCLUDED.pct, amount = EXCLUDED.amount,
       eligibility = EXCLUDED.eligibility, weekdays = EXCLUDED.weekdays, ends_at = EXCLUDED.ends_at,
       detail = EXCLUDED.detail, fetched_at = now()`,
    [s.source, storeId, JSON.stringify(s.deals.map((d) => ({
      source_deal_id: d.sourceDealId, title: d.title, discount_label: d.discountLabel, kind: d.kind, pct: d.pct,
      amount: d.amount, eligibility: d.eligibility, weekdays: d.weekdays, ends_at: d.endsAt, detail: d.detail ?? null,
    })))],
  );
}

export async function addFlag(db: PoolClient, storeId: number, flag: string) {
  await db.query(`INSERT INTO store_flags (store_id, flag) VALUES ($1, $2) ON CONFLICT DO NOTHING`, [storeId, flag]);
}

export async function addEvent(db: PoolClient, storeId: number, source: string | null, kind: string, detail: string) {
  await db.query(`INSERT INTO store_events (store_id, source, kind, detail) VALUES ($1, $2, $3, $4)`,
    [storeId, source, kind, detail]);
}

// A store missing from this many refreshes of its area in a row counts as closed.
export const MISSING_RUNS_FOR_CLOSED = 2;

/**
 * After a full listing of an area: stores this source listed there before but not this time get
 * their missing count raised, and a "closed" event when it reaches MISSING_RUNS_FOR_CLOSED.
 */
export async function markMissing(
  db: PoolClient, source: Source, seenIds: string[], bbox: { minLat: number; minLon: number; maxLat: number; maxLon: number },
): Promise<number> {
  const { rows } = await db.query<{ store_id: number; name: string; missing_count: number }>(
    `UPDATE store_sources SET missing_count = missing_count + 1
      WHERE source = $1 AND NOT (source_store_id = ANY($2::text[]))
        AND lat BETWEEN $3 AND $5 AND lon BETWEEN $4 AND $6
      RETURNING store_id, name, missing_count`,
    [source, seenIds, bbox.minLat, bbox.minLon, bbox.maxLat, bbox.maxLon],
  );
  let closed = 0;
  for (const r of rows) {
    if (r.missing_count === MISSING_RUNS_FOR_CLOSED) {
      await addEvent(db, r.store_id, source, "closed",
        `${r.name} missing from the last ${MISSING_RUNS_FOR_CLOSED} ${source} refreshes`);
      closed++;
    }
  }
  return closed;
}

// A refresh that comes back with less than this share of the stored menu is kept back
// while the stored menu is still recent (a throttled or partial answer is the usual cause).
const KEEP_IF_BELOW = 0.5;
const KEEP_WHILE_YOUNGER_THAN_HOURS = 48;

export type MenuResult = { ok: true; items: NormalizedItem[] } | { ok: false; error: string };

/**
 * Saves a menu refresh, or keeps the last good menu when the refresh failed, came back
 * empty, or shrank to under half while the stored menu is less than 48 hours old.
 * Returns what happened, for the ingest log.
 */
export async function saveMenu(
  db: PoolClient, storeId: number, source: Source, sourceStoreId: string, result: MenuResult,
): Promise<{ status: "fresh" | "kept" | "none"; text: string; items: number }> {
  const { rows } = await db.query<{ n: string; age_h: number | null }>(
    `SELECT (SELECT count(*) FROM menu_items WHERE store_id = $1 AND source = $2 AND removed_at IS NULL) AS n,
            (SELECT extract(epoch FROM now() - menu_fetched_at) / 3600 FROM store_sources
              WHERE source = $2 AND source_store_id = $3) AS age_h`,
    [storeId, source, sourceStoreId],
  );
  const stored = Number(rows[0].n);
  const ageH = rows[0].age_h;

  let keepReason: string | null = null;
  if (!result.ok) keepReason = `refresh failed: ${result.error}`;
  else if (result.items.length === 0 && stored > 0) keepReason = "refresh came back empty";
  else if (
    stored > 0 && result.items.length < stored * KEEP_IF_BELOW &&
    ageH !== null && ageH < KEEP_WHILE_YOUNGER_THAN_HOURS
  ) {
    keepReason = `refresh had ${result.items.length} items, stored menu has ${stored}`;
  }

  if (keepReason) {
    await db.query(
      `UPDATE store_sources SET menu_status = 'kept', menu_note = $3 WHERE source = $1 AND source_store_id = $2`,
      [source, sourceStoreId, keepReason],
    );
    return stored > 0
      ? { status: "kept", text: `kept last menu (${keepReason})`, items: stored }
      : { status: "none", text: `no menu (${keepReason})`, items: 0 };
  }
  if (!result.ok) return { status: "none", text: "no menu", items: 0 };
  await replaceMenu(db, storeId, source, result.items);
  await db.query(
    `UPDATE store_sources SET menu_status = 'fresh', menu_note = NULL, menu_fetched_at = now()
      WHERE source = $1 AND source_store_id = $2`,
    [source, sourceStoreId],
  );
  return { status: "fresh", text: `${result.items.length} items`, items: result.items.length };
}

/**
 * Takes down one source's menu for a store without a new one (its items are marked removed), and
 * notes why on that source, e.g. the menu is stale or another source's menu is used instead.
 */
export async function dropMenu(db: PoolClient, storeId: number, source: Source, status: string, note: string) {
  await replaceMenu(db, storeId, source, []);
  await db.query(
    `UPDATE store_sources SET menu_status = $3, menu_note = $4 WHERE store_id = $1 AND source = $2`,
    [storeId, source, status, note],
  );
}

/** The higher-priority source (MENU_PRIORITY) that already has a menu for the store, or null. */
export async function menuFromHigher(db: PoolClient, storeId: number, source: Source): Promise<Source | null> {
  const higher = MENU_PRIORITY.slice(0, MENU_PRIORITY.indexOf(source));
  if (!higher.length) return null;
  const { rows } = await db.query<{ source: Source }>(
    `SELECT source FROM menu_items WHERE store_id = $1 AND source = ANY($2::text[]) AND removed_at IS NULL
      GROUP BY source ORDER BY array_position($2::text[], source) LIMIT 1`,
    [storeId, higher],
  );
  return rows[0]?.source ?? null;
}

/** After a fresh menu from `source`: takes down the store's menus from lower-priority sources. */
export async function dropLowerMenus(db: PoolClient, storeId: number, source: Source) {
  const lower = MENU_PRIORITY.slice(MENU_PRIORITY.indexOf(source) + 1);
  const { rows } = await db.query<{ source: Source }>(
    `SELECT DISTINCT source FROM menu_items WHERE store_id = $1 AND source = ANY($2::text[]) AND removed_at IS NULL`,
    [storeId, lower],
  );
  for (const r of rows) await dropMenu(db, storeId, r.source, "elsewhere", `menu taken from ${SOURCE_NAMES[source]}`);
}

/**
 * Replaces one source's menu for a store with a fresh snapshot. Items no longer on the menu are
 * marked removed (not deleted), price changes are logged, and the day's menu snapshot is saved.
 */
export async function replaceMenu(db: PoolClient, storeId: number, source: Source, items: NormalizedItem[]) {
  // One row per source item id (a source occasionally repeats an item across pages).
  const byId = new Map(items.map((it) => [it.sourceItemId, it]));
  const unique = [...byId.values()];

  await db.query(
    `UPDATE menu_items SET removed_at = now()
      WHERE store_id = $1 AND source = $2 AND removed_at IS NULL AND NOT (source_item_id = ANY($3::text[]))`,
    [storeId, source, [...byId.keys()]],
  );
  if (!unique.length) return;

  const { rows } = await db.query<{ id: string; source_item_id: string }>(
    `INSERT INTO menu_items (source, source_item_id, store_id, name, brand, product_type, subtype, strain_type,
                             form, infused, thc, thc_unit, thc_mg, cbd, cbd_unit, item_url, source_updated_at,
                             license_type, product_key, catalog_id, image_url, name_parts, strain_source, thca,
                             terpenes, deal_title, pack_count, removed_at)
     SELECT $1, x.source_item_id, $2, x.name, x.brand, x.product_type, x.subtype, x.strain_type, x.form, x.infused,
            x.thc, x.thc_unit, x.thc_mg, x.cbd, x.cbd_unit, x.item_url, x.source_updated_at, x.license_type,
            x.product_key, x.catalog_id, x.image_url, x.name_parts, x.strain_source, x.thca, x.terpenes,
            x.deal_title, x.pack_count, NULL
       FROM jsonb_to_recordset($3::jsonb) AS x(source_item_id text, name text, brand text, product_type text,
            subtype text, strain_type text, form text, infused boolean, thc numeric, thc_unit text, thc_mg numeric,
            cbd numeric, cbd_unit text, item_url text, source_updated_at timestamptz, license_type text,
            product_key text, catalog_id text, image_url text, name_parts jsonb, strain_source text, thca numeric,
            terpenes jsonb, deal_title text, pack_count int)
     ON CONFLICT (source, source_item_id) DO UPDATE SET store_id = EXCLUDED.store_id, name = EXCLUDED.name,
       brand = EXCLUDED.brand, product_type = EXCLUDED.product_type, subtype = EXCLUDED.subtype,
       strain_type = EXCLUDED.strain_type, form = EXCLUDED.form, infused = EXCLUDED.infused,
       thc = EXCLUDED.thc, thc_unit = EXCLUDED.thc_unit, thc_mg = EXCLUDED.thc_mg,
       cbd = EXCLUDED.cbd, cbd_unit = EXCLUDED.cbd_unit,
       item_url = EXCLUDED.item_url, source_updated_at = EXCLUDED.source_updated_at,
       license_type = EXCLUDED.license_type, product_key = EXCLUDED.product_key, catalog_id = EXCLUDED.catalog_id,
       image_url = EXCLUDED.image_url, name_parts = EXCLUDED.name_parts, strain_source = EXCLUDED.strain_source,
       thca = EXCLUDED.thca, terpenes = EXCLUDED.terpenes, deal_title = EXCLUDED.deal_title,
       pack_count = EXCLUDED.pack_count, removed_at = NULL, fetched_at = now()
     RETURNING id, source_item_id`,
    [source, storeId, JSON.stringify(unique.map((it) => ({
      source_item_id: it.sourceItemId, name: it.name, brand: it.brand, product_type: it.productType,
      subtype: it.subtype, strain_type: it.strainType, form: it.form, infused: it.infused, thc: it.thc,
      thc_unit: it.thcUnit, thc_mg: it.thcMg, cbd: it.cbd, cbd_unit: it.cbdUnit, item_url: it.itemUrl,
      source_updated_at: it.sourceUpdatedAt, license_type: it.licenseType, product_key: it.productKey,
      catalog_id: it.catalogId, image_url: it.imageUrl, name_parts: it.nameParts, strain_source: it.strainSource,
      thca: it.thca, terpenes: it.terpenes, deal_title: it.dealTitle, pack_count: it.packCount,
    })))],
  );
  const idOf = new Map(rows.map((r) => [r.source_item_id, r.id]));
  const prices = unique.flatMap((it) => it.prices.map((p) => ({
    menu_item_id: idOf.get(it.sourceItemId), source_item_id: it.sourceItemId, tier: p.tier, price: p.price,
    original_price: p.originalPrice, on_sale: p.onSale, label: p.label, weight_g: p.weightG,
    weight_source: p.weightSource, price_per_g: p.pricePerG, price_per_100mg_thc: p.pricePer100mgThc, flags: p.flags,
    stock: p.stock ?? null,
  })));
  const recordset = `jsonb_to_recordset($1::jsonb) AS x(menu_item_id bigint, source_item_id text, tier int,
    price numeric, original_price numeric, on_sale boolean, label text, weight_g numeric, weight_source text,
    price_per_g numeric, price_per_100mg_thc numeric, flags text[], stock int)`;

  await db.query(`DELETE FROM prices WHERE menu_item_id = ANY($1::bigint[])`, [rows.map((r) => r.id)]);
  // An accepted "wrong price" report keeps hiding the price while the menu still shows that price.
  await db.query(
    `INSERT INTO prices (menu_item_id, tier, price, original_price, on_sale, label, weight_g, weight_source,
                         price_per_g, price_per_100mg_thc, flags, stock, hidden_by_report)
     SELECT x.menu_item_id, x.tier, x.price, x.original_price, x.on_sale, x.label, x.weight_g, x.weight_source,
            x.price_per_g, x.price_per_100mg_thc, COALESCE(x.flags, '{}'), x.stock,
            (SELECT r.id FROM price_reports r
              WHERE r.menu_item_id = x.menu_item_id AND r.tier = x.tier AND r.status = 'accepted'
                AND r.kind <> 'user_price' AND r.menu_price = x.price
              ORDER BY r.reviewed_at DESC NULLS LAST LIMIT 1)
       FROM ${recordset}`,
    [JSON.stringify(prices)],
  );
  // Price history: a new row only when a size's price differs from the last one seen.
  await db.query(
    `INSERT INTO price_history (source, source_item_id, tier, weight_g, price, original_price, on_sale)
     SELECT $2, x.source_item_id, x.tier, x.weight_g, x.price, x.original_price, x.on_sale
       FROM ${recordset}
      WHERE NOT EXISTS (
        SELECT 1 FROM (SELECT price, original_price, on_sale, weight_g FROM price_history h
                        WHERE h.source = $2 AND h.source_item_id = x.source_item_id AND h.tier = x.tier
                        ORDER BY observed_at DESC LIMIT 1) last
         WHERE last.price = x.price
           AND last.original_price IS NOT DISTINCT FROM x.original_price
           AND last.on_sale IS NOT DISTINCT FROM x.on_sale
           AND last.weight_g IS NOT DISTINCT FROM x.weight_g)`,
    [JSON.stringify(prices), source],
  );
  // The day's snapshot of the whole menu (the last refresh of the day wins).
  await db.query(
    `INSERT INTO menu_snapshots (store_id, source, day, items)
     VALUES ($1, $2, current_date, $3::jsonb)
     ON CONFLICT (store_id, source, day) DO UPDATE SET items = EXCLUDED.items, taken_at = now()`,
    [storeId, source, JSON.stringify(unique.map((it) => [
      it.sourceItemId, it.name, it.brand, it.productType, it.prices.map((p) => [p.weightG, p.price, p.originalPrice]),
    ]))],
  );
}

/** Flags stores whose address state doesn't contain their map pin (needs states loaded). */
export async function flagPinsOutsideState(db: PoolClient) {
  await db.query(
    `INSERT INTO store_flags (store_id, flag)
     SELECT st.id, 'address says ' || st.state || ' but the map pin is outside ' || st.state
       FROM stores st JOIN states s ON s.stusps = st.state
      WHERE NOT ST_Covers(s.geom, st.geom)
     ON CONFLICT DO NOTHING`,
  );
}

/**
 * Recomputes the data-problem flags that come from comparing prices with each other:
 * prices far from the state median for the same product type, subtype and size (over 3
 * times or under a third, with at least 5 prices to compare), multipacks whose size is
 * probably per piece, THC numbers that can't be right, stores whose flower THC bunches at
 * round numbers, and "sales" whose "was" price is above the regular price seen recently.
 */
export async function flagPrices(db: PoolClient) {
  await db.query(`
    WITH base AS (
      SELECT p.menu_item_id, p.tier, st.id AS store_id, st.state, mi.product_type, coalesce(mi.subtype, '') AS sub,
             mi.name, p.weight_g, p.price, p.original_price, p.on_sale, mi.source, mi.source_item_id,
             p.price_per_g, p.price_per_100mg_thc, mi.thc, mi.thc_unit, mi.cbd, mi.cbd_unit, mi.infused,
             substring(mi.name from '(?i)\\m([0-9]+) ?(?:pk|pack|ct|count)\\M')::int AS pack,
             substring(mi.name from '(?i)([0-9]*\\.?[0-9]+) ?g\\M')::numeric AS piece_g
        FROM prices p
        JOIN menu_items mi ON mi.id = p.menu_item_id AND mi.removed_at IS NULL
        JOIN stores st ON st.id = mi.store_id),
    by_size AS (
      SELECT state, product_type, sub, weight_g, count(*) AS n,
             percentile_cont(0.5) WITHIN GROUP (ORDER BY price_per_g) AS med
        FROM base WHERE price_per_g IS NOT NULL
       GROUP BY state, product_type, sub, weight_g),
    by_size_coarse AS (
      SELECT state, product_type, weight_g, count(*) AS n,
             percentile_cont(0.5) WITHIN GROUP (ORDER BY price_per_g) AS med
        FROM base WHERE price_per_g IS NOT NULL
       GROUP BY state, product_type, weight_g),
    by_dose AS (
      SELECT state, product_type, sub, count(*) AS n,
             percentile_cont(0.5) WITHIN GROUP (ORDER BY price_per_100mg_thc) AS med
        FROM base WHERE price_per_100mg_thc IS NOT NULL
       GROUP BY state, product_type, sub),
    -- Stores where at least 10 flower items list THC and 60% or more sit exactly on 20, 25 or 30%.
    bunched AS (
      SELECT store_id FROM base
       WHERE product_type = 'Flower' AND thc_unit = '%' AND thc > 0
       GROUP BY store_id
      HAVING count(DISTINCT menu_item_id) >= 10
         AND count(DISTINCT menu_item_id) FILTER (WHERE thc IN (20, 25, 30)) >= 0.6 * count(DISTINCT menu_item_id)),
    -- The lowest regular (not on sale) price seen in the 45 days before now.
    regular AS (
      SELECT b.menu_item_id, b.tier,
             (SELECT min(h.price) FROM price_history h
               WHERE h.source = b.source AND h.source_item_id = b.source_item_id AND h.tier = b.tier
                 AND h.on_sale IS NOT TRUE AND h.observed_at >= now() - interval '45 days') AS min_regular
        FROM base b WHERE b.on_sale AND b.original_price IS NOT NULL),
    computed AS (
      SELECT b.menu_item_id, b.tier, array_remove(ARRAY[
        CASE WHEN s.n >= 5 AND b.price_per_g > 3 * s.med
             THEN 'price per gram is ' || round((b.price_per_g / s.med)::numeric, 1) || '× the state median ($'
                  || round(s.med::numeric, 2) || ') for ' || b.weight_g::float8 || ' g ' || b.product_type
                  || CASE WHEN s.sub <> b.product_type AND s.sub <> '' THEN ' (' || s.sub || ')' ELSE '' END END,
        -- Cheap side loosened (Joseph, 2026-10-18: "I want to be able to see my $2.95 carts"): only under a sixth.
        CASE WHEN s.n >= 5 AND b.price_per_g < s.med / 6
             THEN 'price per gram is under a sixth of the state median ($'
                  || round(s.med::numeric, 2) || ') for ' || b.weight_g::float8 || ' g ' || b.product_type
                  || CASE WHEN s.sub <> b.product_type AND s.sub <> '' THEN ' (' || s.sub || ')' ELSE '' END END,
        CASE WHEN b.pack > 1 AND b.piece_g <= 2 AND abs(b.weight_g - b.piece_g) < 0.01
             THEN 'name says ' || b.pack || '-pack but the size listed looks like one piece, so price per gram may be wrong' END,
        CASE WHEN d.n >= 5 AND b.price_per_100mg_thc > 3 * d.med
             THEN 'price per 100 mg THC is ' || round((b.price_per_100mg_thc / d.med)::numeric, 1)
                  || '× the state median ($' || round(d.med::numeric, 2) || ')' END,
        CASE WHEN d.n >= 5 AND b.price_per_100mg_thc < d.med / 6
             THEN 'price per 100 mg THC is under a sixth of the state median ($' || round(d.med::numeric, 2) || ')' END,
        CASE WHEN b.thc_unit = '%' AND b.thc > 100 THEN 'THC listed over 100%' END,
        CASE WHEN b.product_type = 'Flower' AND b.infused IS NOT TRUE AND b.thc_unit = '%' AND b.thc > 35 AND b.thc <= 100
             THEN 'THC over 35% is not realistic for flower that isn''t infused' END,
        CASE WHEN b.product_type = 'Flower' AND b.thc_unit = '%' AND b.thc > 0 AND b.thc < 5
                  AND NOT (b.cbd_unit = '%' AND b.cbd >= 1)
             THEN 'THC under 5% for flower, with no CBD listed' END,
        CASE WHEN bu.store_id IS NOT NULL AND b.product_type = 'Flower' AND b.thc IN (20, 25, 30)
             THEN 'most flower THC at this store is exactly 20, 25 or 30%, so this number may be a placeholder' END,
        CASE WHEN r.min_regular IS NOT NULL AND b.original_price > r.min_regular * 1.02
             THEN 'the "was" price ($' || round(b.original_price, 2) || ') is above the regular price seen in the last 45 days ($'
                  || round(r.min_regular, 2) || ')' END
      ], NULL) AS flags
        FROM base b
        LEFT JOIN by_size fine ON fine.state IS NOT DISTINCT FROM b.state AND fine.product_type = b.product_type
                           AND fine.sub = b.sub AND fine.weight_g = b.weight_g AND b.price_per_g IS NOT NULL
        LEFT JOIN by_size_coarse coarse ON coarse.state IS NOT DISTINCT FROM b.state
                           AND coarse.product_type = b.product_type AND coarse.weight_g = b.weight_g
                           AND b.price_per_g IS NOT NULL
        -- Compare with the same subtype when there are enough of them, else the whole product type.
        CROSS JOIN LATERAL (
          SELECT CASE WHEN fine.n >= 5 THEN fine.n ELSE coarse.n END AS n,
                 CASE WHEN fine.n >= 5 THEN fine.med ELSE coarse.med END AS med,
                 CASE WHEN fine.n >= 5 THEN b.sub ELSE '' END AS sub) s
        LEFT JOIN by_dose d ON d.state IS NOT DISTINCT FROM b.state AND d.product_type = b.product_type
                           AND d.sub = b.sub AND b.price_per_100mg_thc IS NOT NULL
        LEFT JOIN bunched bu ON bu.store_id = b.store_id
        LEFT JOIN regular r ON r.menu_item_id = b.menu_item_id AND r.tier = b.tier)
    UPDATE prices p SET auto_flags = c.flags
      FROM computed c
     WHERE p.menu_item_id = c.menu_item_id AND p.tier = c.tier AND p.auto_flags IS DISTINCT FROM c.flags`);
}
