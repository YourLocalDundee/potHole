// Jane (iheartjane.com) adapter: stores in an area and their menus, from the Algolia search that
// Jane's own pages call (search.iheartjane.com). The search key is the public one Jane's store pages
// give every visitor; it's read from a store page each run and never saved (Joseph, ROADMAP step 1).
// The search refuses Node's fetch, so it goes through another program (curl, then Perl) on the PC and minime,
// and Android's own HTTP client on the phone (HANDOFF.md, "Node's fetch and Cloudflare").
import { getText, postJson } from "./http";
import type { NormalizedItem, NormalizedPrice, SourceStore } from "./types";
import { fromJane } from "../lib/hours";
import { classifyDeal } from "../lib/deals";
import { toStateCode } from "../lib/states";
import { packSize, productKey, splitName, strainFromName, type BrandFinder } from "../lib/products";
import {
  DOSE_TYPES, isInfused, pricePer100mg, pricePerGram, productForm, round, weightFromName, weightsConflict,
} from "../lib/normalize";

/* eslint-disable @typescript-eslint/no-explicit-any */
type Raw = any;

const DELAY_MS = 2000;
// Any Jane store page carries the search settings; this one is Terrabis, Springfield, MO.
const SETTINGS_PAGE = "https://www.iheartjane.com/stores/6908/terrabis-springfield-mo-rec-med/menu";

interface Search { appId: string; key: string; host: string }
let search: Search | null = null;

