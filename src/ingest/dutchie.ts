// Dutchie adapter: stores in an area, their menus and their specials, from the GraphQL API that
// dutchie.com's own pages call. It refuses Node's fetch, so requests go through another program (curl
// on the PC, Perl on minime; see OTHER_CLIENTS) and Android's own HTTP client on the phone (HANDOFF.md, "Dutchie").
import { postJson } from "./http";
import type { NormalizedItem, NormalizedPrice, SourceStore } from "./types";
import { fromDutchie } from "../lib/hours";
import { classifyDeal, type Eligibility } from "../lib/deals";
import { packSize, packTier, productKey, splitName, strainFromName, type BrandFinder } from "../lib/products";
import {
  DOSE_TYPES, GRAMS_PER_OUNCE, isInfused, pricePer100mg, pricePerGram, productForm, round, weightFromName, weightsConflict,
} from "../lib/normalize";

/* eslint-disable @typescript-eslint/no-explicit-any */
type Raw = any;

const GRAPHQL = "https://dutchie.com/graphql";
// Slower than the other sources: a quicker pace started drawing Cloudflare's challenge partway through a run.
const DELAY_MS = 4000;
const CHALLENGE_PAUSE_MS = 60000;
const PAGE = 100; // the API's largest page

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function gql<T>(query: string, variables: Record<string, unknown>): Promise<T> {
  type Answer = { data?: T; errors?: { message: string }[] };
  let r: Answer;
  try {
    r = await postJson<Answer>(GRAPHQL, { query, variables }, DELAY_MS, "other");
  } catch (e) {
    // A challenge page: pause, then try once more.
    if (!/^403 /.test((e as Error).message)) throw e;
    await sleep(CHALLENGE_PAUSE_MS);
    r = await postJson<Answer>(GRAPHQL, { query, variables }, DELAY_MS, "other");
  }
  if (r.errors?.length) throw new Error(`Dutchie: ${r.errors.map((e) => e.message).join("; ").slice(0, 300)}`);
  if (!r.data) throw new Error("Dutchie: empty answer");
  return r.data;
}

const STORE_FIELDS = `id cName name status chain timezone phone address medicalDispensary recDispensary
  offerPickup offerDelivery offerCurbsidePickup menuUrl embeddedMenuUrl
  location { ln1 ln2 city state zipcode geometry { coordinates } }
  hoursSettings { inStorePickup { hours {
    Sunday { active start end } Monday { active start end } Tuesday { active start end } Wednesday { active start end }
    Thursday { active start end } Friday { active start end } Saturday { active start end } } } }`;

const STORES_QUERY = `query FilteredDispensaries($f: dispensariesFilterInput!) { filteredDispensaries(filter: $f) { ${STORE_FIELDS} } }`;

/** Open Dutchie stores within `miles` of a point, nearest first. */
export async function storesNear(lat: number, lon: number, miles: number): Promise<Raw[]> {
  const d = await gql<{ filteredDispensaries: Raw[] }>(STORES_QUERY, {
    f: { nearLat: lat, nearLng: lon, distance: Math.ceil(miles), activeOnly: true, sortBy: "distance", type: "Dispensary" },
  });
  return (d.filteredDispensaries ?? []).filter((s) => s.status !== "closed");
}

/** One store by its Dutchie id or slug, or null. */
export async function storeById(idOrSlug: string): Promise<Raw | null> {
  const d = await gql<{ filteredDispensaries: Raw[] }>(STORES_QUERY, { f: { cNameOrID: idOrSlug } });
  return d.filteredDispensaries?.[0] ?? null;
}

const lonLat = (s: Raw): [number, number] | null => {
  const c = s.location?.geometry?.coordinates;
  return Array.isArray(c) && c.length === 2 ? [Number(c[0]), Number(c[1])] : null;
};

// Dutchie's store search comes back short over long distances: on 2026-10-17 one search across Michigan (about 280 mi
// from the middle to the corners) listed 130 stores, the same box in 4 pieces (about 140 mi each) 589, and in 16
// pieces also 589. Oklahoma: 33, then 52 and 52. So a box is searched in pieces no more than this far across.
const MAX_SEARCH_MILES = 75;

