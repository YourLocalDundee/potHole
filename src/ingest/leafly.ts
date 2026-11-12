// Leafly adapter: store lists from the public city pages, and store details, deals and menus from
// the JSON API (consumer-api.leafly.com) that Leafly's own pages call. Leafly's menu web pages show
// a Cloudflare challenge to Node's fetch (curl gets them from home), so they aren't used; the JSON
// API answers (HANDOFF.md, "Step 3 checks").
import { getJson, getText } from "./http";
import type { NormalizedItem, NormalizedPrice, SourceStore } from "./types";
import { toStateCode } from "../lib/states";
import { fromLeafly } from "../lib/hours";
import { classifyDeal, type Eligibility } from "../lib/deals";
import { packSize, packTier, productKey, splitName, strainFromName, type BrandFinder } from "../lib/products";
import {
  DOSE_TYPES, GRAMS_PER_OUNCE, isInfused, pricePer100mg, pricePerGram, productForm, round, weightFromName, weightsConflict,
} from "../lib/normalize";

/* eslint-disable @typescript-eslint/no-explicit-any */
type Raw = any;

function nextData(html: string): Raw | null {
  const m = html.match(/<script id="__NEXT_DATA__" type="application\/json">([\s\S]*?)<\/script>/);
  return m ? JSON.parse(m[1]) : null;
}

/** Stores on one Leafly city page, e.g. ("oklahoma", "miami", 1). */
export async function cityPage(stateSlug: string, town: string, page: number):
  Promise<{ stores: Raw[]; maxMiles: number; total: number | null }> {
  const url = `https://www.leafly.com/dispensaries/${stateSlug}${town ? `/${town}` : ""}${page > 1 ? `?page=${page}` : ""}`;
  const d = nextData(await getText(url));
  return storesOnPage(d?.props?.pageProps?.storeLocatorResults ?? {});
}

/** A city page's `storeLocatorResults` as its stores, how far they reach, and the total Leafly gives. */
export function storesOnPage(results: Raw): { stores: Raw[]; maxMiles: number; total: number | null } {
  const data = results.data ?? {};
  // Sponsored and spotlight results are paid placements; they're tagged, never ranked higher.
  const stores: Raw[] = [
    ...(data.organicStores ?? []),
    ...(data.sponsoredStores ?? []).map((s: Raw) => ({ ...s, _placement: "sponsored" })),
    ...(data.spotlightStores ?? []).map((s: Raw) => ({ ...s, _placement: "spotlight" })),
  ];
  const maxMiles = Math.max(0, ...stores.map((s) => s.distanceMi ?? 0));
  const total = results.metadata?.pagination?.totalCount ?? results.metadata?.totalCount ?? null;
  return { stores, maxMiles, total: typeof total === "number" ? total : null };
}

/** Leafly's listings stop at 300 stores (10 pages of 30; page 11 is a 404), seen 2026-10-19. */
export const LISTING_CAP = 300;
const PER_PAGE = 30;
const past404 = (e: unknown, page: number) => page > 1 && /^404 /.test((e as Error).message);

/** Walks a city's pages until results get farther than `radiusMiles`. */
export async function listStoresNearTown(stateSlug: string, town: string, radiusMiles = 40, maxPages = 5): Promise<Raw[]> {
  return (await townStores(stateSlug, town, radiusMiles, maxPages)).stores;
}

/** A town's pages, and how far they reached (Infinity when the list ended first). */
export async function townStores(stateSlug: string, town: string, radiusMiles = 40, maxPages = 5):
  Promise<{ stores: Raw[]; reachMiles: number }> {
  const out: Raw[] = [];
  let reach = 0;
  for (let page = 1; page <= maxPages; page++) {
    let r;
    try {
      r = await cityPage(stateSlug, town, page);
    } catch (e) {
      if (past404(e, page)) return { stores: out, reachMiles: reach };
      throw e;
    }
    out.push(...r.stores);
    reach = r.maxMiles;
    if (r.stores.length < PER_PAGE || (r.total !== null && page * PER_PAGE >= r.total)) {
      return { stores: out, reachMiles: r.total !== null && r.total >= LISTING_CAP ? reach : Infinity };
    }
    if (r.maxMiles > radiusMiles) break;
  }
  return { stores: out, reachMiles: reach };
}

/**
 * The stores on a state's Leafly page (`/dispensaries/oklahoma?page=N`, 30 a page, nearest the middle of the state
 * first), for a whole-state area without a town list. Oklahoma: 1,113 stores on 38 pages (2026-10-18); since about
 * 2026-10-19 Leafly stops at 300, so a bigger state is `capped` and its town pages fill in the rest.
 */
