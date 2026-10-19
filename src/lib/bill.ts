// The trip's bill (PLAN-BILLS.md; Joseph, 2026-10-18: "TRACK THE BILL LIKE SUBTOTAL FOR THE money for the trip"):
// per store and for the whole trip, the subtotal, the estimated tax, the total at the register, what was paid, and what
// the trip saved against the sale prices' regular prices and the typical price nearby.
import type { CartItem } from "./cart";

/** A store's tax, from /api/trips?rates=... (src/server/tax.ts). */
export interface TaxRate { all: number; medical: number; recreational: number; included: boolean; known: boolean }

export interface StoreBill {
  storeId: number;
  storeName: string;
  city: string | null;
  items: number;
  subtotal: number;
  /** Estimated tax; 0 when the store's prices include it. */
  tax: number;
  taxRate: number | null;
  taxIncluded: boolean;
  /** No tax rate known for the store's state: the total leaves tax out. */
  taxUnknown: boolean;
  total: number;
  /** What the receipt said, when entered. */
  paid: number | null;
  /** Regular prices minus sale prices. */
  saleSavings: number;
  /** Typical prices nearby minus these prices (only items with a typical price). */
  typicalSavings: number;
}

export interface TripBill {
  stores: StoreBill[];
  subtotal: number;
  tax: number;
  total: number;
  /** The sum of the stores' paid amounts, when every store has one; else null. */
  paid: number | null;
  /** Paid minus total, when paid is known. */
  difference: number | null;
  saleSavings: number;
  typicalSavings: number;
  taxUnknown: boolean;
}

const cents = (n: number) => Math.round(n * 100) / 100;

export function billFor(cart: CartItem[], rates: Map<number, TaxRate>, paid: Record<string, number>): TripBill {
  const byStore = new Map<number, CartItem[]>();
  for (const it of cart) byStore.set(it.storeId, [...(byStore.get(it.storeId) ?? []), it]);
  const stores: StoreBill[] = [...byStore].map(([storeId, items]) => {
    const r = rates.get(storeId);
    const subtotal = cents(items.reduce((n, i) => n + i.price, 0));
    // Each item's own tax (medical or recreational), at the rate potHole has for the store.
    const taxIncluded = !!r?.included || items.every((i) => i.taxIncluded);
    const taxUnknown = !taxIncluded && !r?.known && items.every((i) => i.taxRate == null);
    let tax = 0;
    for (const i of items) {
      if (taxIncluded || i.taxIncluded) continue;
      const rate = r?.known ? (i.licenseType === "medical" ? r.medical : i.licenseType === "recreational" ? r.recreational : r.all)
        : i.taxRate ?? 0;
      tax += (i.price * rate) / 100;
    }
    tax = cents(tax);
    const rateShown = r?.known ? r.all : items.find((i) => i.taxRate != null)?.taxRate ?? null;
    return {
      storeId, storeName: items[0].storeName, city: items[0].city, items: items.length, subtotal, tax,
      taxRate: taxIncluded ? null : rateShown, taxIncluded, taxUnknown, total: cents(subtotal + tax),
      paid: paid[String(storeId)] ?? null,
      saleSavings: cents(items.reduce((n, i) => n + (i.originalPrice && i.originalPrice > i.price ? i.originalPrice - i.price : 0), 0)),
      typicalSavings: cents(items.reduce((n, i) => n + (i.typicalPrice != null ? i.typicalPrice - i.price : 0), 0)),
    };
  });
  const sum = (f: (s: StoreBill) => number) => cents(stores.reduce((n, s) => n + f(s), 0));
  const allPaid = stores.length > 0 && stores.every((s) => s.paid != null);
  const total = sum((s) => s.total);
  const paidSum = allPaid ? sum((s) => s.paid ?? 0) : null;
  return {
    stores, subtotal: sum((s) => s.subtotal), tax: sum((s) => s.tax), total,
    paid: paidSum, difference: paidSum == null ? null : cents(paidSum - total),
    saleSavings: sum((s) => s.saleSavings), typicalSavings: sum((s) => s.typicalSavings),
    taxUnknown: stores.some((s) => s.taxUnknown),
  };
}
