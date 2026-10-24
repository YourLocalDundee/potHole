// Store websites: what each one runs its menu on, the Dutchie store behind it when there is one, and
// the menu itself when the site shows Dutchie storefront products in its own pages (HANDOFF.md,
// "Store websites built on Dutchie").
import { answeredBy, getText, politeFetch, type Client } from "./http";
import type { NormalizedItem } from "./types";
import * as dutchie from "./dutchie";
import type { BrandFinder } from "../lib/products";

/* eslint-disable @typescript-eslint/no-explicit-any */
type Raw = any;

const DELAY_MS = 2000;
const MAX_PAGES = 80;

export interface SiteCheck {
  url: string;
  platform: string;
  /** The Dutchie store id the site names, when it names one. */
  dutchieId: string | null;
  /** The site's page that lists products itself (Dutchie storefront objects), when it has one. */
  storefrontUrl: string | null;
  note: string | null;
}

// Checked in order; the first that matches names the platform.
const PLATFORMS: [string, RegExp][] = [
  ["Dutchie embed", /dutchie\.com\/(?:api\/v2\/)?embedded-menu\//i],
  ["Dutchie-built site", /assets\d*\.dutchie\.com\/_next|"dispensaryId":"[0-9a-f]{24}"/i],
  ["Buddy (Dutchie)", /providerSettingsCms"?:\{[^}]*"dutchie":true/i],
  ["Buddy (Treez)", /providerSettingsCms"?:\{[^}]*"treez":true/i],
  ["Jane", /iheartjane\.com|jane-frame|api\.iheartjane/i],
  ["Weedmaps store", /\.wm\.store|weedmaps\.com\/embed/i],
  ["Sweed", /sweedpos/i],
  ["Treez", /treez\.io/i],
  ["Joint Commerce", /jointcommerce|joint-commerce/i],
  ["Dispense", /dispenseapp|dispense\.io/i],
  ["Tymber", /tymber/i],
  ["Meadow", /getmeadow/i],
  ["Leafly embed", /web-embedded-menu|leafly\.com\/[^"']*embed/i],
  ["Mentions Dutchie", /dutchie/i],
  ["Shopify", /cdn\.shopify\.com/i],
  ["WooCommerce", /woocommerce/i],
  ["Wix", /static\.wixstatic\.com/i],
  ["Squarespace", /squarespace/i],
  ["WordPress", /wp-content/i],
];

/** The text of a Next.js page: the HTML plus its streamed data (`self.__next_f.push`), unescaped. */
export function pageText(html: string): string {
  let out = html;
  for (const m of html.matchAll(/self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)/g)) {
    try {
      out += JSON.parse(`"${m[1]}"`);
    } catch {
      // a chunk that isn't plain JSON text
    }
  }
  return out.replace(/\\"/g, '"');
}

const hasStorefront = (t: string) => /"variants":\[\{[^\]]{0,400}"priceRec"/.test(t);

function dutchieIdIn(t: string): string | null {
  return t.match(/dutchie\.com\/(?:api\/v2\/)?embedded-menu\/([0-9a-f]{24})/i)?.[1]
    ?? t.match(/"dispensaryId":"([0-9a-f]{24})"/)?.[1] ?? null;
}

/** A same-site link to the shop or menu page, for a home page that doesn't show the menu itself. */
function menuLink(html: string, base: URL): URL | null {
  const links = [...html.matchAll(/href="([^"#]+)"/g)].map((m) => {
    try {
      return new URL(m[1].replace(/&amp;/g, "&"), base);
    } catch {
      return null;
    }
  }).filter((u): u is URL => !!u && u.host === base.host && /\/(shop|menu|order)/i.test(u.pathname));
  return links.find((u) => /^\/shop\/?$/i.test(u.pathname)) ?? links.find((u) => /^\/menu\/?$/i.test(u.pathname)) ?? links[0] ?? null;
}

/** One look at a store's website (and its shop page, when the home page doesn't say). */
export async function checkSite(url: string): Promise<SiteCheck> {
  const base = new URL(url);
  // Some sites refuse Node's fetch or fail its TLS handshake; those get one try with curl or Perl.
  let client: Client = "fetch";
  let res: Response;
  try {
    res = await politeFetch(base.href, {}, DELAY_MS);
  } catch {
    res = await politeFetch(base.href, {}, DELAY_MS, (client = "other"));
  }
  if (res.status === 403 && client === "fetch") res = await politeFetch(base.href, {}, DELAY_MS, (client = "other"));
  const html = await res.text();
  if (!res.ok) return { url: base.href, platform: "unreachable", dutchieId: null, storefrontUrl: null, note: `HTTP ${res.status}` };
  let text = pageText(html);
  let storefrontUrl = hasStorefront(text) ? base.href : null;
  let platform = PLATFORMS.find(([, re]) => re.test(text))?.[0] ?? null;
  const link = menuLink(html, new URL(res.url || base.href));
  if (link && (!platform || platform === "WordPress" || storefrontUrl || platform === "Mentions Dutchie")) {
    try {
      const shop = pageText(await getText(link.href, DELAY_MS, client));
      if (hasStorefront(shop)) storefrontUrl = link.href;
      text += shop;
      platform = PLATFORMS.find(([, re]) => re.test(text))?.[0] ?? platform;
    } catch {
      // the home page is enough to go on
    }
  }
  if (storefrontUrl && (!platform || platform === "Mentions Dutchie")) platform = "Dutchie storefront";
  return {
    url: base.href, platform: platform ?? "none found", dutchieId: dutchieIdIn(text), storefrontUrl,
    note: client === "other" ? `read with ${answeredBy.get(base.host) ?? "another client"}` : null,
  };
}

// Storefront categories as Dutchie's API names them, so dutchie.normalizeItem reads them.
const CATEGORY: Record<string, string> = {
  FLOWER: "Flower", PRE_ROLLS: "Pre-Rolls", VAPORIZERS: "Vaporizers", CONCENTRATES: "Concentrate", EDIBLES: "Edible",
  TINCTURES: "Tincture", TOPICALS: "Topicals", CBD: "CBD", ACCESSORIES: "Accessories", APPAREL: "Apparel",
  SEEDS: "Seeds", CLONES: "Clones",
};
const titleCase = (s: unknown) => (s ? String(s).charAt(0) + String(s).slice(1).toLowerCase() : null);

/** Every `"product":{...}` object (or `initialProducts` entry) in the page text. */
export function storefrontProducts(t: string): Raw[] {
  const out: Raw[] = [];
  for (const m of t.matchAll(/(?:"product":|"initialProducts":\[|\},)(?=\{"(?:_id|id)":")/g)) {
    const start = m.index! + m[0].length;
    let depth = 0, end = -1, inStr = false;
    for (let k = start; k < t.length; k++) {
      const c = t[k];
      if (inStr) {
        if (c === "\\") k++;
        else if (c === '"') inStr = false;
      } else if (c === '"') inStr = true;
      else if (c === "{") depth++;
      else if (c === "}" && --depth === 0) { end = k; break; }
    }
    if (end < 0) continue;
    try {
      const p = JSON.parse(t.slice(start, end + 1));
      if (p?.id && Array.isArray(p.variants) && p.name) out.push(p);
    } catch {
      // not a whole object
    }
  }
  return out;
}

/** Walks the storefront page (`?page=1`, `?page=2`, ...) until a page adds no new products. */
export async function readStorefront(url: string): Promise<Raw[]> {
  const seen = new Map<string, Raw>();
  for (let page = 1; page <= MAX_PAGES; page++) {
    const u = new URL(url);
    u.searchParams.set("page", String(page));
    const found = storefrontProducts(pageText(await getText(u.href, DELAY_MS)));
    const before = seen.size;
    for (const p of found) if (!seen.has(p.id)) seen.set(p.id, p);
    if (seen.size === before) break;
  }
  return [...seen.values()];
}

/** A storefront product as potHole menu items (read the same way as Dutchie's API products). */
export function normalizeStorefront(
  p: Raw, site: URL, licenseType: string | null, brands?: BrandFinder,
): NormalizedItem[] {
  const v: Raw[] = p.variants ?? [];
  const asApi = {
    id: p.id, cName: p.slug, Name: p.name, brandName: p.brand?.name ?? null, type: CATEGORY[p.category] ?? p.category,
    subcategory: p.subcategory ? String(p.subcategory).toLowerCase() : null, strainType: titleCase(p.strainType),
    Options: v.map((x) => x.option), medicalPrices: v.map((x) => x.priceMed), recPrices: v.map((x) => x.priceRec),
    medicalSpecialPrices: v.map((x) => x.specialPriceMed), recSpecialPrices: v.map((x) => x.specialPriceRec),
    THCContent: p.potencyThc?.range?.length
      ? { unit: p.potencyThc.unit === "%" ? "PERCENTAGE" : "MILLIGRAMS", range: p.potencyThc.range } : null,
    CBDContent: p.potencyCbd?.range?.length
      ? { unit: p.potencyCbd.unit === "%" ? "PERCENTAGE" : "MILLIGRAMS", range: p.potencyCbd.range } : null,
    Image: p.images?.[0]?.url ?? p.image ?? null,
  };
  const store = {
    cName: "", medicalDispensary: licenseType !== "recreational", recDispensary: licenseType !== "medical",
  };
  return dutchie.normalizeItem(asApi, store, brands).map((i) => ({
    ...i, itemUrl: p.slug ? new URL(`/product/${p.slug}`, site).href : site.href,
  }));
}

// ---- Sweed (Zen Leaf and others): the menu is in the page itself, Next.js's streamed data, 24 products a page ----

/** The JSON object that starts at `from` (the first "{" after it), by matching braces outside strings. */
function objectAt(s: string, from: number): Raw | null {
  const start = s.indexOf("{", from);
  if (start < 0) return null;
  let depth = 0, inStr = false;
  for (let k = start; k < s.length; k++) {
    const c = s[k];
    if (inStr) { if (c === "\\") k++; else if (c === '"') inStr = false; continue; }
    if (c === '"') inStr = true;
    else if (c === "{") depth++;
    else if (c === "}" && --depth === 0) {
      try { return JSON.parse(s.slice(start, k + 1)); } catch { return null; }
    }
  }
  return null;
}

/** A Sweed menu page's `initialData` ({products, totalPages, ...}), or null when the page has none. */
export function sweedPage(html: string): Raw | null {
  const parts = [...html.matchAll(/self\.__next_f\.push\(\[1,"((?:[^"\\]|\\.)*)"\]\)/g)].map((m) => {
    try { return JSON.parse(`"${m[1]}"`) as string; } catch { return ""; }
  });
  const s = parts.join("");
  const at = s.indexOf('"initialData":');
  const d = at >= 0 ? objectAt(s, at) : null;
  return d && Array.isArray(d.products) ? d : null;
}

/** Every product on a Sweed menu (the menu page, else a "/menu" link on it), page by page. */
export async function readSweed(url: string): Promise<{ products: Raw[]; menuUrl: string }> {
  let menuUrl = url;
  let first = sweedPage(await getText(url, DELAY_MS, "fetch"));
  if (!first) {
    const html = await getText(url, DELAY_MS, "fetch");
    const link = [...html.matchAll(/href="([^"]*\/menu[^"]*)"/g)].map((m) => new URL(m[1], url).href)
      .find((h) => new URL(h).host === new URL(url).host);
    if (!link) throw new Error("no Sweed menu found on the site");
    menuUrl = link;
    first = sweedPage(await getText(link, DELAY_MS, "fetch"));
    if (!first) throw new Error("the site's menu page has no Sweed products");
  }
  const products: Raw[] = [...first.products];
  const pages = Math.min(Number(first.totalPages) || 1, MAX_PAGES);
  for (let page = 2; page <= pages; page++) {
    const u = new URL(menuUrl);
    u.searchParams.set("page", String(page));
    const d = sweedPage(await getText(u.href, DELAY_MS, "fetch"));
    if (!d?.products?.length) break;
    products.push(...d.products);
  }
  return { products, menuUrl };
}

const SWEED_TYPES: Record<string, string> = {
  flower: "Flower", "pre-rolls": "Pre-Rolls", prerolls: "Pre-Rolls", vapes: "Vaporizers", vaporizers: "Vaporizers",
  concentrates: "Concentrate", extracts: "Concentrate", edibles: "Edible", tinctures: "Tincture", topicals: "Topicals",
  beverages: "Beverage", drinks: "Beverage", capsules: "Edible", accessories: "Accessories",
  // Zen Leaf's flower weighed out at the counter.
  "deli-style": "Flower",
};

/** A Sweed product as potHole menu items, through the same reader as Dutchie's products. */
export function normalizeSweed(p: Raw, site: URL, brands?: BrandFinder): NormalizedItem[] {
  const v: Raw[] = p.variants ?? [];
  const option = (x: Raw) => (x.unitSize?.value ? `${x.unitSize.value}${String(x.unitSize.unitAbbr ?? "g").toLowerCase()}` : x.name);
  const rec = (x: Raw) => !/medical/i.test(x.saleType ?? "");
  const thc = v.find((x) => x.labTests?.thc?.value?.length)?.labTests.thc;
  const asApi = {
    id: p.id, cName: String(p.id), Name: p.name, brandName: p.brand?.name ?? null,
    type: SWEED_TYPES[String(p.category?.canonicalName ?? p.category?.name ?? "").toLowerCase()] ?? p.category?.name,
    subcategory: p.subcategory?.name ? String(p.subcategory.name).toLowerCase() : null,
    strainType: p.strain?.prevalence?.name ?? null,
    Options: v.map(option),
    recPrices: v.map((x) => (rec(x) ? x.price : null)), medicalPrices: v.map((x) => (rec(x) ? null : x.price)),
    recSpecialPrices: v.map((x) => (rec(x) && x.promoPrice ? x.promoPrice : null)),
    medicalSpecialPrices: v.map((x) => (!rec(x) && x.promoPrice ? x.promoPrice : null)),
    THCContent: thc ? { unit: thc.unitAbbr === "%" ? "PERCENTAGE" : "MILLIGRAMS", range: thc.value } : null,
    Image: p.images?.[0] ?? null,
    POSMetaData: { children: v.map((x) => ({ option: option(x), quantityAvailable: x.availableQty })) },
  };
  const store = { cName: "", medicalDispensary: v.some((x) => !rec(x)), recDispensary: v.some(rec) };
  return dutchie.normalizeItem(asApi, store, brands).map((i) => ({ ...i, itemUrl: site.href }));
}

// ---- Shopify: the store's public product list (/products.json), when it sells cannabis there ----

export async function readShopify(url: string): Promise<Raw[]> {
  const origin = new URL(url).origin;
  const out: Raw[] = [];
  for (let page = 1; page <= MAX_PAGES; page++) {
    const r = JSON.parse(await getText(`${origin}/products.json?limit=250&page=${page}`, DELAY_MS, "fetch")) as { products?: Raw[] };
    if (!r.products?.length) break;
    out.push(...r.products);
  }
  return out;
}

const SHOPIFY_TYPES: [RegExp, string][] = [
  [/pre[\s-]*roll/i, "Pre-Rolls"], [/flower|bud/i, "Flower"], [/vape|cart/i, "Vaporizers"],
  [/concentrate|extract|wax|rosin|resin|shatter/i, "Concentrate"], [/edible|gumm|chocolate|beverage|drink/i, "Edible"],
  [/tincture/i, "Tincture"], [/topical/i, "Topicals"],
];

/** A Shopify product as potHole menu items; merchandise and accessories are left out. */
export function normalizeShopify(p: Raw, site: URL, brands?: BrandFinder): NormalizedItem[] {
  const type = SHOPIFY_TYPES.find(([re]) => re.test(`${p.product_type ?? ""} ${(p.tags ?? []).join(" ")}`))?.[1];
  if (!type) return [];
  const v: Raw[] = (p.variants ?? []).filter((x: Raw) => x.available !== false);
  const compare = (x: Raw) => (Number(x.compare_at_price) > Number(x.price) ? Number(x.compare_at_price) : null);
  const asApi = {
    id: p.id, cName: p.handle, Name: p.title, brandName: p.vendor ?? null, type, subcategory: null, strainType: null,
    Options: v.map((x) => (x.title === "Default Title" ? null : x.title)),
    recPrices: v.map((x) => compare(x) ?? Number(x.price)), medicalPrices: v.map(() => null),
    recSpecialPrices: v.map((x) => (compare(x) ? Number(x.price) : null)), medicalSpecialPrices: v.map(() => null),
    THCContent: null, Image: p.images?.[0]?.src ?? null,
  };
  return dutchie.normalizeItem(asApi, { cName: "", medicalDispensary: false, recDispensary: true }, brands)
    .map((i) => ({ ...i, itemUrl: p.handle ? new URL(`/products/${p.handle}`, site).href : site.href }));
}

/** The site's menu, by platform: Dutchie storefront products, Sweed, or Shopify. Null when there's no reader for it. */
export async function readMenu(check: SiteCheck, licenseType: string | null, brands?: BrandFinder):
  Promise<{ items: NormalizedItem[]; menuUrl: string } | null> {
  if (check.storefrontUrl) {
    const site = new URL(check.storefrontUrl);
    const raw = await readStorefront(check.storefrontUrl);
    return { items: raw.flatMap((p) => normalizeStorefront(p, site, licenseType, brands)), menuUrl: check.storefrontUrl };
  }
  if (check.platform === "Sweed") {
    const { products, menuUrl } = await readSweed(check.url);
    return { items: products.flatMap((p) => normalizeSweed(p, new URL(menuUrl), brands)), menuUrl };
  }
  if (check.platform === "Shopify") {
    const raw = await readShopify(check.url);
    const items = raw.flatMap((p) => normalizeShopify(p, new URL(check.url), brands));
    return items.length ? { items, menuUrl: `${new URL(check.url).origin}/products.json` } : null;
  }
  return null;
}