async function settings(): Promise<Search> {
  if (search) return search;
  let html: string;
  try {
    html = await getText(SETTINGS_PAGE, DELAY_MS);
  } catch {
    html = await getText(SETTINGS_PAGE, DELAY_MS, "other");
  }
  const block = (id: string) => {
    const m = html.match(new RegExp(`<script[^>]*id="${id}"[^>]*>([\\s\\S]*?)</script>`));
    return m ? JSON.parse(m[1]) : null;
  };
  const st = block("jane-app-settings"), sec = block("jane-app-secrets");
  if (!st?.algoliaAppId || !sec?.algoliaApiKey) throw new Error("Jane's store page changed: no search settings in it");
  search = { appId: st.algoliaAppId, key: sec.algoliaApiKey, host: String(st.algoliaUrl || "search.iheartjane.com").replace(/^https?:\/\//, "") };
  return search;
}

async function query(index: string, params: Record<string, string | number>): Promise<Raw> {
  const s = await settings();
  const body = { params: new URLSearchParams(Object.entries(params).map(([k, v]) => [k, String(v)])).toString() };
  return postJson(`https://${s.host}/1/indexes/${index}/query`, body, DELAY_MS, "other",
    { "x-algolia-api-key": s.key, "x-algolia-application-id": s.appId });
}

/** Jane stores inside a box: one search from its center out to its corners. */
export async function listStores(b: { minLat: number; minLon: number; maxLat: number; maxLon: number }): Promise<Raw[]> {
  const lat = (b.minLat + b.maxLat) / 2, lon = (b.minLon + b.maxLon) / 2;
  const dLat = ((b.maxLat - b.minLat) / 2) * 111000, dLon = ((b.maxLon - b.minLon) / 2) * 111000 * Math.cos((lat * Math.PI) / 180);
  const out: Raw[] = [];
  for (let page = 0; ; page++) {
    const r = await query("stores-production", {
      aroundLatLng: `${lat},${lon}`, aroundRadius: Math.ceil(Math.hypot(dLat, dLon)), hitsPerPage: 500, page,
    });
    out.push(...(r.hits ?? []));
    if (page + 1 >= (r.nbPages ?? 0)) break;
  }
  return out.filter((s) => {
    const g = s._geoloc;
    return g && s.marketplace_visible !== false && g.lat >= b.minLat && g.lat <= b.maxLat && g.lng >= b.minLon && g.lng <= b.maxLon;
  });
}

// Jane gives Rails time zone names.
const ZONES: Record<string, string> = {
  "Eastern Time (US & Canada)": "America/New_York", "Central Time (US & Canada)": "America/Chicago",
  "Mountain Time (US & Canada)": "America/Denver", Arizona: "America/Phoenix",
  "Pacific Time (US & Canada)": "America/Los_Angeles", Alaska: "America/Anchorage", Hawaii: "Pacific/Honolulu",
};

const storeLicense = (s: Raw) =>
  s.medical && s.recreational ? "hybrid" : s.medical ? "medical" : s.recreational ? "recreational" : null;

/** The store's deals: one per special its menu items carry (Jane has no deal list in the search). */
export function specialsFrom(items: Raw[]): SourceStore["deals"] {
  const seen = new Map<string, SourceStore["deals"][number]>();
  for (const p of items) {
    for (const [k, v] of Object.entries<Raw>(p)) {
      if (!k.startsWith("special_price_") || !v?.special_id || seen.has(String(v.special_id))) continue;
      const title = String(p.special_title || (v.discount_percent ? `${Number(v.discount_percent)}% off` : "Special")).trim();
      const info = classifyDeal(title);
      seen.set(String(v.special_id), {
        ...info,
        pct: info.pct ?? (v.discount_type === "percent" && Number(v.discount_percent) > 0 ? Number(v.discount_percent) : null),
        sourceDealId: String(v.special_id), discountLabel: null,
      });
    }
  }
  return [...seen.values()];
}

export function toSourceStore(s: Raw, deals: SourceStore["deals"] = []): SourceStore {
  const parts = String(s.full_address ?? "").split(",").map((x) => x.trim());
  const zip = parts.at(-1)?.match(/^\d{5}/)?.[0] ?? null;
  return {
    source: "jane",
    sourceStoreId: String(s.objectID ?? s.id),
    slug: s.url_slug,
    name: String(s.name ?? "").trim(),
    address: parts[0] || null,
    city: s.city ?? null,
    state: toStateCode(s.state),
    zip,
    phone: s.phone ?? null,
    lat: s._geoloc.lat,
    lon: s._geoloc.lng,
    menuUrl: `https://www.iheartjane.com/stores/${s.objectID}/${s.url_slug}/menu`,
    hasMenu: (s.product_count ?? 0) > 0,
    taxesIncludedFlag: null,
    saysOutTheDoor: null,
    hours: fromJane(s.working_hours),
    timezone: ZONES[s.time_zone_identifier] ?? null,
    licenseType: storeLicense(s),
    licenseNumber: null,
    services: ["storefront", ...(s.pickup ? ["pickup"] : []), ...(s.delivery ? ["delivery"] : [])],
    paidPlacement: null,
    website: null,
    deals,
    raw: s,
  };
}

/** Every product on the store's menu: one search per kind, so no kind runs past the search's page limit. */
export async function fetchMenu(store: Raw): Promise<Raw[]> {
  const filter = `store_id = ${store.objectID}`;
  const facets = await query("menu-products-production", { filters: filter, hitsPerPage: 0, facets: JSON.stringify(["kind"]) });
  const total: number = facets.nbHits ?? 0;
  const kinds = Object.keys(facets.facets?.kind ?? {});
  const groups = kinds.length ? kinds.map((k) => `${filter} AND kind:"${k}"`) : [filter];
  const items = new Map<string, Raw>();
  for (const f of groups) {
    for (let page = 0; ; page++) {
      const r = await query("menu-products-production", { filters: f, hitsPerPage: 1000, page });
      for (const h of r.hits ?? []) items.set(String(h.objectID), h);
      if (page + 1 >= (r.nbPages ?? 0)) break;
    }
  }
  if (items.size < total * 0.98) throw new Error(`${store.url_slug}: got ${items.size} menu items, Jane says ${total}`);
  return [...items.values()];
}

// Jane's kinds as potHole's product types (Weedmaps' names).
const KIND: Record<string, [string, string | null]> = {
  flower: ["Flower", null], "pre-roll": ["Pre-rolls", null], vape: ["Vape Pens", null], extract: ["Concentrates", null],
  edible: ["Edibles", null], tincture: ["Wellness", "Tinctures"], topical: ["Wellness", "Topicals"],
  gear: ["Gear", null], merch: ["Gear", "Shirts"],
};
// Jane's size price fields and their grams.
const SIZES: [string, number | null, string][] = [
  ["half_gram", 0.5, "1/2 g"], ["gram", 1, "1 g"], ["two_gram", 2, "2 g"], ["eighth_ounce", 3.5, "1/8 oz"],
  ["quarter_ounce", 7, "1/4 oz"], ["half_ounce", 14, "1/2 oz"], ["ounce", 28, "1 oz"], ["each", null, "each"],
];

/** "1g" -> 1, ".5g" -> 0.5, "2oz" -> 56; null for "10pk", "L". */
function amountGrams(a: unknown): number | null {
  const s = String(a ?? "").trim().toLowerCase();
  const g = s.match(/^(\d*\.?\d+)\s*g$/);
  if (g) return Number(g[1]);
  const oz = s.match(/^(\d*\.?\d+)\s*oz$/);
  return oz ? Number(oz[1]) * 28 : null;
}

export function normalizeItem(p: Raw, store: Raw, brands?: BrandFinder): NormalizedItem {
  const name: string = String(p.name ?? "").trim();
  let [productType, subtype] = KIND[p.kind] ?? ["Other", null];
  const root: string | null = p.root_subtype ?? p.custom_product_subtype ?? null;
  if (productType === "Pre-rolls" && (/infused/i.test(root ?? "") || isInfused("Pre-rolls", null, name))) productType = "Infused Pre-rolls";
  if (productType === "Vape Pens") subtype = /dispos|all[\s-]?in[\s-]?one|\baio\b/i.test(`${root ?? ""} ${name}`) ? "Disposable" : "Cartridge";
  else if (productType === "Edibles" && /drink|shot|beverage/i.test(root ?? "")) subtype = "Drinks";
  else subtype = subtype ?? root;

  const thc: number | null = Number(p.percent_thc) > 0 ? Number(p.percent_thc) : null;
  const cbd: number | null = Number(p.percent_cbd) > 0 ? Number(p.percent_cbd) : null;
  const mgIn = (s: unknown) => Math.max(0, ...[...String(s ?? "").matchAll(/(\d+(?:,\d{3})*(?:\.\d+)?)\s*mg(?:\s*thc)?\b/gi)]
    .map((m) => Number(m[1].replace(/,/g, ""))));
  const doseMg = DOSE_TYPES.has(productType) ? mgIn(p.dosage) || mgIn(name) || null : null;
  const fromName = strainFromName(name);
  const tag = ["indica", "sativa", "hybrid"].includes(p.category) ? p.category[0].toUpperCase() + p.category.slice(1) : null;
  const nameWeight = weightFromName(name);
  const pack = packSize(name);

  type Tier = Omit<NormalizedPrice, "tier" | "pricePerG" | "pricePer100mgThc" | "flags">;
  const tiers: Tier[] = [];
  for (const [field, grams0, label] of SIZES) {
    const price = Number(p[`price_${field}`]);
    if (!(price > 0)) continue;
    let grams = grams0, source = grams ? "size" : "";
    if (!grams && (grams = amountGrams(p.amount))) source = "amount";
    if (!grams && nameWeight) { grams = nameWeight; source = "parsed from name"; }
    const sale = Number(p[`discounted_price_${field}`]);
    const onSale = sale > 0 && sale < price;
    tiers.push({ price: onSale ? sale : price, originalPrice: onSale ? price : null, onSale, label: field === "each" ? p.amount || label : label, weightG: grams, weightSource: source });
  }
  if (pack && tiers.length === 1 && tiers[0].weightG && Math.abs(tiers[0].weightG - pack.pieceG) < 0.01) {
    tiers[0] = { ...tiers[0], weightG: pack.totalG, weightSource: `multipack in name (${pack.count} × ${pack.pieceG} g)` };
  }
  const prices: NormalizedPrice[] = tiers.map((t, idx) => {
    const flags: string[] = [];
    if (tiers.length === 1 && t.weightG && nameWeight && !pack && t.weightSource !== "parsed from name" &&
        weightsConflict(t.weightG, nameWeight)) {
      flags.push(`name says ${nameWeight} g but price is for ${round(t.weightG, 3)} g`);
    }
    return {
      ...t, tier: idx + 1, weightG: round(t.weightG, 3),
      pricePerG: pricePerGram(t.price, t.weightG, productType),
      pricePer100mgThc: pricePer100mg(t.price, doseMg, productType),
      flags,
    };
  });

  const brand: string | null = p.brand ? String(p.brand).replace(/^\((.*)\)$/, "$1") : null;
  const keyBrand = brand ?? brands?.find(name) ?? null;
  const types: string[] = p.store_types ?? [];
  const hybrid = store.medical && store.recreational;
  return {
    sourceItemId: String(p.objectID),
    name, brand, productType, subtype,
    strainType: fromName ?? tag,
    form: productForm(productType, subtype, name),
    infused: isInfused(productType, subtype, name),
    thc: doseMg ?? thc, thcUnit: doseMg ? "mg" : thc ? "%" : null, thcMg: doseMg,
    cbd, cbdUnit: cbd ? "%" : null,
    itemUrl: `https://www.iheartjane.com/stores/${store.objectID}/${store.url_slug}/products/${p.product_id}/${p.url_slug}`,
    sourceUpdatedAt: p.indexed_at ? new Date(Number(p.indexed_at) * 1000).toISOString() : null,
    // Only a store that sells both says which license an item is for.
    licenseType: hybrid && types.length === 1 ? types[0] : null,
    productKey: productKey(name, keyBrand, productType, doseMg),
    catalogId: p.product_id != null ? String(p.product_id) : null,
    imageUrl: p.image_urls?.[0] ?? null,
    nameParts: splitName(name, keyBrand, productType),
    strainSource: fromName ? "name" : tag ? "Jane strain" : null,
    thca: Number(p.percent_thca) > 0 ? Number(p.percent_thca) : null,
    terpenes: null,
    dealTitle: p.special_title ? classifyDeal(p.special_title).title : null,
    packCount: pack?.count ?? null,
    prices,
  };
}
