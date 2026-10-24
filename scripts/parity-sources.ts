// Writes the expected outputs the Rust `sources` crate is checked against (PLAN-REWRITE.md milestone 4): today's
// TypeScript adapters run on raw answers the Rust client captured (`pothole-cli capture <source> BBOX OUT`).
//   npx tsx scripts/parity-sources.ts
// Reads testdata/parity/<source>-raw.json.gz and the brand list in inputs.json.gz, writes testdata/parity/sources.json.gz.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { gunzipSync, gzipSync } from "node:zlib";
import { BrandFinder } from "../src/lib/products";
import * as dutchie from "../src/ingest/dutchie";
import * as jane from "../src/ingest/jane";
import * as leafly from "../src/ingest/leafly";
import * as weedmaps from "../src/ingest/weedmaps";
import * as websites from "../src/ingest/websites";

/* eslint-disable @typescript-eslint/no-explicit-any */
const dir = "testdata/parity";
const read = (f: string) => JSON.parse(gunzipSync(readFileSync(`${dir}/${f}`)).toString("utf8"));
const finder = new BrandFinder(read("inputs.json.gz").brands);
const now = Date.now();
const out: Record<string, unknown> = { generated: new Date(now).toISOString(), now };

if (existsSync(`${dir}/dutchie-raw.json.gz`)) {
  const raw = read("dutchie-raw.json.gz");
  out.dutchie = raw.stores.map((s: any) => ({
    id: String(s.id),
    store: { ...dutchie.toSourceStore(s, dutchie.specialsToDeals(raw.specials[String(s.id)] ?? [], s)), raw: undefined },
    items: (raw.menus[String(s.id)] ?? []).map((p: any) => dutchie.normalizeItem(p, s, finder)),
  }));
  const n = (out.dutchie as any[]).reduce((a, s) => a + s.items.length, 0);
  console.log(`dutchie: ${raw.stores.length} stores, ${n} products`);
}

if (existsSync(`${dir}/weedmaps-raw.json.gz`)) {
  const raw = read("weedmaps-raw.json.gz");
  // As run.ts builds them: the feed's deals by store, the menu's tax flag, the detail's out-the-door text.
  const feed = new Map<string, any[]>();
  for (const d of raw.deals) {
    const id = d.listing?.id != null ? String(d.listing.id) : null;
    if (id) feed.set(id, [...(feed.get(id) ?? []), ...weedmaps.feedDeals(d, now)]);
  }
  out.weedmaps = raw.listings.map((l: any) => {
    const id = String(l.id);
    const detail = raw.details[id] ?? null;
    const menu = raw.menus[id];
    return {
      id,
      store: {
        ...weedmaps.toSourceStore(l, {
          taxesIncludedFlag: menu ? menu.meta.has_taxes_included ?? null : null,
          saysOutTheDoor: detail ? weedmaps.saysOutTheDoor(detail) : null,
          detail,
          feedDeals: feed.get(id) ?? [],
        }),
        raw: undefined,
      },
      items: (menu?.items ?? []).map((i: any) => weedmaps.normalizeItem(i, l.slug, finder)),
    };
  });
  const n = (out.weedmaps as any[]).reduce((a, s) => a + s.items.length, 0);
  console.log(`weedmaps: ${raw.listings.length} stores, ${n} products, ${raw.deals.length} feed deals`);
}

if (existsSync(`${dir}/jane-raw.json.gz`)) {
  const raw = read("jane-raw.json.gz");
  // As run.ts builds them: the store's deals come from its menu's specials.
  out.jane = raw.stores.map((s: any) => {
    const id = String(s.objectID);
    const menu: any[] = raw.menus[id] ?? [];
    return {
      id,
      store: { ...jane.toSourceStore(s, jane.specialsFrom(menu)), raw: undefined },
      items: menu.map((p) => jane.normalizeItem(p, s, finder)),
    };
  });
  const n = (out.jane as any[]).reduce((a, s) => a + s.items.length, 0);
  console.log(`jane: ${raw.stores.length} stores, ${n} products`);
}

if (existsSync(`${dir}/leafly-raw.json.gz`)) {
  const raw = read("leafly-raw.json.gz");
  // As run.ts builds them: the city page's store, then what its menu page adds.
  out.leaflyPages = raw.pages.map((p: any) => leafly.storesOnPage(p));
  out.leafly = raw.stores.map((s: any) => {
    let src = leafly.toSourceStore(s);
    const page = raw.menuPages[src.slug];
    if (page) src = leafly.withMenuPage(src, { dispensary: page.dispensary, deals: page.deals, totalItems: 0 });
    return {
      id: String(s.id),
      store: { ...src, raw: undefined },
      items: (raw.menus[src.slug] ?? []).map((i: any) => leafly.normalizeItem(i, src.slug, finder)),
    };
  });
  const n = (out.leafly as any[]).reduce((a, s) => a + s.items.length, 0);
  console.log(`leafly: ${raw.stores.length} stores, ${n} products`);
}