export async function listStoresInState(stateSlug: string, log?: (l: string) => void, maxPages = 200):
  Promise<{ stores: Raw[]; capped: boolean }> {
  const out: Raw[] = [];
  let total: number | null = null;
  for (let page = 1; page <= maxPages; page++) {
    let r;
    try {
      r = await cityPage(stateSlug, "", page);
    } catch (e) {
      // Past the last page Leafly answers 404 (it used to keep paging).
      if (past404(e, page)) break;
      throw e;
    }
    out.push(...r.stores);
    total = r.total ?? total;
    if (page % 10 === 0) log?.(`leafly: ${stateSlug} page ${page}, ${out.length} stores so far`);
    if (r.stores.length < PER_PAGE || (total !== null && page * PER_PAGE >= total)) break;
  }
  // At the cap the page stopped short: the rest of the state comes from its town pages (run.ts).
  return { stores: out, capped: total !== null && total >= LISTING_CAP };
}

// Leafly's paid listing tiers. "info" is the free one.
const PAID_TIERS = new Set(["basic", "standard", "pro", "premium"]);

export function toSourceStore(s: Raw): SourceStore {
  const a = s.address ?? {};
  const placement = s._placement
    ? `Leafly ${s._placement}`
    : s.merchandisingCampaignId ? "Leafly sponsored"
    : PAID_TIERS.has(s.featureTier) ? `Leafly ${s.featureTier}` : null;
  const deal = s.mostRecentActiveDeal;
  return {
    source: "leafly",
    sourceStoreId: String(s.id),
    slug: s.slug,
    name: s.name,
    address: [a.address1, a.address2].filter(Boolean).join(" ") || null,
    city: a.city ?? null,
    state: toStateCode(a.state),
    zip: a.zip ?? null,
    phone: s.phone ?? null,
    lat: a.lat,
    lon: a.lon,
    menuUrl: `https://www.leafly.com${s.path ?? `/dispensary-info/${s.slug}`}`,
    hasMenu: s.hasMenuItems ?? null,
    taxesIncludedFlag: null,
    saysOutTheDoor: null,
    hours: fromLeafly(s.schedules, s.openStatus?.isOpen24Hours === true),
    timezone: s.timeZone ?? null,
    licenseType: s.mainTag === "MED" ? "medical" : s.mainTag === "REC" ? "recreational" : null,
    licenseNumber: null,
    services: null,
    paidPlacement: placement,
    website: null,
    deals: deal?.title
      ? [{
          ...classifyDeal(deal.title, deal.discountLabel ?? null, deal.externalKind ?? null),
          sourceDealId: String(deal.id), discountLabel: deal.discountLabel ?? null,
        }]
      : [],
    // The menu page's deals are only replaced when the menu is refreshed.
    keepDealsPrefix: MENU_DEAL_PREFIX,
    raw: s,
  };
}

const CONSUMER_API = "https://consumer-api.leafly.com/api/dispensaries/v1";
const MENU_PAGE = 50; // the API's largest page; 100 is refused
const MENU_DELAY_MS = 3000;
/** Menus Leafly hasn't seen updated in this many days are skipped (Joseph, 2026-10-16). */
export const STALE_MENU_DAYS = 30;
/** Prefix of the ids of deals read from a store's menu page (not the city page). */
export const MENU_DEAL_PREFIX = "menu:";

export interface MenuPage { dispensary: Raw; deals: Raw[]; totalItems: number }

/** What the store's menu page shows: store details (last menu update, license, website) and its deals. */
export async function fetchMenuPage(slug: string): Promise<MenuPage> {
  const d = await getJson<Raw>(`${CONSUMER_API}/${slug}`, MENU_DELAY_MS);
  const dispensary = d?.data ?? d;
  if (!dispensary || typeof dispensary !== "object" || !("hasMenuItems" in dispensary)) {
    throw new Error(`${slug}: no store details from Leafly`);
  }
  const deals = await getJson<Raw>(`${CONSUMER_API}/${slug}/deals`, MENU_DELAY_MS);
  return { dispensary, deals: Array.isArray(deals?.data) ? deals.data : [], totalItems: 0 };
}

/** Days since Leafly last saw the menu updated; null when it doesn't say. */
export function menuAgeDays(page: MenuPage, now = Date.now()): number | null {
  const t = Date.parse(page.dispensary.lastMenuUpdate ?? "");
  return Number.isNaN(t) ? null : (now - t) / 86400000;
}

