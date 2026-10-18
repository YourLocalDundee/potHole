// How much one buyer may buy, per state and license (PLAN-SCALE.md step 3; Joseph: "when I click on concentrates I like
// the limits for concentrate to show up under my sizes. Per state", and sizes over the limit "shown and marked").
// Joseph's three states so far, from the laws and the regulators' own pages, looked up 2026-10-17. Laws change: each
// row names its source. Grams: 1 oz = 28.35 g, except where a state's own rule uses 28 g.

export type Buyer = "medical" | "recreational";

export interface PurchaseLimit {
  state: string;
  license: Buyer;
  /** What the limit counts over: "per visit", "per 30 days", ... */
  period: string;
  /** Flower and pre-rolls, in grams. With `equiv`, everything counts toward this as flower. */
  flowerG: number | null;
  /** Concentrates and vape oil on their own, in grams (a separate cap, or a cap inside the flower limit). */
  concentrateG: number | null;
  /** Edibles by net weight, in grams. */
  edibleNetG?: number | null;
  /** Other forms counted as flower: how many grams of flower 1 g of concentrate and 100 mg of THC in edibles count as. */
  equiv?: { concentrateG: number; edible100mg: number };
  /** A second, longer limit on top ("10 oz a month"). */
  also?: string;
  /** The limit is also the most a buyer may carry, so it counts over a whole trip, not each store. */
  carry?: boolean;
  text: string;
  source: string;
}

const OZ = 28.35;

export const LIMITS: PurchaseLimit[] = [
  {
    state: "OK", license: "medical", period: "per visit", flowerG: 84.9, concentrateG: 28.3, edibleNetG: 72 * OZ,
    carry: true,
    text: "3 oz flower, 1 oz concentrate and 72 oz of edibles per visit (also the most a patient may carry)",
    source: "63 O.S. §420; OAC 310:681-5-12",
  },
  {
    state: "MO", license: "recreational", period: "per visit", flowerG: 3 * OZ, concentrateG: null,
    equiv: { concentrateG: 3.5, edible100mg: 3.5 },
    text: "3 oz of flower or the same in other forms per visit: 1 g of concentrate or 100 mg THC of edibles counts as 3.5 g of flower (about 24 g concentrate or 2,400 mg THC on its own)",
    source: "health.mo.gov/safety/cannabis/faqs-patient.php",
  },
  {
    state: "MO", license: "medical", period: "per 30 days", flowerG: 6 * OZ, concentrateG: null,
    equiv: { concentrateG: 3.5, edible100mg: 3.5 },
    text: "6 oz of flower or the same in other forms in any 30 days (48 units: 1 unit is 3.5 g flower, 1 g concentrate or 100 mg THC); a card holder can't also buy as recreational",
    source: "health.mo.gov/safety/cannabis/faqs-patient.php",
  },
  {
    state: "MI", license: "recreational", period: "per visit", flowerG: 2.5 * 28, concentrateG: 15,
    text: "2.5 oz per visit, of which no more than 15 g concentrate (16 oz of solid infused products counts as 1 oz)",
    source: "MCL 333.27954 (MRTMA); CRA",
  },
  {
    state: "MI", license: "medical", period: "per day", flowerG: 2.5 * 28, concentrateG: null, also: "10 oz a month",
    text: "2.5 oz a day and 10 oz a month",
    source: "MCL 333.27501 (MMFLA); CRA",
  },
];

/** States without adult-use sales, for a recreational buyer. */
const MEDICAL_ONLY: Record<string, string> = {
  OK: "Oklahoma has no recreational sales: buying needs an Oklahoma medical card (or a temporary one for visitors).",
};

export const limitFor = (state: string | null | undefined, buyer: Buyer): PurchaseLimit | null =>
  LIMITS.find((l) => l.state === state && l.license === buyer) ?? null;

export const medicalOnlyNote = (state: string | null | undefined): string | null => MEDICAL_ONLY[state ?? ""] ?? null;

const FLOWER = new Set(["Flower", "Pre-rolls"]);
const CONCENTRATE = new Set(["Concentrates", "Vape Pens", "Infused Pre-rolls"]);
const EDIBLE = new Set(["Edibles", "Drinks"]);

