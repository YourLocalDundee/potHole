// SQL pieces shared by the search and trip APIs.
import { z } from "zod";

export const MILES = 1609.344;

const Position = z.array(z.number()).min(2).max(3);
const Ring = z.array(Position).min(4);

export const Geometry = z.discriminatedUnion("type", [
  z.object({ type: z.literal("Point"), coordinates: Position }),
  z.object({ type: z.literal("MultiPoint"), coordinates: z.array(Position).min(1).max(20) }),
  z.object({ type: z.literal("Polygon"), coordinates: z.array(Ring).min(1) }),
  z.object({ type: z.literal("MultiPolygon"), coordinates: z.array(z.array(Ring).min(1)).min(1) }),
]);
export type GeometryT = z.infer<typeof Geometry>;

/** Several shapes (pins and drawn areas) as one GeoJSON geometry for the area SQL. */
export function combine(shapes: GeometryT[]): GeoJSON.Geometry {
  if (shapes.length === 1) return shapes[0] as GeoJSON.Geometry;
  return { type: "GeometryCollection", geometries: shapes as GeoJSON.Geometry[] };
}

/** True when every shape is a pin (a pin needs a travel distance, drive time or "nearest"). */
export const onlyPins = (shapes: GeometryT[]) => shapes.every((s) => s.type === "Point" || s.type === "MultiPoint");

/**
 * The search area: each drawn shape grown by the travel distance, joined with any drive-time
 * areas, merged into one, then cut to the state. `center` holds one point per shape.
 * Parameters: $1 shapes GeoJSON, $2 travel miles, $3 state code or NULL, $4 drive-time areas GeoJSON or NULL.
 */
export const AREA_SQL = `
  WITH input AS (SELECT ST_SetSRID(ST_GeomFromGeoJSON($1), 4326) AS g),
  parts AS (SELECT ST_MakeValid((ST_Dump(input.g)).geom) AS g FROM input),
  extra AS (SELECT ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON($4::text), 4326)) AS g WHERE $4::text IS NOT NULL),
  grown AS (
    SELECT ST_Multi(ST_CollectionExtract(ST_UnaryUnion(ST_Collect(x.g)), 3)) AS g FROM (
      SELECT CASE WHEN $2::float8 > 0
                  THEN ST_Buffer(parts.g::geography, $2::float8 * ${MILES})::geometry
                  ELSE parts.g END AS g
        FROM parts
      UNION ALL SELECT g FROM extra) x),
  centers AS (SELECT ST_Collect(ST_PointOnSurface(parts.g)) AS c FROM parts),
  area AS (
    SELECT CASE WHEN $3::text IS NULL THEN grown.g
                ELSE ST_Intersection(grown.g, (SELECT geom FROM states WHERE stusps = $3)) END AS g,
           centers.c AS center
      FROM grown, centers)`;

export const SERVICES = ["storefront", "pickup", "delivery"] as const;

// Words that say nothing about which product ("cannabis infused sugar cones").
const GENERIC_WORDS = new Set(["cannabis", "marijuana", "weed", "marihuana", "product", "products", "dispensary"]);

/**
 * The name, strain or brand text as words, each matched on its own and in any order, a plural also matching the
 * singular: "sugar cones" finds "Sugar Cone" (2026-10-20; the whole text used to have to appear as typed).
 */
export function textWords(text: string | undefined): string[] {
  return (text ?? "").toLowerCase().split(/[\s-]+/)
    .filter((w) => w && !GENERIC_WORDS.has(w))
    .map((w) => (w.length > 3 && w.endsWith("s") && !w.endsWith("ss") ? w.slice(0, -1) : w))
    .map((w) => w.replace(/[\\%_]/g, (c) => `\\${c}`));
}

export const ItemFilters = z.object({
  productTypes: z.array(z.string()).optional(),
  sizesG: z.array(z.number().positive()).optional(),
  text: z.string().optional(),
  brand: z.string().optional(),
  forms: z.array(z.string()).optional(), // concentrate / vape type
  strainTypes: z.array(z.string()).optional(),
  infused: z.enum(["only", "exclude"]).optional(),
  minThcPct: z.number().optional(),
  maxPrice: z.number().optional(),
  maxPricePerG: z.number().optional(),
  onSaleOnly: z.boolean().optional(),
  license: z.enum(["medical", "recreational"]).optional(), // who can buy it
  hideFlagged: z.boolean().optional(),
  // Include or leave out chosen stores and brands.
  storeIds: z.array(z.number().int()).optional(),
  excludeStoreIds: z.array(z.number().int()).optional(),
  brands: z.array(z.string()).optional(),
  excludeBrands: z.array(z.string()).optional(),
  // Only stores that offer this (storefront, pickup, delivery).
  services: z.array(z.enum(SERVICES)).optional(),
  terpenes: z.array(z.string()).optional(),
  // Deals: only items on a deal of these kinds (sale, pct_off, dollar_off, bogo, bundle, loyalty).
  dealKinds: z.array(z.string()).optional(),
  // Flower by the stores' own labels (flower_kind_of in db/schema.sql): only these, or all but these.
  flowerKinds: z.array(z.string()).optional(),
  excludeFlowerKinds: z.array(z.string()).optional(),
  // The shelf stores put in names (tier_of): Exotic, Top shelf, Mids, ...
  tiers: z.array(z.string()).optional(),
});
export type ItemFiltersT = z.infer<typeof ItemFilters>;