/** Stores inside a box: a search from its center out to its corners, in a grid of smaller searches for a big box. */
export async function listStores(b: { minLat: number; minLon: number; maxLat: number; maxLon: number }): Promise<Raw[]> {
  const lat = (b.minLat + b.maxLat) / 2;
  const dLat = (b.maxLat - b.minLat) / 2 * 69, dLon = (b.maxLon - b.minLon) / 2 * 69 * Math.cos((lat * Math.PI) / 180);
  const n = Math.ceil(Math.hypot(dLat, dLon) / MAX_SEARCH_MILES);
  const byId = new Map<string, Raw>();
  for (let i = 0; i < n; i++) {
    for (let j = 0; j < n; j++) {
      const cLat = b.minLat + (b.maxLat - b.minLat) * (i + 0.5) / n, cLon = b.minLon + (b.maxLon - b.minLon) * (j + 0.5) / n;
      for (const s of await storesNear(cLat, cLon, Math.hypot(dLat, dLon) / n)) byId.set(String(s.id), s);
    }
  }
  const all = [...byId.values()];
  return all.filter((s) => {
    const p = lonLat(s);
    return p && p[1] >= b.minLat && p[1] <= b.maxLat && p[0] >= b.minLon && p[0] <= b.maxLon;
  });
}

const storeLicense = (s: Raw) =>
  s.medicalDispensary && s.recDispensary ? "hybrid" : s.medicalDispensary ? "medical" : s.recDispensary ? "recreational" : null;

export function toSourceStore(s: Raw, specials: SourceStore["deals"] = []): SourceStore {
  const loc = s.location ?? {};
  const [lon, lat] = lonLat(s) ?? [0, 0];
  const services = [
    "storefront", ...(s.offerPickup ? ["pickup"] : []), ...(s.offerCurbsidePickup ? ["curbside"] : []),
    ...(s.offerDelivery ? ["delivery"] : []),
  ];
  // menuUrl and embeddedMenuUrl are the store's own site when it runs Dutchie there.
  const own = [s.menuUrl, s.embeddedMenuUrl].find((u) => u && !/dutchie\.com/i.test(u)) ?? null;
  return {
    source: "dutchie",
    sourceStoreId: String(s.id),
    slug: s.cName,
    name: String(s.name ?? "").trim(),
    address: [loc.ln1, loc.ln2].filter(Boolean).join(" ") || null,
    city: loc.city ?? null,
    state: loc.state && loc.state.length === 2 ? loc.state.toUpperCase() : null,
    zip: loc.zipcode ?? null,
    phone: s.phone ?? null,
    lat,
    lon,
    menuUrl: `https://dutchie.com/dispensary/${s.cName}`,
    hasMenu: true,
    taxesIncludedFlag: null,
    saysOutTheDoor: null,
    hours: fromDutchie(s.hoursSettings?.inStorePickup?.hours),
    timezone: s.timezone ?? null,
    licenseType: storeLicense(s),
    licenseNumber: null,
    services,
    paidPlacement: null,
    website: own,
    deals: specials,
    raw: s,
  };
}

const SPECIALS_QUERY = `query FilteredSpecials($specialsFilter: filteredSpecialsInput!) {
  filteredSpecials(filter: $specialsFilter) { specials { _id active name menuDisplayName menuDisplayDescription
    specialType menuType isRecurring recurring { days } startStamp endStamp } } }`;

const DAY_NUMBER: Record<string, number> = {
  sunday: 0, monday: 1, tuesday: 2, wednesday: 3, thursday: 4, friday: 5, saturday: 6,
};
// Dutchie gives a special with no end an end date thousands of years away.
const NO_END_AFTER = Date.UTC(2100, 0, 1);

/** The store's current specials as potHole deals. */
export async function fetchSpecials(store: Raw): Promise<SourceStore["deals"]> {
  const d = await gql<{ filteredSpecials: { specials: Raw[] } }>(SPECIALS_QUERY, {
    specialsFilter: { dispensaryId: store.id, current: true },
  });
  return specialsToDeals(d.filteredSpecials?.specials ?? [], store);
}

