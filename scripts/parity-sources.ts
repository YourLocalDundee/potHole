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

writeFileSync(`${dir}/sources.json.gz`, gzipSync(JSON.stringify(out)));
