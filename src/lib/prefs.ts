// Your own preferences on this device: discounts you get, deals you qualify for, and which
// price counts. They're sent with every search (and saved with saved searches).
import type { Eligibility } from "./deals";

export interface MyDiscount {
  storeId?: number;
  storeName?: string;
  brand?: string;
  pct: number;
  note?: string;
}

export interface Prefs {
  discounts: MyDiscount[];
  eligibility: Eligibility[];
  priceBasis: "best" | "sale" | "regular";
}

const KEY = "pothole.prefs";
export const DEFAULT_PREFS: Prefs = { discounts: [], eligibility: [], priceBasis: "best" };

export function loadPrefs(): Prefs {
  try {
    const raw = localStorage.getItem(KEY);
    return raw ? { ...DEFAULT_PREFS, ...JSON.parse(raw) } : DEFAULT_PREFS;
  } catch {
    return DEFAULT_PREFS;
  }
}

export function savePrefs(p: Prefs) {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    // storage unavailable
  }
  window.dispatchEvent(new Event("pothole-prefs"));
}