/** Dutchie's specials for a store as potHole deals. */
export function specialsToDeals(specials: Raw[], store: Raw): SourceStore["deals"] {
  const hybrid = storeLicense(store) === "hybrid";
  return specials.filter((x) => x.active !== false && (x.menuDisplayName || x.name)).map((x) => {
    const title = String(x.menuDisplayName || x.name).trim();
    const info = classifyDeal(title, null, x.specialType === "bogo" ? "bogo" : null);
    const days = [...new Set<number>((x.isRecurring ? x.recurring?.days ?? [] : [])
      .map((v: unknown) => (typeof v === "number" ? v : DAY_NUMBER[String(v).toLowerCase()]))
      .filter((n: number | undefined) => n !== undefined && n >= 0 && n <= 6))].sort();
    const end = Number(x.endStamp);
    // A medical-only special matters only at a store that also sells recreational.
    const eligibility: Eligibility[] = hybrid && x.menuType === "medical" && !info.eligibility.includes("medical")
      ? [...info.eligibility, "medical"] : info.eligibility;
    return {
      ...info,
      eligibility,
      weekdays: days.length === 0 ? info.weekdays : days.length >= 7 ? [] : days,
      endsAt: Number.isFinite(end) && end > 0 && end < NO_END_AFTER ? new Date(end).toISOString() : info.endsAt,
      sourceDealId: String(x._id),
      discountLabel: x.menuDisplayDescription || null,
    };
  });
}

const PRODUCTS_QUERY = `query FilteredProducts($productsFilter: productsFilterInput!, $page: Int, $perPage: Int) {
  filteredProducts(filter: $productsFilter, page: $page, perPage: $perPage) {
    products { id cName Name brandName type subcategory strainType Options Image medicalPrices recPrices
      medicalSpecialPrices recSpecialPrices medicalOnly recOnly THCContent { unit range } CBDContent { unit range }
      measurements { netWeight { unit values } } POSMetaData { children { option quantity quantityAvailable } } updatedAt }
    queryInfo { totalCount totalPages } } }`;

/** Every product a shopper sees on the store's menu, 100 at a time. */
export async function fetchMenu(store: Raw): Promise<Raw[]> {
  const items: Raw[] = [];
  let total = 0;
  for (let page = 0; ; page++) {
    const d = await gql<{ filteredProducts: { products: Raw[]; queryInfo: { totalCount: number; totalPages: number } } }>(
      PRODUCTS_QUERY, {
        page, perPage: PAGE,
        productsFilter: {
          dispensaryId: store.id, pricingType: store.recDispensary ? "rec" : "med", Status: "Active", types: [],
          isKioskMenu: false, removeProductsBelowOptionThresholds: true, bypassOnlineThresholds: false,
          // Sorted by name: the default order shifts between pages, so a store came back about 2% short.
          sortBy: "name", sortDirection: 1,
        },
      });
    const batch = d.filteredProducts?.products ?? [];
    items.push(...batch);
    total = d.filteredProducts?.queryInfo?.totalCount ?? total;
    if (batch.length === 0 || page + 1 >= (d.filteredProducts?.queryInfo?.totalPages ?? 0)) break;
  }
  const unique = new Set(items.map((i) => i.id)).size;
  if (unique < total * 0.98) throw new Error(`${store.cName}: got ${unique} menu items, Dutchie says ${total}`);
  return items;
}

// Dutchie's types as potHole's product types (Weedmaps' names).
const TYPE: Record<string, [string, string | null]> = {
  Flower: ["Flower", null], "Pre-Rolls": ["Pre-rolls", null], Vaporizers: ["Vape Pens", null],
  Concentrate: ["Concentrates", null], Edible: ["Edibles", null], Tincture: ["Wellness", "Tinctures"],
  Topicals: ["Wellness", "Topicals"], CBD: ["Wellness", "CBD"], Accessories: ["Gear", "Accessories"],
  Apparel: ["Gear", "Shirts"], Seeds: ["Other", "Seeds"], Clones: ["Other", "Clones"],
};
const VAPE = /\b(vape|cart|carts|cartridge|disposable|pod|510|all[\s-]?in[\s-]?one|aio)\b/i;
const PREROLL = /\b(pre[\s-]?rolls?|joints?|blunts?)\b/i;