/** How many grams of flower an item counts as under the limit, or null when the limit doesn't say. */
export function flowerEquivalent(l: PurchaseLimit, type: string, weightG: number | null, thcMg: number | null): number | null {
  if (FLOWER.has(type)) return weightG;
  if (CONCENTRATE.has(type)) return weightG !== null && l.equiv ? weightG * l.equiv.concentrateG : null;
  if (EDIBLE.has(type)) return thcMg !== null && l.equiv ? (thcMg / 100) * l.equiv.edible100mg : null;
  return null;
}

/** Why one item on its own is over the limit, or null. */
export function overLimit(l: PurchaseLimit, type: string, weightG: number | null, thcMg: number | null): string | null {
  const name = STATE_NAMES[l.state] ?? l.state;
  const who = l.license === "medical" ? "medical" : "recreational";
  if (CONCENTRATE.has(type) && l.concentrateG !== null && weightG !== null && weightG > l.concentrateG) {
    return `over ${name}'s ${who} limit of ${l.concentrateG} g concentrate ${l.period}`;
  }
  if (EDIBLE.has(type) && l.edibleNetG && weightG !== null && weightG > l.edibleNetG) {
    return `over ${name}'s ${who} edible limit ${l.period}`;
  }
  const eq = flowerEquivalent(l, type, weightG, thcMg);
  if (eq !== null && l.flowerG !== null && eq > l.flowerG) {
    return `over ${name}'s ${who} limit of ${Math.round((l.flowerG / OZ) * 10) / 10} oz ${l.equiv && !FLOWER.has(type) ? "flower equivalent " : ""}${l.period}`;
  }
  return null;
}

const STATE_NAMES: Record<string, string> = { OK: "Oklahoma", MO: "Missouri", MI: "Michigan" };

export interface LimitItem {
  storeId: number; storeName: string; state?: string | null; productType?: string | null; weightG?: number | null;
  thcMg?: number | null; licenseType?: string | null;
}

const g1 = (n: number) => `${Math.round(n * 10) / 10} g`;

/**
 * Where a trip's cart goes over a state's limit. Limits per visit count per store; limits over a day or longer, and
 * Oklahoma's (the most a patient may carry), count the whole trip. The buyer is recreational where the state sells to
 * recreational buyers, unless the cart holds medical items.
 */
export function cartWarnings(items: LimitItem[]): string[] {
  const out: string[] = [];
  for (const state of new Set(items.map((i) => i.state).filter((x): x is string => !!x))) {
    const here = items.filter((i) => i.state === state && i.productType);
    const buyer: Buyer = limitFor(state, "recreational") && !here.some((i) => i.licenseType === "medical") ? "recreational" : "medical";
    const l = limitFor(state, buyer);
    if (!l) continue;
    const perStore = l.period === "per visit" && !l.carry;
    const groups = perStore ? [...new Set(here.map((i) => i.storeId))].map((id) => here.filter((i) => i.storeId === id)) : [here];
    const name = STATE_NAMES[state] ?? state;
    for (const g of groups) {
      const where = perStore ? `At ${g[0].storeName}: ` : "";
      const sum = (f: (i: LimitItem) => number | null) => g.reduce((n, i) => n + (f(i) ?? 0), 0);
      const flower = sum((i) => (FLOWER.has(i.productType!) ? i.weightG ?? null : null));
      const conc = sum((i) => (CONCENTRATE.has(i.productType!) ? i.weightG ?? null : null));
      const edible = sum((i) => (EDIBLE.has(i.productType!) ? i.weightG ?? null : null));
      const lim = `${name}'s ${buyer} limit`;
      if (l.concentrateG !== null && conc > l.concentrateG) out.push(`${where}${g1(conc)} of concentrate is over ${lim} of ${l.concentrateG} g ${l.period}.`);
      if (l.edibleNetG && edible > l.edibleNetG) out.push(`${where}${g1(edible)} of edibles is over ${lim} ${l.period}.`);
      if (l.flowerG === null) continue;
      if (l.equiv) {
        const eq = sum((i) => flowerEquivalent(l, i.productType!, i.weightG ?? null, i.thcMg ?? null));
        if (eq > l.flowerG) out.push(`${where}${g1(eq)} of flower or the same in other forms is over ${lim} of ${g1(l.flowerG)} ${l.period}.`);
      } else if (flower > l.flowerG) {
        out.push(`${where}${g1(flower)} of flower is over ${lim} of ${g1(l.flowerG)} ${l.period}.`);
      }
    }
  }
  return out;
}
