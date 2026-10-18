// Shapes the search API returns, shared by the web page, the phone app and scripts.

export interface StoreSource {
  source: string;
  name: string;
  url: string;
  taxesIncludedFlag: boolean | null;
  saysOutTheDoor: boolean | null;
  menuFetchedAt: string | null;
  menuStatus: string | null;
  menuNote: string | null;
  paidPlacement: string | null;
}

export interface StoreDeal {
  title: string;
  kind: string | null;
  discountLabel: string | null;
  pct: number | null;
  eligibility: string[];
  weekdays: number[];
  endsAt: string | null;
  source: string;
  /** The deal's full text, when the source gives more than a title. */
  detail?: string | null;
}

export interface StoreEvent { kind: string; detail: string; at: string }

export interface SearchStore {
  id: number;
  name: string;
  address: string | null;
  city: string | null;
  state: string | null;
  zip: string | null;
  phone: string | null;
  lat: number;
  lon: number;
  miles: number;
  driveMin: number | null;
  menuItems: number;
  flags: string[] | null;
  licenseType: string | null;
  licenseNumber: string | null;
  services: string[] | null;
  paidPlacement: string | null;
  openNow: boolean | null;
  status: string;
  week: string[];
  sources: StoreSource[];
  deals: StoreDeal[];
  events: StoreEvent[];
  taxRate: { all: number; medical: number; recreational: number };
  taxIncluded: boolean;
  /** Lowest effective price per gram among the matching items (for coloring the map pin). */
  bestPricePerG: number | null;
  matches: number;
}

export interface SearchItem {
  id: number;
  source: string;
  name: string;
  brand: string | null;
  productType: string;
  subtype: string | null;
  strainType: string | null;
  strainSource: string | null;
  form: string | null;
  infused: boolean | null;
  licenseType: string | null;
  thc: number | null;
  thcUnit: string | null;
  thca: number | null;
  itemUrl: string | null;
  imageUrl: string | null;
  fetchedAt: string;
  dealTitle: string | null;
  productKey: string;
  tier: number;
  /** The menu price. */
  price: number;
  originalPrice: number | null;
  onSale: boolean | null;
  label: string | null;
  weightG: number | null;
  weightSource: string | null;
  /** How many of this size the store has, when the source says (Dutchie). */
  stock?: number | null;
  flags: string[];
  autoFlags: string[];
  /** The price that counts: sale or regular price, a newer user-reported price, minus your discounts and deals. */
  effPrice: number;
  effPricePerG: number | null;
  effPricePer100mgThc: number | null;
  afterTax: number;
  taxRate: number;
  taxIncluded: boolean;
  discountPct: number;
  userPrice: number | null;
  userPriceAt: string | null;
  typicalPricePerG: number | null;
  typicalPricePer100mg: number | null;
  dealScore: number | null;
  dealReasons: string[];
  confidence: number;
  confidenceNotes: string[];
  storeId: number;
  storeName: string;
  city: string | null;
  miles: number;
  driveMin: number | null;
  /** With grouping on: how many offers and stores have this product at this size. */
  groupOffers: number;
  groupStores: number;
  groupMin: number | null;
  groupMax: number | null;
  lowestDays: number | null;
  saleSince: string | null;
  openReports: number;
}

export interface Facet { value: string; count: number; label?: string }

export interface SearchResult {
  area: GeoJSON.Geometry;
  areaSqMi: number;
  centers: { lat: number; lon: number }[];
  stores: SearchStore[];
  items: SearchItem[];
  total: { offers: number; stores: number };
  facets: {
    productTypes: Facet[];
    forms: Facet[];
    strainTypes: Facet[];
    brands: Facet[];
    stores: Facet[];
    /** Flower by the stores' own labels, the shelf words in names, and terpenes (FEATURES.md, 2026-10-18). */
    flowerKinds?: Facet[];
    tiers?: Facet[];
    terpenes?: Facet[];
  };
  refreshed: { newest: string | null; oldest: string | null };
  warnings: string[];
}