const titleWord = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).toLowerCase();
const title = (s: string) => s.replace(/[-_]+/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());

/** "3.5g" -> 3.5, "1/8oz" -> 3.54, "1oz" -> 28.35; null for anything else ("100mg", "N/A"). */
function optionGrams(o: unknown): number | null {
  const s = String(o ?? "").trim().toLowerCase().replace(/\s+/g, "");
  let m = s.match(/^(\d*\.?\d+)g$/);
  if (m) return Number(m[1]);
  m = s.match(/^(\d+)\/(\d+)oz$/);
  if (m) return (Number(m[1]) / Number(m[2])) * GRAMS_PER_OUNCE;
  m = s.match(/^(\d*\.?\d+)oz$/);
  return m ? Number(m[1]) * GRAMS_PER_OUNCE : null;
}

const top = (c: Raw): number | null => {
  const r = (c?.range ?? []).map(Number).filter((n: number) => Number.isFinite(n) && n > 0);
  return r.length ? Math.max(...r) : null;
};
const unitOf = (u: unknown) => (/^milligrams?$/i.test(String(u)) ? "mg" : /^percentage$/i.test(String(u)) ? "%" : null);

/**
 * One product as potHole menu items: one item, or two (medical and recreational) when a store that
 * sells both has different prices for them.
 */
