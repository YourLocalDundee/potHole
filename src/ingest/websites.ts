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
function pageText(html: string): string {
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
function storefrontProducts(t: string): Raw[] {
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
