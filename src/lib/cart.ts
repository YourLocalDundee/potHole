// The shopping cart (Joseph's design, 2026-10-16): exact items at exact stores, added from the results or a
// product page. "Plan route" visits the cart's stores. Kept on this phone or browser between searches and
// restarts, and on the server under the profile (/api/cart), so every device with the profile's code has the
// same cart ("Send to phone"). The newest change wins.
import { api } from "./api";

export interface CartItem {
  /** `${menuItemId}:${tier}`: one size of one menu item. */
  key: string;
  menuItemId: number;
  tier: number;
  storeId: number;
  storeName: string;
  city: string | null;
  lat: number;
  lon: number;
  name: string;
  brand: string | null;
  size: string | null;
  price: number;
  itemUrl: string | null;
  addedAt: string;
  /** Ticked off on the trip's checklist. */
  bought?: boolean;
  /** For the state's purchase limits (src/lib/limits.ts); carts saved before 2026-10-17 don't have them. */
  state?: string | null;
  productType?: string | null;
  weightG?: number | null;
  thcMg?: number | null;
  licenseType?: string | null;
  /** For the trip's bill (src/lib/bill.ts): the regular price when on sale, the search's tax facts, and the typical
   *  price nearby for this size. Items added before 2026-10-18 don't have them; the bill asks the server for tax. */
  originalPrice?: number | null;
  taxRate?: number | null;
  taxIncluded?: boolean;
  typicalPrice?: number | null;
}

const STORE = "pothole.cart";
const listeners = new Set<() => void>();
let items: CartItem[] | null = null;
/** What the receipt said at each store on the trip, by store id (the trip's bill). */
let paid: Record<string, number> = {};
let updatedAt = "1970-01-01T00:00:00.000Z";

const valid = (r: unknown): CartItem[] => (Array.isArray(r)
  ? r.filter((x) => x && typeof x.key === "string" && typeof x.storeId === "number") : []);

function load(): CartItem[] {
  if (items) return items;
  try {
    const r = JSON.parse(localStorage.getItem(STORE) ?? "[]");
    // Saved as a plain list before the cart was shared through the server.
    items = valid(Array.isArray(r) ? r : r?.items);
    paid = validPaid(Array.isArray(r) ? null : r?.paid);
    if (!Array.isArray(r) && typeof r?.updatedAt === "string") updatedAt = r.updatedAt;
  } catch {
    items = [];
  }
  if (typeof window !== "undefined") startSync();
  return items;
}

const validPaid = (r: unknown): Record<string, number> => (r && typeof r === "object" && !Array.isArray(r)
  ? Object.fromEntries(Object.entries(r as Record<string, unknown>).filter(([, v]) => typeof v === "number" && v >= 0)) as
    Record<string, number>
  : {});

function keep(next: CartItem[], at: string, nextPaid: Record<string, number> = paid) {
  items = next;
  paid = nextPaid;
  updatedAt = at;
  try {
    localStorage.setItem(STORE, JSON.stringify({ items: next, paid: nextPaid, updatedAt: at }));
  } catch {
    // storage refused: the cart lasts until the page closes
  }
  listeners.forEach((f) => f());
}

let pushTimer: ReturnType<typeof setTimeout> | null = null;

function save(next: CartItem[], nextPaid: Record<string, number> = paid) {
  keep(next, new Date().toISOString(), nextPaid);
  if (pushTimer) clearTimeout(pushTimer);
  pushTimer = setTimeout(() => void push(), 500);
}

/** Sends this device's cart to the server; the server keeps whichever copy is newer and returns it. */
async function push() {
  try {
    const r = await api<{ items: unknown; paid?: unknown; updatedAt: string | null }>("/api/cart", {
      method: "PUT", body: { items: load(), paid, updatedAt },
    });
    if (r.updatedAt && Date.parse(r.updatedAt) > Date.parse(updatedAt)) keep(valid(r.items), r.updatedAt, validPaid(r.paid));
  } catch {
    // offline: the next change or the next pull catches up
  }
}

/** Takes the server's cart when it's newer than this device's (another device changed it). */
async function pull() {
  try {
    const r = await api<{ items: unknown; paid?: unknown; updatedAt: string | null }>("/api/cart");
    if (r.updatedAt && Date.parse(r.updatedAt) > Date.parse(updatedAt)) keep(valid(r.items), r.updatedAt, validPaid(r.paid));
    else if (load().length && (!r.updatedAt || Date.parse(r.updatedAt) < Date.parse(updatedAt))) void push();
  } catch {
    // offline
  }
}

let syncing = false;

function startSync() {
  if (syncing) return;
  syncing = true;
  setTimeout(() => void pull(), 0);
  document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible") void pull(); });
}

const EMPTY: CartItem[] = [];

/** The cart, for useSyncExternalStore. */
export const getCart = () => (typeof window === "undefined" ? EMPTY : load());

export function onCartChange(f: () => void) {
  listeners.add(f);
  return () => { listeners.delete(f); };
}

export const cartKey = (menuItemId: number, tier: number) => `${menuItemId}:${tier}`;

export function addToCart(item: Omit<CartItem, "key" | "addedAt">) {
  const key = cartKey(item.menuItemId, item.tier);
  if (load().some((x) => x.key === key)) return;
  save([...load(), { ...item, key, addedAt: new Date().toISOString() }]);
}

export function removeFromCart(key: string) {
  const next = load().filter((x) => x.key !== key);
  // A store with nothing left in the cart has nothing paid there either.
  const left = new Set(next.map((x) => String(x.storeId)));
  save(next, Object.fromEntries(Object.entries(paid).filter(([k]) => left.has(k))));
}

export function clearCart() {
  save([], {});
}

const NO_PAID: Record<string, number> = {};
/** What was paid at each store on the trip, for useSyncExternalStore (changes with the cart). */
export const getPaid = () => (typeof window === "undefined" ? NO_PAID : (load(), paid));

/** The receipt total at a store; null clears it. */
export function setPaid(storeId: number, amount: number | null) {
  const next = { ...paid };
  if (amount == null || !(amount >= 0)) delete next[String(storeId)];
  else next[String(storeId)] = Math.round(amount * 100) / 100;
  save(load(), next);
}

/** Ticks an item off (or back on) the trip's checklist. */
export function setBought(key: string, bought: boolean) {
  save(load().map((x) => (x.key === key ? { ...x, bought } : x)));
}

/** The cart's items by store, in the order the stores were first added. */
export function byStore(cart: CartItem[]): { storeId: number; storeName: string; city: string | null; items: CartItem[] }[] {
  const out = new Map<number, { storeId: number; storeName: string; city: string | null; items: CartItem[] }>();
  for (const it of cart) {
    const g = out.get(it.storeId) ?? { storeId: it.storeId, storeName: it.storeName, city: it.city, items: [] };
    g.items.push(it);
    out.set(it.storeId, g);
  }
  return [...out.values()];
}