export function normalizeItem(p: Raw, store: Raw, brands?: BrandFinder): NormalizedItem[] {
  const name: string = String(p.Name ?? "").trim();
  let [productType, subtype] = TYPE[p.type] ?? ["Other", null];
  const sub = p.subcategory ? title(String(p.subcategory)) : null;
  if (productType === "Concentrates" && VAPE.test(name)) productType = "Vape Pens";
  else if (productType === "Concentrates" && PREROLL.test(name)) productType = "Infused Pre-rolls";
  if (productType === "Pre-rolls" && (/infused/i.test(p.subcategory ?? "") || isInfused("Pre-rolls", null, name))) {
    productType = "Infused Pre-rolls";
  }
  if (productType === "Vape Pens") {
    subtype = /disposable|all[\s-]?in[\s-]?one|\baio\b/i.test(`${p.subcategory ?? ""} ${name}`) ? "Disposable"
      : /batter/i.test(`${p.subcategory ?? ""}`) ? "Batteries" : "Cartridge";
  } else subtype = subtype ?? sub;

  const thc = top(p.THCContent);
  const thcUnit = thc ? unitOf(p.THCContent?.unit) : null;
  const options: string[] = (p.Options ?? []).map(String);
  const net = p.measurements?.netWeight;
  const netG = (idx: number): number | null => {
    const v = Number(net?.values?.[idx]);
    if (!net || options.length !== (net.values ?? []).length || !(v > 0)) return null;
    return /^milligrams?$/i.test(net.unit) ? v / 1000 : /^grams?$/i.test(net.unit) ? v : null;
  };
  // Edibles give THC as a percent of the package; the dose is the largest "100mg" in the name, else
  // that percent of the package weight.
  const nameMg = Math.max(0, ...[...name.matchAll(/(?<![x×]\s?)(\d+(?:,\d{3})*(?:\.\d+)?)\s*mg\b/gi)]
    .map((m) => Number(m[1].replace(/,/g, ""))));
  const pkgG = options.length === 1 ? optionGrams(options[0]) ?? netG(0) : null;
  const thcMg = thcUnit === "mg" ? thc
    : DOSE_TYPES.has(productType) ? (nameMg > 0 ? nameMg : thc && pkgG ? round(thc * pkgG * 10, 0) : null) : null;
  const cbd = top(p.CBDContent);
  const cbdUnit = cbd ? unitOf(p.CBDContent?.unit) : null;
  const fromName = strainFromName(name);
  // "Indica-Hybrid" and "Sativa-Hybrid" count as hybrids; "THC", "CBD" and "N/A" say nothing.
  const tag = /hybrid/i.test(p.strainType ?? "") ? "Hybrid" : /^(indica|sativa)$/i.test(p.strainType ?? "")
    ? titleWord(p.strainType) : null;
  const nameWeight = weightFromName(name);
  const pack = packSize(name);

  type Tier = Omit<NormalizedPrice, "tier" | "pricePerG" | "pricePer100mgThc" | "flags">;
  const tiersFor = (prices: unknown[], specials: unknown[]): Tier[] => options.map((label, idx): Tier | null => {
    const price = Number(prices?.[idx]);
    if (!(price > 0)) return null;
    let grams = optionGrams(label);
    let source = grams ? "size option" : "";
    if (!grams && (grams = netG(idx))) source = "net weight";
    if (!grams && nameWeight) { grams = nameWeight; source = "parsed from name"; }
    const special = Number(specials?.[idx]);
    const onSale = special > 0 && special < price;
    // How many of this size the store has (Dutchie's POS count; "Not possible with the current sources" in FEATURES.md
    // until 2026-10-18).
    const child = (p.POSMetaData?.children ?? []).find((c: { option?: string }) => c.option === label);
    const left = Number(child?.quantityAvailable ?? child?.quantity);
    return {
      price: onSale ? special : price, originalPrice: onSale ? price : null, onSale, label, weightG: grams, weightSource: source,
      stock: Number.isFinite(left) ? Math.max(0, Math.floor(left)) : null,
    };
  }).filter((t): t is Tier => t !== null);

  const toPrices = (tiers: Tier[]): NormalizedPrice[] => {
    tiers = packTier(tiers, pack);
    return tiers.map((t, idx) => {
      const flags: string[] = [];
      if (tiers.length === 1 && t.weightG && nameWeight && !pack && !DOSE_TYPES.has(productType) && t.weightSource !== "parsed from name" &&
          weightsConflict(t.weightG, nameWeight)) {
        flags.push(`name says ${nameWeight} g but price is for ${round(t.weightG, 3)} g`);
      }
      return {
        ...t, tier: idx + 1, weightG: round(t.weightG, 3),
        pricePerG: pricePerGram(t.price, t.weightG, productType),
        pricePer100mgThc: pricePer100mg(t.price, thcMg, productType),
        flags,
      };
    });
  };

  const brand: string | null = p.brandName || null;
  const keyBrand = brand ?? brands?.find(name) ?? null;
  const image: string | null = p.Image && !/-stock-|placeholder/i.test(p.Image) ? p.Image : null;
  const base: Omit<NormalizedItem, "sourceItemId" | "licenseType" | "prices"> = {
    name, brand, productType, subtype,
    strainType: fromName ?? tag,
    form: productForm(productType, subtype, name),
    infused: isInfused(productType, subtype, name),
    thc, thcUnit, thcMg, cbd, cbdUnit,
    itemUrl: `https://dutchie.com/dispensary/${store.cName}/product/${p.cName ?? p.id}`,
    sourceUpdatedAt: p.updatedAt ?? null,
    productKey: productKey(name, keyBrand, productType, thcMg),
    catalogId: null,
    imageUrl: image,
    nameParts: splitName(name, keyBrand, productType),
    strainSource: fromName ? "name" : tag ? "Dutchie strain" : null,
    thca: null, terpenes: null, dealTitle: null,
    packCount: pack?.count ?? null,
  };
  const med = tiersFor(p.medicalPrices, p.medicalSpecialPrices);
  const rec = tiersFor(p.recPrices, p.recSpecialPrices);
  const sellsMed = store.medicalDispensary && !p.recOnly && med.length > 0;
  const sellsRec = store.recDispensary && !p.medicalOnly && rec.length > 0;
  const same = JSON.stringify(med) === JSON.stringify(rec);
  if (sellsMed && sellsRec && !same) {
    return [
      { ...base, sourceItemId: `${p.id}:med`, licenseType: "medical", prices: toPrices(med) },
      { ...base, sourceItemId: `${p.id}:rec`, licenseType: "recreational", prices: toPrices(rec) },
    ];
  }
  if (!sellsMed && !sellsRec) return [];
  const only = sellsMed && sellsRec ? null : sellsMed ? "medical" : "recreational";
  // A single-license store's items follow the store's type, as on Weedmaps.
  const hybrid = store.medicalDispensary && store.recDispensary;
  return [{ ...base, sourceItemId: String(p.id), licenseType: hybrid ? only : null, prices: toPrices(sellsRec ? rec : med) }];
}
