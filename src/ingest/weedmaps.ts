// Weedmaps adapter. Uses the same public JSON endpoints the weedmaps.com pages load.
import { getJson } from "./http";
import type { NormalizedItem, NormalizedPrice, SourceStore } from "./types";
import { toStateCode } from "../lib/states";
import { fromWeedmaps } from "../lib/hours";
import { classifyDeal, dealsFromText } from "../lib/deals";
import { packSize, packTier, productKey, splitName, strainFromName, type BrandFinder } from "../lib/products";
import {
  DOSE_TYPES, GRAMS_PER_OUNCE, isInfused, packThcMg, parseQuantity, productForm, pricePer100mg, pricePerGram, round,
  weightFromName, weightsConflict,
} from "../lib/normalize";

const API = "https://api-g.weedmaps.com/discovery/v1";
const LISTING_PAGE = 100; // API maximum is larger, 100 keeps responses small
const MENU_PAGE = 99; // API maximum since 2026-11-25 (100 or more is refused with 406; was 150)

/* eslint-disable @typescript-eslint/no-explicit-any */
type Raw = any;

export interface BBox { minLat: number; minLon: number; maxLat: number; maxLon: number }

export async function listStores(bbox: BBox): Promise<Raw[]> {
  const out: Raw[] = [];
  for (let page = 1; ; page++) {
    const url =
      `${API}/listings?filter%5Bplural_types%5D%5B%5D=dispensaries` +
      `&filter%5Bbounding_box%5D=${bbox.minLat},${bbox.minLon},${bbox.maxLat},${bbox.maxLon}` +
      `&page_size=${LISTING_PAGE}&page=${page}`;
    const d = await getJson<Raw>(url);
    const listings: Raw[] = d.data?.listings ?? [];
    out.push(...listings);
    const total: number = d.meta?.total_listings ?? 0;
    if (listings.length === 0 || page * LISTING_PAGE >= total) break;
  }
  return out;
}

export async function fetchDetail(slug: string): Promise<Raw> {
  return getJson<Raw>(`${API}/listings/dispensaries/${slug}`);
}

export async function fetchMenu(slug: string, categorySlugs: string[] = []): Promise<{ items: Raw[]; meta: Raw }> {
  const items: Raw[] = [];
  let meta: Raw = {};
  const cats = categorySlugs.map((c) => `&filter%5Bcategory_slugs%5D%5B%5D=${encodeURIComponent(c)}`).join("");
  for (let page = 1; ; page++) {
    const d = await getJson<Raw>(
      `${API}/listings/dispensaries/${slug}/menu_items?page_size=${MENU_PAGE}&page=${page}${cats}`,
    );
    if (page === 1) meta = d.meta ?? {};
    const batch: Raw[] = d.data?.menu_items ?? [];
    items.push(...batch);
    if (batch.length === 0 || page * MENU_PAGE >= (d.meta?.total_menu_items ?? 0)) break;
  }
  if (meta.total_menu_items !== undefined && items.length !== meta.total_menu_items) {
    throw new Error(`${slug}: got ${items.length} menu items, Weedmaps says ${meta.total_menu_items}`);
  }
  return { items, meta };
}

const DEALS_PAGE = 100;

/**
 * Weedmaps' deals feed for the circle around a box (center to corner), every page. The feed
 * ignores a bounding box on its own, so it's asked by center and radius; callers keep only the
 * deals of stores they want.
 */
export async function fetchDeals(bbox: BBox): Promise<Raw[]> {
  const lat = (bbox.minLat + bbox.maxLat) / 2;
  const lon = (bbox.minLon + bbox.maxLon) / 2;
  const dLat = (bbox.maxLat - bbox.minLat) / 2;
  const dLon = ((bbox.maxLon - bbox.minLon) / 2) * Math.cos((lat * Math.PI) / 180);
  const miles = Math.ceil(Math.hypot(dLat, dLon) * 69.1) + 1;
  const out: Raw[] = [];
  for (let page = 1; ; page++) {
    const d = await getJson<Raw>(
      `${API}/deals?latlng=${lat.toFixed(4)},${lon.toFixed(4)}&filter%5Bbounding_radius%5D=${miles}mi` +
      `&page_size=${DEALS_PAGE}&page=${page}`,
    );
    const batch: Raw[] = d.data?.deals ?? [];
    out.push(...batch);
    if (batch.length === 0 || page * DEALS_PAGE >= (d.meta?.total_deals ?? 0)) break;
  }
  return out;
}