/** Every item on the menu, 50 at a time. */
export async function fetchMenuItems(slug: string, expected: number): Promise<Raw[]> {
  const items: Raw[] = [];
  let total = expected;
  for (let skip = 0; ; skip += MENU_PAGE) {
    // Sorted by name: the default (relevance) order shifts between pages, so about 3% of items got
    // skipped while others came twice.
    const d = await getJson<Raw>(
      `${CONSUMER_API}/${slug}/menu_items?skip=${skip}&take=${MENU_PAGE}&sort%5B0%5D%5Bmenu_item_name%5D=asc`,
      MENU_DELAY_MS,
    );
    const batch: Raw[] = d.data ?? [];
    items.push(...batch);
    total = d.metadata?.totalCount ?? total;
    if (batch.length === 0 || skip + MENU_PAGE >= total) break;
  }
  // The menu can change while it's paged; a couple of items either way is fine, a short menu isn't.
  const unique = new Set(items.map(itemId)).size;
  if (unique < total * 0.98) throw new Error(`${slug}: got ${unique} menu items, Leafly says ${total}`);
  return items;
}

const DAYS: Record<string, number> = {
  sunday: 0, monday: 1, tuesday: 2, wednesday: 3, thursday: 4, friday: 5, saturday: 6,
};

/** The store's deals from its menu page, with the days and end date Leafly gives. */
export function menuDeals(deals: Raw[]): SourceStore["deals"] {
  return deals.filter((d) => d?.title && d.active !== false).map((d) => {
    const info = classifyDeal(d.title, d.discountLabel ?? null, d.kind ?? null);
    const days = [...new Set<number>((d.daysOfWeek ?? []).map((n: string) => DAYS[String(n).toLowerCase()])
      .filter((n: number | undefined) => n !== undefined))].sort();
    const eligibility: Eligibility[] = d.isMedical && !d.isRecreational && !info.eligibility.includes("medical")
      ? [...info.eligibility, "medical"] : info.eligibility;
    return {
      ...info,
      kind: info.kind ?? (d.kind === "bogo" ? "bogo" : null),
      pct: info.pct ?? (d.discountType === "percent" && d.discountAmount ? Number(d.discountAmount) : null),
      eligibility,
      // Every day of the week means no particular day.
      weekdays: days.length === 0 ? info.weekdays : days.length >= 7 ? [] : days,
      endsAt: d.endsAt ?? info.endsAt,
      sourceDealId: `${MENU_DEAL_PREFIX}${d.id}`,
      discountLabel: d.discountLabel ?? null,
    };
  });
}

/** The city-page store with what its menu page adds: license, website and every deal. */
export function withMenuPage(src: SourceStore, page: MenuPage): SourceStore {
  const deals = menuDeals(page.deals);
  const ids = new Set(deals.map((d) => d.sourceDealId));
  return {
    ...src,
    licenseNumber: page.dispensary.licenseNumber || src.licenseNumber,
    website: page.dispensary.website || src.website,
    deals: [...src.deals.filter((d) => !ids.has(`${MENU_DEAL_PREFIX}${d.sourceDealId}`)), ...deals],
    keepDealsPrefix: null,
  };
}

const itemId = (i: Raw) => String(i.menuItemId ?? i.id);

// Leafly's categories as the product types potHole uses (Weedmaps' names).
const CATEGORY: Record<string, [string, string | null]> = {
  Flower: ["Flower", null], PreRoll: ["Pre-rolls", null], Cartridge: ["Vape Pens", null],
  Concentrate: ["Concentrates", null], Edible: ["Edibles", null], Topical: ["Wellness", "Topicals"],
  Tincture: ["Wellness", "Tinctures"], Accessory: ["Gear", null], Other: ["Other", null],
};

