// The price search: the area (drawn shapes grown by travel miles or drive minutes, or the
// nearest N stores), the stores in it, and every matching price with the price that counts
// after sales, user reports, your discounts and tax, compared with the typical price nearby.
import { z } from "zod";
import { pool } from "@/lib/db";
import { ELIGIBILITY } from "@/lib/deals";
import { samplePoints } from "@/lib/geo";
import { isOpenAt, localParts, statusText, weekText, type WeekHours } from "@/lib/hours";
import { DOSE_TYPES, WEIGHT_TYPES } from "@/lib/normalize";
import { parseQuery } from "@/lib/query-text";
import { AREA_SQL, combine, Geometry, ItemFilters, itemWhere, MILES, onlyPins, type ItemFiltersT } from "@/lib/search-sql";
import type { Facet, SearchItem, SearchResult, SearchStore, StoreDeal, StoreEvent, StoreSource } from "@/lib/search-types";
import { driveMinutesFrom, isochrone } from "@/lib/valhalla";

export const SORTS = [
  "price_per_g", "price", "after_tax", "price_per_100mg_thc", "distance", "drive",
  "price_then_distance", "distance_then_price", "deal_score",
  // The results table's other columns (click a header to sort).
  "store", "product", "size", "thc", "source",
] as const;

export const Discount = z.object({
  storeId: z.number().int().optional(),
  brand: z.string().optional(),
  pct: z.number().min(0).max(100),
  note: z.string().optional(),
});

export const SearchBody = z.object({
  area: Geometry.nullable().optional(),
  /** More pins or shapes, merged with `area` into one search. */
  areas: z.array(Geometry).max(10).optional(),
  travelMiles: z.number().min(0).max(200).default(0),
  /** Drive time instead of (or on top of) straight-line miles. */
  travelMinutes: z.number().min(0).max(120).optional(),
  /** The closest N stores to the pin(s), with no radius. */
  nearest: z.number().int().min(1).max(100).optional(),
  state: z.string().length(2).nullable().default(null),
  /** Free text like "concentrate under $10/g"; filled into the filters. */
  q: z.string().max(200).optional(),
  filters: ItemFilters.extend({ openNow: z.boolean().optional() }).default({}),
  sort: z.enum(SORTS).default("price_per_g"),
  /** The other way round: high to low (for Best deal, worst first). */
  sortDesc: z.boolean().default(false),
  /** The same product at one size shown once, with how many other stores have it. */
  group: z.boolean().default(false),
  /** Which price counts: best (sale price, your discounts and deals you qualify for), sale (menu price), regular (ignores sales). */
  priceBasis: z.enum(["best", "sale", "regular"]).default("best"),
  discounts: z.array(Discount).max(50).default([]),
  eligibility: z.array(z.enum(ELIGIBILITY)).default([]),
  driveTimes: z.boolean().default(false),
  driveFrom: z.object({ lat: z.number(), lon: z.number() }).optional(),
  limit: z.number().int().min(1).max(2000).default(500),
});
export type SearchBodyT = z.infer<typeof SearchBody>;
export type SearchInput = z.input<typeof SearchBody>;

const SEARCH_TIMEOUT_MS = 240000;

export class SearchError extends Error {
  constructor(message: string, public status = 400) {
    super(message);
  }
}

const num = (v: unknown): number | null => (v === null || v === undefined ? null : Number(v));

/** The drawn shapes, plus drive-time areas as GeoJSON when travel is in minutes. */
export async function areaInputs(b: Pick<SearchBodyT, "area" | "areas" | "travelMiles" | "travelMinutes" | "nearest">) {
  const shapes = [...(b.area ? [b.area] : []), ...(b.areas ?? [])];
  if (!shapes.length) throw new SearchError("Drop a pin or draw an area on the map first.");
  if (onlyPins(shapes) && b.travelMiles <= 0 && !b.travelMinutes && !b.nearest) {
    throw new SearchError("A pin needs a travel distance, a drive time or a number of nearest stores");
  }
  let extra: string | null = null;
  if (b.travelMinutes && b.travelMinutes > 0) {
    const polys: GeoJSON.Geometry[] = [];
    try {
      for (const s of shapes) {
        for (const p of samplePoints(s as GeoJSON.Geometry, s.type === "Point" ? 1 : 6)) {
          polys.push(...(await isochrone(p, b.travelMinutes)));
        }
      }
    } catch (e) {
      throw new SearchError(`Drive-time area: ${(e as Error).message}`, 502);
    }
    if (polys.length) extra = JSON.stringify({ type: "GeometryCollection", geometries: polys });
  }
  return { geom: JSON.stringify(combine(shapes)), extra };
}

/** Facet filters are applied per facet (each facet's counts ignore its own choice). */
const FACET_KEYS = ["productTypes", "forms", "strainTypes", "brands", "storeIds", "flowerKinds", "tiers"] as const;