/** Prefix of the deal ids that come from the deals feed (not from the store's own text). */
export const FEED_DEAL_PREFIX = "deal:";

/**
 * One feed deal as deal rows: the deal itself, plus the separate deal lines its text lists
 * ("$10 SHAKE IS BACK! ... FLOWER OZ DOWN TO $45!").
 */
export function feedDeals(deal: Raw, now = Date.now()): SourceStore["deals"] {
  const title = String(deal.title ?? "").trim();
  if (!title) return [];
  const code: string | null = deal.discount?.code ?? deal.price_rule?.codes?.[0] ?? null;
  const discountLabel = code ? `Code ${code}` : null;
  // expires_in counts down to the end of the deal's day; each refresh renews it.
  const endsAt = typeof deal.expires_in === "number" && deal.expires_in > 0
    ? new Date(now + deal.expires_in * 1000).toISOString() : null;
  const firstTime = deal.first_time_customer === true;
  const withFeed = (x: ReturnType<typeof classifyDeal>, id: string) => ({
    ...x,
    eligibility: firstTime && !x.eligibility.includes("first_time") ? [...x.eligibility, "first_time" as const] : x.eligibility,
    endsAt: x.endsAt ?? endsAt,
    sourceDealId: id,
    discountLabel,
  });
  const base = `${FEED_DEAL_PREFIX}${deal.id}`;
  // The deal's own text, kept whole for the Store deals list (a title alone can say little: "Spooky Deals!!!").
  const plain = String(deal.body ?? "").replace(/<[^>]+>/g, " ").replace(/&nbsp;/g, " ").replace(/&amp;/g, "&")
    .replace(/\s+/g, " ").trim();
  const detail = plain && plain.toLowerCase() !== title.toLowerCase() ? plain.slice(0, 600) : null;
  const rows: SourceStore["deals"] = [{ ...withFeed(classifyDeal(title, discountLabel), base), detail }];
  // Deal texts list their deals between emoji or "!!!" rather than on separate lines.
  const body = String(deal.body ?? "")
    .replace(/[\p{Extended_Pictographic}\u{FE0F}\u{200D}]+/gu, "\n")
    .replace(/!{2,}\s*/g, "!\n");
  const seen = new Set([title.toLowerCase()]);
  // A text that is one deal is already the first row's detail; listing it again showed the deal twice (2026-10-19).
  const words = (t: string) => t.toLowerCase().replace(/[^a-z0-9$%]+/g, "");
  for (const line of dealsFromText(body)) {
    const key = line.title.toLowerCase();
    if (seen.has(key) || (detail && words(line.title) === words(detail))) continue;
    seen.add(key);
    rows.push(withFeed(line, `${base}:${hashId(key)}`));
  }
  return rows;
}

const OUT_THE_DOOR =/\b(otd|out[- ]the[- ]door|tax[- ]included|taxes included|includes? tax)/i;

const storeText = (l: Raw) =>
  [l.intro_body, l.description, l.announcement, l.first_time_announcement].filter(Boolean).join("\n");

/** True when the store's own description says its prices include tax. */
export function saysOutTheDoor(detail: Raw): boolean {
  const l = detail?.data?.listing ?? {};
  return OUT_THE_DOOR.test(storeText(l).replace(/<[^>]+>/g, " "));
}

// Weedmaps' paid listing levels. "free" is the unpaid one.
const PAID_LEVELS = new Set(["basic", "listing_plus", "premium", "featured"]);

/** A short stable id for a deal line, so the same text keeps the same row. */
function hashId(text: string): string {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return (h >>> 0).toString(36);
}