// Store websites. Hardly any site gives a storefront or Sweed menu today (2026-10-24), so those two readers are checked on
// pages built here from the Dutchie capture's products, shaped the way those platforms send them.
if (existsSync(`${dir}/dutchie-raw.json.gz`)) {
  const raw = read("dutchie-raw.json.gz");
  const products: any[] = (Object.values(raw.menus) as any[][]).flat().slice(0, 400);
  const CATEGORY: Record<string, string> = {
    Flower: "FLOWER", "Pre-Rolls": "PRE_ROLLS", Vaporizers: "VAPORIZERS", Concentrate: "CONCENTRATES", Edible: "EDIBLES",
    Tincture: "TINCTURES", Topicals: "TOPICALS", CBD: "CBD", Accessories: "ACCESSORIES", Apparel: "APPAREL",
  };
  const potency = (c: any) => (c?.range?.length ? { unit: c.unit === "PERCENTAGE" ? "%" : "mg", range: c.range } : undefined);
  const storefront = products.map((p, n) => ({
    id: String(p.id), slug: p.cName, name: p.Name, brand: p.brandName ? { name: p.brandName } : undefined,
    category: CATEGORY[p.type] ?? p.type, subcategory: p.subcategory, strainType: p.strainType ? String(p.strainType).toUpperCase() : null,
    variants: (p.Options ?? []).map((o: any, i: number) => ({
      ...(n % 7 === 0 ? {} : { option: o }), priceMed: p.medicalPrices?.[i] ?? null, priceRec: p.recPrices?.[i] ?? null,
      specialPriceMed: p.medicalSpecialPrices?.[i] ?? null, specialPriceRec: p.recSpecialPrices?.[i] ?? null,
    })),
    potencyThc: potency(p.THCContent), potencyCbd: potency(p.CBDContent),
    ...(n % 2 ? { images: [{ url: p.Image }] } : { image: p.Image }),
  }));
  const chunk = (o: unknown) => `<script>self.__next_f.push([1,${JSON.stringify(JSON.stringify(o))}])</script>`;
  const storefrontHtml = `<html><body>${chunk({ initialProducts: storefront.slice(0, 200) })}` +
    storefront.slice(200).map((p) => chunk({ product: p })).join("") + "</body></html>";
  const sweed = products.map((p, n) => ({
    id: n + 1000, name: p.Name, brand: p.brandName ? { name: p.brandName } : null,
    category: { name: p.type, canonicalName: n % 3 ? String(p.type ?? "").toLowerCase() : undefined },
    subcategory: p.subcategory ? { name: p.subcategory } : null, strain: { prevalence: { name: p.strainType ?? null } },
    variants: (p.Options ?? []).map((o: any, i: number) => {
      const g = /^(\d*\.?\d+)g$/i.exec(String(o));
      return {
        unitSize: g ? { value: Number(g[1]), unitAbbr: "G" } : null, name: n % 5 === 0 ? undefined : o,
        saleType: i % 2 ? "Medical" : "Recreational", price: p.recPrices?.[i] ?? p.medicalPrices?.[i] ?? null,
        promoPrice: p.recSpecialPrices?.[i] ?? null, availableQty: (n + i) % 4,
        labTests: p.THCContent?.range?.length
          ? { thc: { value: p.THCContent.range, unitAbbr: p.THCContent.unit === "PERCENTAGE" ? "%" : "mg" } } : {},
      };
    }),
    images: p.Image ? [p.Image] : [],
  }));
  const sweedData = `"initialData":${JSON.stringify({ products: sweed, totalPages: 1 })}`;
  const sweedHtml = `<html>${chunk({ x: 1 })}<script>self.__next_f.push([1,${JSON.stringify(sweedData)}])</script></html>`;
  const site = "https://shop.example.com/menu/";
  const found = websites.storefrontProducts(websites.pageText(storefrontHtml));
  const page = websites.sweedPage(sweedHtml);
  const licenses = [null, "medical", "recreational"];
  out.websites = {
    site, storefrontHtml, sweedHtml, storefrontProducts: found,
    storefrontItems: found.map((p, n) => websites.normalizeStorefront(p, new URL(site), licenses[n % 3], finder)),
    sweedProducts: page?.products ?? null,
    sweedItems: (page?.products ?? []).map((p: any) => websites.normalizeSweed(p, new URL(site), finder)),
  };
  console.log(`websites: ${found.length} storefront products, ${page?.products?.length ?? 0} Sweed products (built)`);
}
if (existsSync(`${dir}/shopify-raw.json.gz`)) {
  const raw = read("shopify-raw.json.gz");
  out.shopify = raw.products.map((p: any) => websites.normalizeShopify(p, new URL(raw.url), finder));
  console.log(`shopify: ${raw.products.length} products from ${raw.url}`);
}

writeFileSync(`${dir}/sources.json.gz`, gzipSync(JSON.stringify(out)));