export async function search(input: SearchBodyT): Promise<SearchResult> {
  // Set POTHOLE_DEBUG_SEARCH=1 to print how long each step takes.
  const t0 = Date.now();
  const step = process.env.POTHOLE_DEBUG_SEARCH
    ? (label: string) => console.log(`search: ${label} at ${Date.now() - t0} ms`)
    : () => undefined;
  const b = { ...input, filters: { ...input.filters } };
  const warnings: string[] = [];
  if (b.q) {
    const p = parseQuery(b.q);
    const { sort, openNow, ...f } = p;
    b.filters = { ...f, ...b.filters, openNow: b.filters.openNow ?? openNow };
    if (sort && input.sort === "price_per_g") b.sort = sort as SearchBodyT["sort"];
  }
  const state = b.state ? b.state.toUpperCase() : null;
  step("start");
  const { geom, extra } = await areaInputs(b);
  const areaArgs = [geom, b.travelMiles, state, extra];

  const db = await pool.connect();
  try {
    // Any size of area can be searched (Joseph, 2026-10-20), but one that can't finish before the web server gives up
    // (255 s) stops with a reason instead.
    await db.query(`SET statement_timeout = ${SEARCH_TIMEOUT_MS}`);
    if (state) {
      const s = await db.query(`SELECT 1 FROM states WHERE stusps = $1`, [state]);
      if (!s.rowCount) throw new SearchError(`State ${state} is not loaded`);
    }

    // ---- the stores in the area ----
    const storeCols = `
      st.id, st.name, st.address, st.city, st.state, st.zip, st.phone, ST_Y(st.geom) AS lat, ST_X(st.geom) AS lon,
      st.hours, st.timezone, st.license_type, st.license_number, st.services,
      round((ST_Distance(st.geom::geography, area.center::geography) / ${MILES})::numeric, 1)::float8 AS miles,
      (SELECT count(*) FROM menu_items mi WHERE mi.store_id = st.id AND mi.removed_at IS NULL)::int AS menu_items,
      (SELECT json_agg(json_build_object('source', ss.source, 'name', ss.name, 'url', ss.menu_url,
               'taxesIncludedFlag', ss.taxes_included_flag, 'saysOutTheDoor', ss.says_out_the_door,
               'menuFetchedAt', ss.menu_fetched_at, 'menuStatus', ss.menu_status, 'menuNote', ss.menu_note,
               'paidPlacement', ss.paid_placement))
         FROM store_sources ss WHERE ss.store_id = st.id) AS sources,
      (SELECT array_agg(flag) FROM store_flags f WHERE f.store_id = st.id) AS flags,
      (SELECT json_agg(json_build_object('title', d.title, 'kind', d.kind, 'discountLabel', d.discount_label,
               'pct', d.pct, 'eligibility', d.eligibility, 'weekdays', d.weekdays, 'endsAt', d.ends_at,
               'source', d.source, 'detail', d.detail) ORDER BY d.title)
         FROM store_deals d WHERE d.store_id = st.id AND (d.ends_at IS NULL OR d.ends_at > now())) AS deals,
      (SELECT json_agg(json_build_object('kind', e.kind, 'detail', e.detail, 'at', e.at) ORDER BY e.at DESC)
         FROM (SELECT * FROM store_events e WHERE e.store_id = st.id AND e.at > now() - interval '60 days'
                ORDER BY e.at DESC LIMIT 5) e) AS events`;
    let areaGeo: { geojson: string; sq_mi: number; centers: string };
    let storeRows: Record<string, unknown>[];
    if (b.nearest) {
      const r = await db.query(
        `${AREA_SQL}
         SELECT ${storeCols} FROM stores st, area
          WHERE ($3::text IS NULL OR st.state = $3)
          ORDER BY ST_Distance(st.geom::geography, area.center::geography)
          LIMIT $5`,
        [...areaArgs, b.nearest],
      );
      storeRows = r.rows;
      const far = Math.max(0.5, ...storeRows.map((s) => Number(s.miles)));
      const a = await db.query(
        `${AREA_SQL}
         SELECT ST_AsGeoJSON(ST_Buffer(center::geography, $5 * ${MILES})::geometry, 6) AS geojson,
                ST_Area(ST_Buffer(center::geography, $5 * ${MILES})) / ${MILES ** 2} AS sq_mi,
                ST_AsGeoJSON(center, 6) AS centers FROM area`,
        [...areaArgs, far],
      );
      areaGeo = a.rows[0];
    } else {
      const a = await db.query(
        `${AREA_SQL} SELECT ST_AsGeoJSON(g, 6) AS geojson, ST_Area(g::geography) / ${MILES ** 2} AS sq_mi,
                            ST_AsGeoJSON(center, 6) AS centers FROM area`,
        areaArgs,
      );
      areaGeo = a.rows[0];
      const r = await db.query(
        `${AREA_SQL}
         SELECT ${storeCols} FROM stores st, area
          WHERE ST_Covers(area.g, st.geom) AND ($3::text IS NULL OR st.state = $3)
          ORDER BY miles`,
        areaArgs,
      );
      storeRows = r.rows;
    }
    if (!areaGeo?.geojson) throw new SearchError("The area is empty (is it outside the chosen state?)");
    const centersGeo = JSON.parse(areaGeo.centers) as GeoJSON.Geometry;
    const centers = (centersGeo.type === "Point" ? [centersGeo.coordinates]
      : centersGeo.type === "MultiPoint" ? centersGeo.coordinates
      : centersGeo.type === "GeometryCollection" ? centersGeo.geometries.map((g) => (g as GeoJSON.Point).coordinates)
      : []).map((c) => ({ lon: c[0], lat: c[1] }));

    // ---- per-store extras: hours, drive minutes, tax, deals you qualify for ----
    const now = Date.now();
    step("stores loaded");
    const taxRows = await db.query<{ state: string; city: string; applies_to: string; rate: string }>(
      `SELECT state, city, applies_to, rate FROM tax_rates WHERE state = ANY($1)`,
      [[...new Set(storeRows.map((s) => s.state as string).filter(Boolean))]],
    );
    step("tax rates loaded");
    let drive: (number | null)[] = storeRows.map(() => null);
    if ((b.driveTimes || b.sort === "drive") && storeRows.length) {
      try {
        const from = b.driveFrom ?? centers[0];
        drive = await driveMinutesFrom(from, storeRows.map((s) => ({ lat: Number(s.lat), lon: Number(s.lon) })));
      } catch (e) {
        warnings.push(`Drive times not available: ${(e as Error).message}`);
      }
    }
    const stores: SearchStore[] = storeRows.map((s, i) => {
      const hours = s.hours as WeekHours | null;
      const tz = s.timezone as string | null;
      const sources = (s.sources as StoreSource[] | null) ?? [];
      const city = ((s.city as string) ?? "").toLowerCase();
      const rate = { all: 0, medical: 0, recreational: 0 };
      for (const t of taxRows.rows) {
        if (t.state !== s.state || (t.city && t.city.toLowerCase() !== city)) continue;
        if (t.applies_to === "all") { rate.all += Number(t.rate); rate.medical += Number(t.rate); rate.recreational += Number(t.rate); }
        else if (t.applies_to === "medical") rate.medical += Number(t.rate);
        else if (t.applies_to === "recreational") rate.recreational += Number(t.rate);
      }
      return {
        id: s.id as number, name: s.name as string, address: s.address as string | null, city: s.city as string | null,
        state: s.state as string | null, zip: s.zip as string | null, phone: s.phone as string | null,
        lat: Number(s.lat), lon: Number(s.lon), miles: Number(s.miles), driveMin: drive[i],
        menuItems: Number(s.menu_items), flags: s.flags as string[] | null,
        licenseType: s.license_type as string | null, licenseNumber: s.license_number as string | null,
        services: s.services as string[] | null,
        paidPlacement: sources.map((x) => x.paidPlacement).filter(Boolean).join(", ") || null,
        openNow: isOpenAt(hours, tz, now), status: statusText(hours, tz, now), week: weekText(hours),
        sources, deals: (s.deals as StoreDeal[] | null) ?? [], events: (s.events as StoreEvent[] | null) ?? [],
        taxRate: rate, taxIncluded: sources.some((x) => x.saysOutTheDoor || x.taxesIncludedFlag),
        bestPricePerG: null, matches: 0,
      };
    });
    // Deals for people like you (veterans, seniors, ...) that are on today, as a percent off.
    const eligPct = stores.map((s, i) => {
      if (!b.eligibility.length || b.priceBasis !== "best") return 0;
      const dow = localParts(now, (storeRows[i].timezone as string | null) ?? "America/Chicago").dow;
      return Math.max(0, ...s.deals
        .filter((d) => d.pct && d.eligibility.some((e) => (b.eligibility as string[]).includes(e)))
        .filter((d) => !d.weekdays.length || d.weekdays.includes(dow))
        .map((d) => Number(d.pct)));
    });

    let pick = stores;
    if (b.filters.openNow) pick = stores.filter((s) => s.openNow === true);

    // ---- the prices ----
    const f: ItemFiltersT = { ...b.filters };
    const facetChoice = Object.fromEntries(FACET_KEYS.map((k) => [k, f[k]]));
    for (const k of FACET_KEYS) delete f[k];
    const args: unknown[] = [
      pick.map((s) => s.id), pick.map((s) => s.miles), pick.map((s) => drive[stores.indexOf(s)]),
      pick.map((s) => s.taxRate.all), pick.map((s) => s.taxRate.medical), pick.map((s) => s.taxRate.recreational),
      pick.map((s) => s.taxIncluded), pick.map((s) => eligPct[stores.indexOf(s)]),
      JSON.stringify(b.discounts.map((d) => ({ store_id: d.storeId ?? null, brand: d.brand ?? null, pct: d.pct }))),
      b.priceBasis, b.filters.license ?? null, [...WEIGHT_TYPES], [...DOSE_TYPES],
    ];
    const where = itemWhere(f, args);
    const P = (v: unknown) => { args.push(v); return `$${args.length}`; };
    const fm = {
      type: facetChoice.productTypes?.length ? `mi.product_type = ANY(${P(facetChoice.productTypes)})` : "true",
      form: facetChoice.forms?.length ? `mi.form = ANY(${P(facetChoice.forms)})` : "true",
      strain: facetChoice.strainTypes?.length ? `mi.strain_type = ANY(${P(facetChoice.strainTypes)})` : "true",
      brand: facetChoice.brands?.length ? `lower(mi.brand) = ANY(${P((facetChoice.brands as string[]).map((x) => x.toLowerCase()))})` : "true",
      store: facetChoice.storeIds?.length ? `st.id = ANY(${P(facetChoice.storeIds)})` : "true",
      kind: facetChoice.flowerKinds?.length ? `flower_kind_of(mi.product_type, mi.subtype, mi.name, mi.infused) = ANY(${P(facetChoice.flowerKinds)})` : "true",
      tier: facetChoice.tiers?.length ? `tier_of(mi.name) = ANY(${P(facetChoice.tiers)})` : "true",
    };
    // The first column turns round with sortDesc; rows without a value stay last either way.
    const d = (natural: "ASC" | "DESC") => (b.sortDesc ? (natural === "ASC" ? "DESC" : "ASC") : natural);
    const order = {
      price_per_g: `eff_ppg ${d("ASC")} NULLS LAST, eff ASC`,
      price: `eff ${d("ASC")}, miles ASC`,
      after_tax: `after_tax ${d("ASC")}, miles ASC`,
      price_per_100mg_thc: `eff_per100 ${d("ASC")} NULLS LAST, eff ASC`,
      distance: `miles ${d("ASC")}, eff_ppg ASC NULLS LAST`,
      drive: `drive_min ${d("ASC")} NULLS LAST, eff_ppg ASC NULLS LAST`,
      price_then_distance: `eff ${d("ASC")}, miles ASC`,
      distance_then_price: `miles ${d("ASC")}, eff ASC`,
      deal_score: `deal_score ${d("DESC")} NULLS LAST, eff_ppg ASC NULLS LAST`,
      store: `lower(store_name) ${d("ASC")}, eff_ppg ASC NULLS LAST`,
      product: `lower(name) ${d("ASC")}, eff_ppg ASC NULLS LAST`,
      size: `weight_g ${d("ASC")} NULLS LAST, eff_ppg ASC NULLS LAST`,
      thc: `thc ${d("ASC")} NULLS LAST, eff_ppg ASC NULLS LAST`,
      source: `source ${d("ASC")}, eff_ppg ASC NULLS LAST`,
    }[b.sort] + ", id, tier"; // ties in a fixed order, so the same search gives the same rows
    const limit = P(b.limit);
    const group = b.group;

    const sql = `
      WITH sm AS MATERIALIZED (
        SELECT * FROM unnest($1::int[], $2::float8[], $3::float8[], $4::float8[], $5::float8[], $6::float8[],
                             $7::boolean[], $8::float8[])
          AS t(store_id, miles, drive_min, tax_all, tax_med, tax_rec, tax_included, elig_pct)),
      disc AS MATERIALIZED (SELECT * FROM jsonb_to_recordset($9::jsonb) AS d(store_id int, brand text, pct numeric)),
      -- Typical prices nearby: medians for the same product type and size at the stores in the area,
      -- and for the same concentrate or vape type too when there are at least 5 of them. Kept as
      -- lookup maps so each price finds its median by key instead of a join.
      base AS MATERIALIZED (
        SELECT mi.product_type, mi.form, p.weight_g, p.price_per_g, p.price_per_100mg_thc
          FROM menu_items mi
          JOIN prices p ON p.menu_item_id = mi.id AND p.hidden_by_report IS NULL AND p.auto_flags = '{}'
         WHERE mi.store_id = ANY($1::int[]) AND mi.removed_at IS NULL),
      typmap AS MATERIALIZED (
        SELECT
          (SELECT jsonb_object_agg(k, med) FROM (
             SELECT product_type || '|' || weight_g AS k, percentile_cont(0.5) WITHIN GROUP (ORDER BY price_per_g) AS med
               FROM base WHERE price_per_g IS NOT NULL GROUP BY product_type, weight_g HAVING count(*) >= 3) x) AS t,
          (SELECT jsonb_object_agg(k, med) FROM (
             SELECT product_type || '|' || form || '|' || weight_g AS k,
                    percentile_cont(0.5) WITHIN GROUP (ORDER BY price_per_g) AS med
               FROM base WHERE price_per_g IS NOT NULL AND form IS NOT NULL
              GROUP BY product_type, form, weight_g HAVING count(*) >= 5) x) AS f,
          (SELECT jsonb_object_agg(product_type, med) FROM (
             SELECT product_type, percentile_cont(0.5) WITHIN GROUP (ORDER BY price_per_100mg_thc) AS med
               FROM base WHERE price_per_100mg_thc IS NOT NULL GROUP BY product_type HAVING count(*) >= 3) x) AS d),
      r AS (
        SELECT mi.id, mi.source, mi.source_item_id, mi.name, mi.brand, mi.product_type, mi.subtype, mi.strain_type,
               mi.strain_source, mi.form, mi.infused, mi.license_type, mi.thc::float8, mi.thc_unit, mi.thca::float8,
               mi.item_url, mi.image_url, mi.fetched_at, mi.deal_title,
               COALESCE(pm.to_key, mi.product_key, 'item:' || mi.id) AS pkey,
               p.tier, p.price::float8, p.original_price::float8, p.on_sale, p.label, p.weight_g::float8, p.weight_source,
               p.stock,
               p.flags, p.auto_flags, st.id AS store_id, st.name AS store_name, st.city, sm.miles, sm.drive_min,
               up.reported_price::float8 AS user_price, up.created_at AS user_price_at,
               e.disc_pct, e.eff,
               CASE WHEN mi.product_type = ANY($12) AND p.weight_g > 0 THEN round((e.eff / p.weight_g)::numeric, 2)::float8 END AS eff_ppg,
               CASE WHEN mi.product_type = ANY($13) AND mi.thc_mg > 0 THEN round((e.eff / mi.thc_mg * 100)::numeric, 2)::float8
                    WHEN mi.product_type = ANY($12) AND mi.thc_unit = '%' AND p.weight_g > 0 AND tt.total > 0
                    THEN round((e.eff / (p.weight_g * 10 * tt.total) * 100)::numeric, 2)::float8 END AS eff_per100,
               tx.rate AS tax_rate, sm.tax_included,
               CASE WHEN sm.tax_included THEN e.eff ELSE round((e.eff * (1 + tx.rate / 100))::numeric, 2)::float8 END AS after_tax,
               COALESCE((tm.f ->> (mi.product_type || '|' || mi.form || '|' || p.weight_g))::float8,
                        (tm.t ->> (mi.product_type || '|' || p.weight_g))::float8) AS typ_ppg,
               (tm.d ->> mi.product_type)::float8 AS typ_per100,
               ${fm.type} AS fm_type, ${fm.form} AS fm_form, ${fm.strain} AS fm_strain, ${fm.brand} AS fm_brand,
               ${fm.store} AS fm_store, ${fm.kind} AS fm_kind, ${fm.tier} AS fm_tier,
               flower_kind_of(mi.product_type, mi.subtype, mi.name, mi.infused) AS fkind, tier_of(mi.name) AS shelf
          FROM menu_items mi
          JOIN prices p ON p.menu_item_id = mi.id
          JOIN sm ON sm.store_id = mi.store_id
          JOIN stores st ON st.id = mi.store_id
          CROSS JOIN typmap tm
          LEFT JOIN product_merges pm ON pm.from_key = mi.product_key
          -- A user-reported price newer than the last menu price change, less than 14 days old. The newest report
          -- first; the price history is only looked at for a row that has one (most have none).
          LEFT JOIN LATERAL (
            SELECT rp.reported_price, rp.created_at FROM price_reports rp
             WHERE rp.menu_item_id = mi.id AND rp.tier = p.tier AND rp.kind = 'user_price' AND rp.status <> 'rejected'
               AND rp.created_at > now() - interval '14 days'
             ORDER BY rp.created_at DESC LIMIT 1) up0 ON true
          LEFT JOIN LATERAL (
            SELECT up0.reported_price, up0.created_at
             WHERE CASE WHEN up0.created_at IS NULL THEN false
                        ELSE up0.created_at > COALESCE((SELECT max(h.observed_at) FROM price_history h
                               WHERE h.source = mi.source AND h.source_item_id = mi.source_item_id AND h.tier = p.tier),
                             '-infinity'::timestamptz) END) up ON true
          -- "OFFSET 0" keeps each of these a step of its own, worked out once per row, instead of
          -- being copied into every expression that uses it.
          CROSS JOIN LATERAL (
            SELECT CASE WHEN $10 = 'best'
                        THEN GREATEST(COALESCE((SELECT max(d.pct) FROM disc d
                                                 WHERE (d.store_id IS NULL OR d.store_id = st.id)
                                                   AND (d.brand IS NULL OR lower(d.brand) = lower(mi.brand))), 0)::float8,
                                      sm.elig_pct)
                        ELSE 0 END AS disc_pct
            OFFSET 0) dp
          CROSS JOIN LATERAL (
            SELECT dp.disc_pct,
                   round(COALESCE(up.reported_price,
                                  CASE WHEN $10 = 'regular' THEN COALESCE(p.original_price, p.price) ELSE p.price END)
                         * (1 - dp.disc_pct / 100)::numeric, 2)::float8 AS eff
            OFFSET 0) e
          -- Total THC: THC plus THCa × 0.877 when the source lists THCa separately.
          CROSS JOIN LATERAL (
            SELECT CASE WHEN mi.thca IS NOT NULL THEN COALESCE(mi.thc, 0) + mi.thca * 0.877 ELSE mi.thc END AS total) tt
          CROSS JOIN LATERAL (
            SELECT CASE COALESCE($11, mi.license_type, st.license_type)
                     WHEN 'medical' THEN sm.tax_med WHEN 'recreational' THEN sm.tax_rec ELSE sm.tax_all END AS rate) tx
         WHERE mi.store_id = ANY($1::int[]) AND ${where.join(" AND ")}),
      scored AS (
        SELECT r.*,
               CASE WHEN r.original_price > r.eff THEN round(((r.original_price - r.eff) / r.original_price * 100)::numeric, 0)::float8 ELSE 0 END AS off_pct,
               CASE WHEN r.eff_ppg IS NOT NULL AND r.typ_ppg > 0 THEN round(((r.typ_ppg - r.eff_ppg) / r.typ_ppg * 100)::numeric, 0)::float8
                    WHEN r.eff_per100 IS NOT NULL AND r.typ_per100 > 0 AND r.product_type = ANY($13)
                    THEN round(((r.typ_per100 - r.eff_per100) / r.typ_per100 * 100)::numeric, 0)::float8 END AS vs_typical,
               extract(epoch FROM now() - r.fetched_at) / 3600 AS age_h
          FROM r),
      m AS (
        SELECT s.*, (fm_type AND fm_form AND fm_strain AND fm_brand AND fm_store AND fm_kind AND fm_tier) AS fm_all,
               round((0.4 * LEAST(s.off_pct, 60) + 0.6 * GREATEST(LEAST(COALESCE(s.vs_typical, 0), 80), -80)
                      - 0.3 * LEAST(s.miles, 60) - LEAST(s.age_h / 24, 14)
                      - 10 * (cardinality(s.flags) + cardinality(s.auto_flags)))::numeric, 1)::float8 AS deal_score
          FROM scored s),
      hit AS MATERIALIZED (SELECT * FROM m WHERE fm_all),
      -- The same product at the same size across stores: how many offers and stores, the price range, and which
      -- offer comes first. Worked out on just the keys and the sort columns, then the rows shown are fetched whole
      -- (sorting thousands of whole rows took most of a search's time).
      hk AS (
        SELECT h.id, h.tier, h.pkey, h.weight_g, h.store_id, h.eff, h.eff_ppg, h.eff_per100, h.after_tax, h.miles,
               h.drive_min, h.deal_score, h.store_name, h.name, h.thc, h.source
          FROM hit h),
      g1 AS (
        SELECT k.*, count(*) OVER w AS offers, min(k.eff) OVER w AS min_eff, max(k.eff) OVER w AS max_eff,
               row_number() OVER (w ORDER BY ${order}) AS rn,
               row_number() OVER (PARTITION BY k.pkey, COALESCE(k.weight_g, -1), k.store_id) AS store_rn
          FROM hk k
        WINDOW w AS (PARTITION BY k.pkey, COALESCE(k.weight_g, -1))),
      g2 AS (
        SELECT g1.*, sum((store_rn = 1)::int) OVER (PARTITION BY pkey, COALESCE(weight_g, -1)) AS group_stores FROM g1),
      top AS (
        SELECT g2.*, row_number() OVER (ORDER BY ${order}) AS ord FROM g2
         ${group ? "WHERE rn = 1" : ""}
         ORDER BY ${order}
         LIMIT ${limit}),
      items AS (
        SELECT h.*, t.offers, t.min_eff, t.max_eff, t.rn, t.store_rn, t.group_stores
          FROM top t JOIN hit h ON h.id = t.id AND h.tier = t.tier
         ORDER BY t.ord)
      SELECT
        (SELECT COALESCE(json_agg(i), '[]') FROM items i) AS items,
        (SELECT json_build_object('offers', count(*), 'stores', count(DISTINCT store_id)) FROM hit) AS total,
        (SELECT COALESCE(json_agg(x), '[]') FROM (
           SELECT store_id, min(eff_ppg) AS best_ppg, count(*) AS n FROM hit GROUP BY store_id) x) AS per_store,
        (SELECT COALESCE(json_agg(x), '[]') FROM (
           SELECT product_type, form, strain_type, brand, store_id, fkind, shelf, fm_type, fm_form, fm_strain, fm_brand,
                  fm_store, fm_kind, fm_tier, count(*) AS n
             FROM m GROUP BY 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14) x) AS facets,
        -- Terpenes the matching items list, most common first (most menus list none).
        (SELECT COALESCE(json_agg(x), '[]') FROM (
           SELECT initcap(lower(t->>'name')) AS value, count(DISTINCT h.id)::int AS count
             FROM hit h JOIN menu_items mi ON mi.id = h.id, jsonb_array_elements(COALESCE(mi.terpenes, '[]')) t
            WHERE t->>'name' IS NOT NULL GROUP BY 1 ORDER BY 2 DESC LIMIT 20) x) AS terps`;

    step("drive times done");
    if (process.env.POTHOLE_EXPLAIN_SEARCH && pick.length) {
      const plan = await db.query(`EXPLAIN (ANALYZE, BUFFERS) ${sql}`, args);
      console.log(plan.rows.map((x: Record<string, string>) => x["QUERY PLAN"]).join("\n"));
    }
    const out = pick.length
      ? (await db.query(sql, args)).rows[0]
      : { items: [], total: { offers: 0, stores: 0 }, per_store: [], facets: [], terps: [] };

    // ---- per-store best price, facets ----
    const perStore = new Map<number, { best_ppg: number | null; n: number }>(
      (out.per_store as { store_id: number; best_ppg: number | null; n: number }[]).map((x) => [x.store_id, x]));
    for (const s of stores) {
      const p = perStore.get(s.id);
      s.bestPricePerG = p?.best_ppg ?? null;
      s.matches = p?.n ?? 0;
    }
    type FRow = {
      product_type: string; form: string | null; strain_type: string | null; brand: string | null; store_id: number;
      fkind: string | null; shelf: string | null;
      fm_type: boolean; fm_form: boolean; fm_strain: boolean; fm_brand: boolean; fm_store: boolean; fm_kind: boolean;
      fm_tier: boolean; n: number;
    };
    const frows = out.facets as FRow[];
    const facet = (dim: (r: FRow) => string | null, own: keyof FRow, top = 60): Facet[] => {
      const counts = new Map<string, number>();
      for (const r of frows) {
        const others = (["fm_type", "fm_form", "fm_strain", "fm_brand", "fm_store", "fm_kind", "fm_tier"] as const)
          .filter((k) => k !== own).every((k) => r[k]);
        const v = dim(r);
        if (!others || v === null || v === "") continue;
        counts.set(v, (counts.get(v) ?? 0) + Number(r.n));
      }
      return [...counts].map(([value, count]) => ({ value, count })).sort((a, z) => z.count - a.count).slice(0, top);
    };
    const storeName = new Map(stores.map((s) => [String(s.id), s.name]));

    // ---- extra facts for the rows shown: price history badges, open reports ----
    const raw = out.items as Record<string, unknown>[];
    step("prices query done");
    const hist = raw.length
      ? (await db.query<{ i: string; tracked_since: string | null; min30: number | null; max30: number | null;
          sale_since: string | null; open_reports: number }>(
          `SELECT x.i,
                  (SELECT min(h.observed_at) FROM price_history h
                    WHERE h.source = x.source AND h.source_item_id = x.sid AND h.tier = x.tier) AS tracked_since,
                  (SELECT min(h.price)::float8 FROM price_history h WHERE h.source = x.source AND h.source_item_id = x.sid
                      AND h.tier = x.tier AND h.observed_at > now() - interval '30 days') AS min30,
                  (SELECT max(h.price)::float8 FROM price_history h WHERE h.source = x.source AND h.source_item_id = x.sid
                      AND h.tier = x.tier AND h.observed_at > now() - interval '30 days') AS max30,
                  (SELECT min(h.observed_at) FROM price_history h
                    WHERE h.source = x.source AND h.source_item_id = x.sid AND h.tier = x.tier AND h.on_sale
                      AND h.observed_at > COALESCE((SELECT max(h2.observed_at) FROM price_history h2
                            WHERE h2.source = x.source AND h2.source_item_id = x.sid AND h2.tier = x.tier
                              AND h2.on_sale IS NOT TRUE), '-infinity'::timestamptz)) AS sale_since,
                  (SELECT count(*)::int FROM price_reports rp WHERE rp.menu_item_id = x.item_id AND rp.tier = x.tier
                      AND rp.status = 'open' AND rp.kind <> 'user_price') AS open_reports
             FROM unnest($1::text[], $2::text[], $3::int[], $4::bigint[]) WITH ORDINALITY AS x(source, sid, tier, item_id, i)`,
          [raw.map((r) => r.source), raw.map((r) => r.source_item_id), raw.map((r) => r.tier), raw.map((r) => r.id)],
        )).rows
      : [];
    const histByI = new Map(hist.map((h) => [Number(h.i) - 1, h]));
    const storeById = new Map(stores.map((s) => [s.id, s]));

    step("history query done");
    const items: SearchItem[] = raw.map((r, i) => {
      const h = histByI.get(i);
      const st = storeById.get(r.store_id as number);
      const price = Number(r.price);
      const trackedDays = h?.tracked_since ? (now - Date.parse(h.tracked_since)) / 86400000 : 0;
      const lowestDays = h && trackedDays >= 7 && h.min30 !== null && price <= h.min30 && (h.max30 ?? 0) > price
        ? Math.min(30, Math.floor(trackedDays)) : null;
      const reasons: string[] = [];
      if (Number(r.off_pct) > 0) reasons.push(`${r.off_pct}% off`);
      if (r.vs_typical !== null && Number(r.vs_typical) >= 10) reasons.push(`${r.vs_typical}% under the typical price nearby`);
      if (r.vs_typical !== null && Number(r.vs_typical) <= -10) reasons.push(`${-Number(r.vs_typical)}% over the typical price nearby`);
      if (Number(r.disc_pct) > 0) reasons.push(`your ${r.disc_pct}% discount`);
      reasons.push(`${r.miles} mi away`);
      const ageH = Number(r.age_h);
      reasons.push(ageH < 24 ? "menu checked today" : `menu ${Math.round(ageH / 24)} d old`);
      if (lowestDays) reasons.push(`lowest price in ${lowestDays} days`);

      // How much to trust the price: age, data flags, a kept-back refresh, open reports.
      const notes: string[] = [];
      let conf = 100;
      if (ageH > 24) { const p = Math.min(40, Math.round(((ageH - 24) / 24) * 3)); conf -= p; notes.push(`menu ${Math.round(ageH / 24)} d old`); }
      const src = st?.sources.find((x) => x.source === r.source);
      if (src?.menuStatus === "kept") { conf -= 20; notes.push("last refresh was kept back"); }
      const flagCount = (r.flags as string[]).length + (r.auto_flags as string[]).length;
      if (flagCount) { conf -= 15 * flagCount; notes.push(`${flagCount} data problem${flagCount > 1 ? "s" : ""}`); }
      if (r.weight_source === "parsed from name") { conf -= 10; notes.push("size read from the name"); }
      if (h?.open_reports) { conf -= 10; notes.push(`${h.open_reports} open report${h.open_reports > 1 ? "s" : ""}`); }
      if (r.user_price !== null) notes.push("price reported by a user");

      return {
        id: Number(r.id), source: r.source as string, name: r.name as string, brand: r.brand as string | null,
        productType: r.product_type as string, subtype: r.subtype as string | null,
        strainType: r.strain_type as string | null, strainSource: r.strain_source as string | null,
        form: r.form as string | null, infused: r.infused as boolean | null, licenseType: r.license_type as string | null,
        thc: num(r.thc), thcUnit: r.thc_unit as string | null, thca: num(r.thca),
        itemUrl: r.item_url as string | null, imageUrl: r.image_url as string | null, fetchedAt: r.fetched_at as string,
        dealTitle: r.deal_title as string | null, productKey: r.pkey as string, tier: Number(r.tier),
        price, originalPrice: num(r.original_price), onSale: r.on_sale as boolean | null, label: r.label as string | null,
        weightG: num(r.weight_g), weightSource: r.weight_source as string | null, stock: num(r.stock),
        flags: r.flags as string[], autoFlags: r.auto_flags as string[],
        effPrice: Number(r.eff), effPricePerG: num(r.eff_ppg), effPricePer100mgThc: num(r.eff_per100),
        afterTax: Number(r.after_tax), taxRate: Number(r.tax_rate), taxIncluded: Boolean(r.tax_included),
        discountPct: Number(r.disc_pct), userPrice: num(r.user_price), userPriceAt: r.user_price_at as string | null,
        typicalPricePerG: r.typ_ppg === null ? null : Math.round(Number(r.typ_ppg) * 100) / 100,
        typicalPricePer100mg: r.typ_per100 === null ? null : Math.round(Number(r.typ_per100) * 100) / 100,
        dealScore: num(r.deal_score), dealReasons: reasons,
        confidence: Math.max(0, conf), confidenceNotes: notes,
        storeId: r.store_id as number, storeName: r.store_name as string, city: r.city as string | null,
        miles: Number(r.miles), driveMin: num(r.drive_min),
        groupOffers: Number(r.offers ?? 1), groupStores: Number(r.group_stores ?? 1),
        groupMin: num(r.min_eff), groupMax: num(r.max_eff),
        lowestDays, saleSince: r.on_sale ? h?.sale_since ?? null : null, openReports: h?.open_reports ?? 0,
      };
    });

    step("rows built");
    const fetched = stores.flatMap((s) => s.sources.map((x) => x.menuFetchedAt).filter(Boolean) as string[]).sort();
    return {
      area: JSON.parse(areaGeo.geojson),
      areaSqMi: Math.round(Number(areaGeo.sq_mi)),
      centers,
      stores,
      items,
      total: out.total as { offers: number; stores: number },
      facets: {
        productTypes: facet((r) => r.product_type, "fm_type"),
        forms: facet((r) => r.form, "fm_form"),
        strainTypes: facet((r) => r.strain_type, "fm_strain"),
        brands: facet((r) => r.brand, "fm_brand", 80),
        stores: facet((r) => String(r.store_id), "fm_store", 200).map((x) => ({ ...x, label: storeName.get(x.value) })),
        flowerKinds: facet((r) => r.fkind, "fm_kind"),
        tiers: facet((r) => r.shelf, "fm_tier"),
        terpenes: (out.terps ?? []) as Facet[],
      },
      refreshed: { newest: fetched.at(-1) ?? null, oldest: fetched[0] ?? null },
      warnings,
    };
  } catch (e) {
    if ((e as { code?: string }).code === "57014") {
      throw new SearchError("That area has too many prices to compare at once. Pick a product type or size, or a smaller area.", 504);
    }
    throw e;
  } finally {
    await db.query("RESET statement_timeout").catch(() => undefined);
    db.release();
  }
}