export function toSourceStore(
  l: Raw,
  extra: {
    taxesIncludedFlag?: boolean | null; saysOutTheDoor?: boolean | null; detail?: Raw;
    /** This store's deals from the deals feed; null when the feed couldn't be read (keep the old ones). */
    feedDeals?: SourceStore["deals"] | null;
  } = {},
): SourceStore {
  const d = extra.detail?.data?.listing ?? {};
  return {
    source: "weedmaps",
    sourceStoreId: String(l.id),
    slug: l.slug,
    name: l.name,
    address: l.address ?? null,
    city: l.city ?? null,
    state: toStateCode(l.state),
    zip: l.zip_code ?? null,
    phone: l.phone_number ?? null,
    lat: l.latitude,
    lon: l.longitude,
    menuUrl: l.web_url ?? `https://weedmaps.com/dispensaries/${l.slug}`,
    hasMenu: (l.menu_items_count ?? 0) > 0,
    taxesIncludedFlag: extra.taxesIncludedFlag ?? null,
    saysOutTheDoor: extra.saysOutTheDoor ?? null,
    hours: fromWeedmaps(d.business_hours),
    timezone: d.timezone ?? l.timezone ?? null,
    licenseType: d.license_type ?? l.license_type ?? null,
    licenseNumber: d.license_number || d.licenses?.[0]?.number || null,
    services: d.retailer_services ?? l.retailer_services ?? null,
    paidPlacement: PAID_LEVELS.has(d.package_level ?? l.package_level) ? `Weedmaps ${d.package_level ?? l.package_level}` : null,
    website: d.website || null,
    deals: [
      ...dealsFromText(storeText(d)).map((x) => ({
        ...x, sourceDealId: `${l.id}:${hashId(x.title.toLowerCase())}`, discountLabel: null,
      })),
      ...(extra.feedDeals ?? []),
    ],
    keepDealsPrefix: extra.feedDeals === null ? FEED_DEAL_PREFIX : null,
    raw: l,
  };
}