// Stores file plenty under Leafly's "Other": gummies, capsules, vapes, shirts. The name decides
// those; the first rule that matches wins, and anything else stays "Other".
const OTHER_BY_NAME: [RegExp, string][] = [
  [/\b(tee|t-shirt|shirt|hoodie|crew\s*neck|long\s*sleeve|hat|beanie|sticker|lighter|grinder|papers?|cones?\s*loader|loader|tray|pipe|bong|rig|torch)\b/i, "Gear"],
  [/\b(vape|cart|carts|cartridge|disposable|pod|510)\b/i, "Vape Pens"],
  [/\b(pre-?rolls?|joints?|blunts?)\b/i, "Pre-rolls"],
  // Before concentrates: "Rosin Gummies" and "Hash Infused Chocolate" are edibles.
  [/\b(gumm(y|ies)|chocolates?|mints?|lozenges?|candy|cookies?|brownies?|chews?|caramels?|edibles?)\b/i, "Edibles"],
  [/\b(rosin|resin|badder|budder|sauce|diamonds|shatter|crumble|wax|hash|kief|distillate)\b/i, "Concentrates"],
  [/\b(capsules?|tinctures?|topicals?|balm|lotion|salve|rso|feco|patch(es)?|transdermal)\b/i, "Wellness"],
  [/\[\d+\s*pk\]|\(\d+\s*mg\b/i, "Edibles"],
];

const slugify =(s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");

export function normalizeItem(i: Raw, storeSlug: string, brands?: BrandFinder): NormalizedItem {
  const name: string = i.name ?? "";
  let [productType, subtype] = CATEGORY[i.productCategory] ?? ["Other", null];
  if (productType === "Other") productType = OTHER_BY_NAME.find(([re]) => re.test(name))?.[1] ?? "Other";
  if (productType === "Pre-rolls" && isInfused("Pre-rolls", null, name)) productType = "Infused Pre-rolls";
  if (productType === "Vape Pens") subtype = /disposable|all[\s-]?in[\s-]?one|\baio\b/i.test(name) ? "Disposable" : "Cartridge";

  const unitOf = (u: unknown) => (/^(?:mg|milligrams?)$/i.test(String(u)) ? "mg" : /^(?:percent|%)$/i.test(String(u)) ? "%" : null);
  const thc: number | null = i.thcContent > 0 ? Number(i.thcContent) : null;
  const thcUnit = thc ? unitOf(i.thcUnit) : null;
  const thcMg = thcUnit === "mg" ? thc : null;
  const cbd: number | null = i.cbdContent > 0 ? Number(i.cbdContent) : null;
  const cbdUnit = cbd ? unitOf(i.cbdUnit) : null;

  const strainTag: string | null = i.strain?.category ?? null;
  const fromName = strainFromName(name);
  const fromTag = strainTag && ["Indica", "Sativa", "Hybrid"].includes(strainTag) ? strainTag : null;
  const nameWeight = weightFromName(name);
  const pack = packSize(name);

  type Tier = Omit<NormalizedPrice, "tier" | "pricePerG" | "pricePer100mgThc" | "flags">;
  const tiers: Tier[] = [];
  for (const v of i.variants ?? []) {
    if (v.price == null) continue;
    const qty = Number(v.quantity);
    let grams = v.unit === "g" && qty > 0 ? qty : v.unit === "oz" && qty > 0 ? qty * GRAMS_PER_OUNCE : null;
    let source = grams ? `variant (${v.unit})` : "";
    if (!grams && nameWeight) { grams = nameWeight; source = "parsed from name"; }
    // A sale shows as the size's deal with its discounted price (in cents).
    const sale = v.deal?.discountedPrice ? v.deal.discountedPrice / 100 : null;
    const onSale = sale !== null && sale < v.price;
    tiers.push({
      price: onSale ? sale! : v.price, originalPrice: onSale ? v.price : null, onSale,
      label: v.normalizedQuantityLabel ?? v.displayQuantity ?? null, weightG: grams, weightSource: source,
    });
  }
  // A multipack listed at the size of one piece is priced for the pack.
  tiers.splice(0, tiers.length, ...packTier(tiers, pack));
  const prices: NormalizedPrice[] = tiers.map((t, idx) => {
    const flags: string[] = [];
    if (
      tiers.length === 1 && t.weightG && nameWeight && !pack && !DOSE_TYPES.has(productType) &&
      t.weightSource !== "parsed from name" && weightsConflict(t.weightG, nameWeight)
    ) {
      flags.push(`name says ${nameWeight} g but price is for ${round(t.weightG, 3)} g`);
    }
    return {
      ...t,
      tier: idx + 1,
      weightG: round(t.weightG, 3),
      pricePerG: pricePerGram(t.price, t.weightG, productType),
      pricePer100mgThc: pricePer100mg(t.price, thcMg, productType),
      flags,
    };
  });

  const brand: string | null = i.brandName || i.brand?.name || null;
  const keyBrand = brand ?? brands?.find(name) ?? null;
  const image: string | null = i.imageUrl ?? null;
  const dealText: string | null =
    i.deal?.title ?? i.offers?.[0]?.title ?? (i.variants ?? []).find((v: Raw) => v.deal?.title)?.deal?.title ?? null;

  return {
    sourceItemId: itemId(i),
    name,
    brand,
    productType,
    subtype,
    strainType: fromName ?? fromTag,
    form: productForm(productType, subtype, name),
    infused: isInfused(productType, subtype, name),
    thc,
    thcUnit,
    thcMg,
    cbd,
    cbdUnit,
    itemUrl: i.menuItemId
      ? `https://www.leafly.com/dispensary-info/${storeSlug}/p/${i.menuItemId}/${slugify(name)}`
      : `https://www.leafly.com/dispensary-info/${storeSlug}/menu`,
    sourceUpdatedAt: null,
    // Leafly marks medical items; anything else follows the store's type.
    licenseType: i.medical === true ? "medical" : null,
    productKey: productKey(name, keyBrand, productType, thcMg),
    catalogId: null,
    imageUrl: image && !/placeholder|default/i.test(image) ? image : null,
    nameParts: splitName(name, keyBrand, productType),
    strainSource: fromName ? "name" : fromTag ? "Leafly strain" : null,
    thca: null,
    terpenes: null,
    dealTitle: dealText ? classifyDeal(dealText).title : null,
    packCount: pack?.count ?? null,
    prices,
  };
}
