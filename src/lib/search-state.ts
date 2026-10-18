// Everything on the search screen as one object: turned into the API request, kept in the page
// address so a search can be shared or bookmarked, and saved with saved searches.
import type { AreaGeometry } from "@/components/AreaMap";
import type { Prefs } from "./prefs";
import type { SearchInput } from "@/server/search";

export interface SearchState {
  shapes: AreaGeometry[];
  travelMode: "miles" | "minutes" | "nearest";
  travelMiles: number;
  travelMinutes: number;
  nearest: number;
  state: string;
  license: string;
  types: string[];
  sizes: number[];
  forms: string[];
  strains: string[];
  infused: string;
  text: string;
  maxPrice: string;
  maxPricePerG: string;
  minThc: string;
  onSaleOnly: boolean;
  openNow: boolean;
  hideFlagged: boolean;
  brands: string[];
  excludeBrands: string[];
  storeIds: number[];
  excludeStoreIds: number[];
  services: string[];
  dealKinds: string[];
  /** Flower by the stores' own labels: only these, and the ones to hide ("no shake"). */
  flowerKinds: string[];
  hideFlowerKinds: string[];
  /** The shelf stores put in names (Exotic, Top shelf, Mids ...). */
  tiers: string[];
  terpenes: string[];
  sort: string;
  /** High to low (the column header's second click). */
  sortDesc: boolean;
  group: boolean;
  driveTimes: boolean;
}

export const INITIAL: SearchState = {
  shapes: [], travelMode: "miles", travelMiles: 15, travelMinutes: 20, nearest: 10, state: "", license: "",
  types: [], sizes: [], forms: [], strains: [], infused: "", text: "", maxPrice: "", maxPricePerG: "", minThc: "",
  onSaleOnly: false, openNow: false, hideFlagged: false, brands: [], excludeBrands: [], storeIds: [], excludeStoreIds: [],
  services: [], dealKinds: [], flowerKinds: [], hideFlowerKinds: [], tiers: [], terpenes: [], sort: "price_per_g",
  sortDesc: false, group: false, driveTimes: false,
};

const opt = <T,>(list: T[]) => (list.length ? list : undefined);
const optNum = (s: string) => (s.trim() === "" ? undefined : Number(s));

/** The API request for a search. */
export function toBody(s: SearchState, prefs: Prefs, limit = 500): SearchInput {
  const [first, ...rest] = s.shapes;
  return {
    area: first ?? null,
    areas: rest.length ? rest : undefined,
    travelMiles: s.travelMode === "miles" ? s.travelMiles : 0,
    travelMinutes: s.travelMode === "minutes" ? s.travelMinutes : undefined,
    nearest: s.travelMode === "nearest" ? s.nearest : undefined,
    state: s.state || null,
    filters: {
      productTypes: opt(s.types), sizesG: opt(s.sizes), forms: opt(s.forms), strainTypes: opt(s.strains),
      infused: (s.infused || undefined) as "only" | "exclude" | undefined,
      text: s.text.trim() || undefined,
      maxPrice: optNum(s.maxPrice), maxPricePerG: optNum(s.maxPricePerG), minThcPct: optNum(s.minThc),
      onSaleOnly: s.onSaleOnly || undefined, openNow: s.openNow || undefined, hideFlagged: s.hideFlagged || undefined,
      license: (s.license || undefined) as "medical" | "recreational" | undefined,
      brands: opt(s.brands), excludeBrands: opt(s.excludeBrands),
      storeIds: opt(s.storeIds), excludeStoreIds: opt(s.excludeStoreIds),
      services: opt(s.services) as ("storefront" | "pickup" | "delivery")[] | undefined,
      dealKinds: opt(s.dealKinds),
      flowerKinds: opt(s.flowerKinds ?? []), excludeFlowerKinds: opt(s.hideFlowerKinds ?? []), tiers: opt(s.tiers ?? []),
      terpenes: opt(s.terpenes ?? []),
    },
    sort: s.sort as SearchInput["sort"],
    sortDesc: s.sortDesc || undefined,
    group: s.group,
    driveTimes: s.driveTimes,
    priceBasis: prefs.priceBasis,
    discounts: prefs.discounts.map((d) => ({ storeId: d.storeId, brand: d.brand || undefined, pct: d.pct })),
    eligibility: prefs.eligibility,
    limit,
  };
}

/** Back from a saved request to the screen's state. */
export function fromBody(b: SearchInput): SearchState {
  const f = b.filters ?? {};
  const shapes = [b.area, ...(b.areas ?? [])].filter(Boolean) as AreaGeometry[];
  return {
    ...INITIAL,
    shapes,
    travelMode: b.nearest ? "nearest" : b.travelMinutes ? "minutes" : "miles",
    travelMiles: b.travelMiles || INITIAL.travelMiles,
    travelMinutes: b.travelMinutes || INITIAL.travelMinutes,
    nearest: b.nearest || INITIAL.nearest,
    state: b.state ?? "",
    license: f.license ?? "",
    types: f.productTypes ?? [], sizes: f.sizesG ?? [], forms: f.forms ?? [], strains: f.strainTypes ?? [],
    infused: f.infused ?? "", text: f.text ?? "",
    maxPrice: f.maxPrice?.toString() ?? "", maxPricePerG: f.maxPricePerG?.toString() ?? "", minThc: f.minThcPct?.toString() ?? "",
    onSaleOnly: !!f.onSaleOnly, openNow: !!f.openNow, hideFlagged: !!f.hideFlagged,
    brands: f.brands ?? [], excludeBrands: f.excludeBrands ?? [], storeIds: f.storeIds ?? [],
    excludeStoreIds: f.excludeStoreIds ?? [], services: f.services ?? [], dealKinds: f.dealKinds ?? [],
    flowerKinds: f.flowerKinds ?? [], hideFlowerKinds: f.excludeFlowerKinds ?? [], tiers: f.tiers ?? [],
    terpenes: f.terpenes ?? [],
    sort: b.sort ?? "price_per_g", sortDesc: !!b.sortDesc, group: !!b.group, driveTimes: !!b.driveTimes,
  };
}

/** Compact text for the page address (?s=...). Only what differs from the defaults is kept. */
export function encodeState(s: SearchState): string {
  const diff: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(s)) {
    if (JSON.stringify(v) !== JSON.stringify((INITIAL as unknown as Record<string, unknown>)[k])) diff[k] = v;
  }
  // Round coordinates to ~10 m so links stay short.
  if (diff.shapes) {
    diff.shapes = s.shapes.map((g) => JSON.parse(JSON.stringify(g, (_k, v) => (typeof v === "number" ? Math.round(v * 1e4) / 1e4 : v))));
  }
  const json = JSON.stringify(diff);
  return btoa(unescape(encodeURIComponent(json))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function decodeState(text: string): SearchState | null {
  try {
    const b64 = text.replace(/-/g, "+").replace(/_/g, "/");
    const json = decodeURIComponent(escape(atob(b64)));
    return { ...INITIAL, ...JSON.parse(json) };
  } catch {
    return null;
  }
}

export const PRODUCT_TYPES = [
  "Flower", "Pre-rolls", "Infused Pre-rolls", "Concentrates", "Vape Pens", "Edibles", "Drinks", "Wellness",
];
export const SIZES = [0.5, 1, 2, 3.5, 7, 14, 28];