export function normalizeItem(i: Raw, storeSlug: string, brands?: BrandFinder): NormalizedItem {
  const ec = i.edge_category ?? {};
  const productType: string = ec.ancestors?.[0]?.name ?? ec.name ?? "Other";
  const agg = i.metrics?.aggregates ?? {};
  const thc: number | null = agg.thc || null;
  const thcUnit: string | null = thc ? agg.thc_unit ?? null : null;
  const thcMg = thcUnit === "mg" ? thc : null;
  const cbd: number | null = agg.cbd || null;
  const cbdUnit: string | null = cbd ? agg.cbd_unit ?? null : null;
  const subtype: string | null = ec.name ?? null;
  // Weedmaps' "category" mixes product kinds with strain types and defaults to Indica, so it
  // is never used. The strain type is what the name says, then the genetics tag.
  const genetics: string | null = i.genetics_tag?.name ?? null;
  const fromName = strainFromName(i.name ?? "");
  const fromTag = genetics && ["Indica", "Sativa", "Hybrid"].includes(genetics) ? genetics : null;
  const strainType = fromName ?? fromTag;
  const strainSource = fromName ? "name" : fromTag ? "genetics tag" : null;
  const nameWeight = weightFromName(i.name ?? "");
  const pack = packSize(i.name ?? "");
  const dose = DOSE_TYPES.has(productType);
  const packMg = dose ? packThcMg(Number(i.price?.compliance_net_mg) || null, thcMg, i.name ?? "") : thcMg;

  type Tier = Omit<NormalizedPrice, "tier" | "pricePerG" | "pricePer100mgThc" | "flags">;
  const tiers: Tier[] = [];
  const p = i.prices ?? {};
  for (const key of ["gram", "ounce"] as const) {
    for (const t of p[key] ?? []) {
      const w = t.weight ?? {};
      const grams = w.unit === "g" ? w.value : w.unit === "oz" && w.value != null ? w.value * GRAMS_PER_OUNCE : null;
      tiers.push({
        price: t.price, originalPrice: t.original_price ?? null, onSale: t.on_sale ?? null,
        label: t.label ?? null, weightG: grams, weightSource: `price tier (${key})`,
      });
    }
  }
  if (tiers.length === 0) {
    const pr = i.price ?? {};
    let grams: number | null = null;
    let source = "";
    const qty = parseQuantity(pr.quantity);
    if (pr.unit === "gram" && qty) { grams = qty; source = "price unit (gram)"; }
    else if (pr.unit === "ounce" && qty) { grams = qty * GRAMS_PER_OUNCE; source = "price unit (ounce)"; }
    // On edibles and drinks the compliance amount is the package's THC, not its weight, and grams mean nothing.
    else if (pr.compliance_net_mg && !dose) { grams = pr.compliance_net_mg / 1000; source = "compliance net weight"; }
    else if (nameWeight && !dose) { grams = nameWeight; source = "parsed from name"; }
    if (pr.price != null) {
      tiers.push({
        price: pr.price, originalPrice: pr.original_price ?? null, onSale: pr.on_sale ?? null,
        label: pr.label ?? null, weightG: grams, weightSource: source,
      });
    }
  }

  // A multipack listed at the size of one piece ("5pk 0.5g" sold as 0.5 g) is priced for the pack.
  tiers.splice(0, tiers.length, ...packTier(tiers, pack));

  const prices: NormalizedPrice[] = tiers.map((t, idx) => {
    const flags: string[] = [];
    if (
      tiers.length === 1 && t.weightG && nameWeight && !pack && !dose &&
      t.weightSource !== "parsed from name" && weightsConflict(t.weightG, nameWeight)
    ) {
      flags.push(`name says ${nameWeight} g but price is for ${round(t.weightG, 3)} g`);
    }
    return {
      ...t,
      tier: idx + 1,
      weightG: round(t.weightG, 3),
      pricePerG: pricePerGram(t.price, t.weightG, productType),
      pricePer100mgThc: pricePer100mg(t.price, packMg, productType),
      flags,
    };
  });

  const brand: string | null = i.brand_endorsement?.brand_name ?? null;
  // With no brand from Weedmaps, a known brand in the name still groups the product with the same one elsewhere.
  const keyBrand = brand ?? brands?.find(i.name ?? "") ?? null;
  const cannabinoids: Raw[] = i.metrics?.cannabinoids ?? [];
  const thca = cannabinoids.find((c) => c.code === "thca" && c.unit === "%")?.value ?? null;
  const terpenes: Raw[] = i.metrics?.terpenes ?? [];
  const image: string | null = i.avatar_image?.original_url ?? null;
  const dealText = i.current_deal_title ?? i.price?.discount_label ?? null;

  return {
    sourceItemId: String(i.id),
    name: i.name,
    brand,
    productType,
    subtype,
    strainType,
    form: productForm(productType, subtype, i.name ?? ""),
    infused: isInfused(productType, subtype, i.name ?? ""),
    thc,
    thcUnit,
    thcMg,
    cbd,
    cbdUnit,
    itemUrl: `https://weedmaps.com/dispensaries/${storeSlug}/menu/${i.slug}`,
    sourceUpdatedAt: i.updated_at ?? null,
    licenseType: i.license_type === "medical" || i.license_type === "recreational" ? i.license_type : null,
    productKey: productKey(i.name ?? "", keyBrand, productType, thcMg),
    // Weedmaps' brand catalog id: the same id at two stores is the same product.
    catalogId: i.brand_endorsement?.product_id ? `wm:${i.brand_endorsement.product_id}` : null,
    imageUrl: image && !/placeholder/i.test(image) ? image : null,
    nameParts: splitName(i.name ?? "", keyBrand, productType),
    strainSource,
    thca,
    terpenes: terpenes.length
      ? terpenes.map((t) => ({ name: String(t.name ?? t.code ?? ""), value: t.value ?? null, unit: t.unit ?? null }))
      : null,
    dealTitle: dealText ? classifyDeal(dealText).title : null,
    packCount: pack?.count ?? null,
    prices,
  };
}
