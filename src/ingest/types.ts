import type { DealInfo } from "../lib/deals";
import type { WeekHours } from "../lib/hours";
import type { NameParts } from "../lib/products";

// "registry": a state's license list (src/ingest/registry.ts); stores only, no menus.
export type Source = "weedmaps" | "leafly" | "dutchie" | "jane" | "website" | "registry";

export interface SourceStore {
  source: Source;
  sourceStoreId: string;
  slug: string;
  name: string;
  address: string | null;
  city: string | null;
  state: string | null; // USPS code
  zip: string | null;
  phone: string | null;
  lat: number;
  lon: number;
  menuUrl: string | null;
  hasMenu: boolean | null;
  taxesIncludedFlag: boolean | null;
  saysOutTheDoor: boolean | null;
  hours: WeekHours | null;
  timezone: string | null;
  licenseType: string | null; // medical, recreational, hybrid (as the source says)
  licenseNumber: string | null; // state license number
  services: string[] | null; // storefront, pickup, delivery
  paidPlacement: string | null; // what the source calls the store's paid listing, null when it's free
  website: string | null;
  /** `detail`: the deal's full text when the source gives more than a title (Weedmaps' deal text). */
  deals: (DealInfo & { sourceDealId: string; discountLabel: string | null; detail?: string | null })[];
  /** Saved deals whose id starts with this are kept even when not in `deals` (their feed failed). */
  keepDealsPrefix?: string | null;
  raw: unknown;
  /** Link to this store without matching (a menu read from a store's own website). */
  storeId?: number;
}

export interface NormalizedPrice {
  tier: number;
  price: number;
  originalPrice: number | null;
  onSale: boolean | null;
  label: string | null;
  weightG: number | null;
  weightSource: string;
  pricePerG: number | null;
  pricePer100mgThc: number | null;
  flags: string[];
  /** How many the store has of this size, when the source says (Dutchie). */
  stock?: number | null;
}

export interface NormalizedItem {
  sourceItemId: string;
  name: string;
  brand: string | null;
  productType: string;
  subtype: string | null;
  strainType: string | null;
  form: string | null;
  infused: boolean | null;
  thc: number | null;
  thcUnit: string | null;
  thcMg: number | null;
  cbd: number | null;
  cbdUnit: string | null;
  itemUrl: string | null;
  sourceUpdatedAt: string | null;
  licenseType: string | null; // medical or recreational, as the source says
  productKey: string;
  catalogId: string | null; // the source's own catalog product id
  imageUrl: string | null;
  nameParts: NameParts;
  strainSource: string | null; // where strainType came from
  thca: number | null;
  terpenes: { name: string; value: number | null; unit: string | null }[] | null;
  dealTitle: string | null;
  packCount: number | null;
  prices: NormalizedPrice[];
}