/** WHERE clauses for menu_items (mi), prices (p) and stores (st). Pushes values onto `args`. */
export function itemWhere(f: ItemFiltersT, args: unknown[]): string[] {
  const where: string[] = [`mi.removed_at IS NULL`, `p.hidden_by_report IS NULL`];
  const add = (sql: string, v: unknown) => {
    args.push(v);
    where.push(sql.replaceAll("?", `$${args.length}`));
  };
  if (f.productTypes?.length) add(`mi.product_type = ANY(?)`, f.productTypes);
  if (f.sizesG?.length) add(`EXISTS (SELECT 1 FROM unnest(?::numeric[]) s WHERE abs(p.weight_g - s) <= 0.05)`, f.sizesG);
  for (const w of textWords(f.text)) add(`(mi.name ILIKE ? OR mi.subtype ILIKE ? OR mi.brand ILIKE ?)`, `%${w}%`);
  if (f.brand) add(`mi.brand ILIKE ?`, `%${f.brand}%`);
  if (f.forms?.length) add(`mi.form = ANY(?)`, f.forms);
  if (f.strainTypes?.length) add(`mi.strain_type = ANY(?)`, f.strainTypes);
  if (f.infused === "only") where.push(`mi.infused IS TRUE`);
  if (f.infused === "exclude") where.push(`mi.infused IS NOT TRUE`);
  if (f.minThcPct !== undefined) add(`mi.thc_unit = '%' AND mi.thc >= ?`, f.minThcPct);
  if (f.maxPrice !== undefined) add(`p.price <= ?`, f.maxPrice);
  if (f.maxPricePerG !== undefined) add(`p.price_per_g <= ?`, f.maxPricePerG);
  if (f.onSaleOnly) where.push(`p.on_sale`);
  // The item's own license when the source gives one. Otherwise the store's: a medical-only
  // store's items are medical, a recreational-only store's are recreational, and items at a
  // store that sells both (or doesn't say) are kept because they can't be told apart.
  // A medical card holder sees recreational items too, marked R (Joseph, 2026-10-18); a recreational buyer only what
  // anyone may buy.
  if (f.license === "recreational") {
    add(`(mi.license_type = ? OR (mi.license_type IS NULL AND (st.license_type IS NULL OR st.license_type NOT IN ('medical', 'recreational') OR st.license_type = ?)))`, f.license);
  }
  if (f.hideFlagged) where.push(`p.flags = '{}' AND p.auto_flags = '{}'`);
  if (f.storeIds?.length) add(`st.id = ANY(?)`, f.storeIds);
  if (f.excludeStoreIds?.length) add(`NOT (st.id = ANY(?))`, f.excludeStoreIds);
  if (f.brands?.length) add(`lower(mi.brand) = ANY(?)`, f.brands.map((b) => b.toLowerCase()));
  if (f.excludeBrands?.length) add(`(mi.brand IS NULL OR NOT (lower(mi.brand) = ANY(?)))`, f.excludeBrands.map((b) => b.toLowerCase()));
  if (f.services?.length) add(`st.services && ?::text[]`, f.services);
  if (f.terpenes?.length) {
    add(`EXISTS (SELECT 1 FROM jsonb_array_elements(mi.terpenes) t WHERE lower(t->>'name') = ANY(?))`,
      f.terpenes.map((t) => t.toLowerCase()));
  }
  // The item's own deal, of the kinds picked. A sale price with no deal title counts as "Sale". Store-wide deals
  // aren't per item, so they're on the Store deals list instead (this used to match every item at such a store).
  if (f.dealKinds?.length) {
    args.push(f.dealKinds);
    const parts = [`deal_kind_of(mi.deal_title) = ANY($${args.length})`];
    if (f.dealKinds.includes("sale")) parts.push(`(p.on_sale AND deal_kind_of(mi.deal_title) IS NULL)`);
    where.push(`(${parts.join(" OR ")})`);
  }
  if (f.flowerKinds?.length) add(`flower_kind_of(mi.product_type, mi.subtype, mi.name, mi.infused) = ANY(?)`, f.flowerKinds);
  if (f.excludeFlowerKinds?.length) {
    add(`(flower_kind_of(mi.product_type, mi.subtype, mi.name, mi.infused) IS NULL OR NOT (flower_kind_of(mi.product_type, mi.subtype, mi.name, mi.infused) = ANY(?)))`, f.excludeFlowerKinds);
  }
  if (f.tiers?.length) add(`tier_of(mi.name) = ANY(?)`, f.tiers);
  return where;
}
