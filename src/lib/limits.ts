// How much one buyer may buy, per state and license (PLAN-SCALE.md step 3; Joseph: "when I click on concentrates I like
// the limits for concentrate to show up under my sizes. Per state", and sizes over the limit "shown and marked").
// Oklahoma, Missouri and Michigan come from the laws and the regulators' own pages (2026-10-17). The other states come
// from IndicaOnline's state-by-state retail limits table (a dispensary point-of-sale company's compliance summary,
// updated 2026-07-06), added 2026-10-18 ("build the rest"). Laws change: each row names its source. Grams: 1 oz = 28.35 g,
// except where a state's own rule uses 28 g.
import { STATES } from "./states";

export type Buyer = "medical" | "recreational";

export interface PurchaseLimit {
  state: string;
  license: Buyer;
  /** What the limit counts over: "per visit", "per day", "per 30 days", ... */
  period: string;
  /** Flower and pre-rolls, in grams. With `equiv`, everything counts toward this as flower. */
  flowerG: number | null;
  /** Concentrates and vape oil on their own, in grams (a separate cap, or a cap inside the flower limit). */
  concentrateG: number | null;
  /** Edibles by net weight, in grams. */
  edibleNetG?: number | null;
  /** Edibles by THC, in mg. */
  edibleMg?: number | null;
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
const INDICA = "IndicaOnline state retail limits table (updated 2026-07-06); check the state's own rules";

/** A row from IndicaOnline's table. */
const row = (state: string, license: Buyer, period: string, flowerG: number | null, concentrateG: number | null,
  text: string, more: Partial<PurchaseLimit> = {}): PurchaseLimit =>
  ({ state, license, period, flowerG, concentrateG, text, source: INDICA, ...more });

export const LIMITS: PurchaseLimit[] = [
  // ---- Joseph's states, checked against the laws and regulators ----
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

  // ---- Recreational (adult-use), from IndicaOnline's table ----
  row("AK", "recreational", "per day", OZ, 7, "1 oz flower, 7 g concentrate, and no more than 5,600 mg THC in all products, a day", { edibleMg: 5600 }),
  row("AZ", "recreational", "per visit", OZ, 5, "1 oz, of which no more than 5 g concentrate"),
  row("CA", "recreational", "per day", 28.5, 8, "28.5 g of flower and 8 g of concentrate a day (edibles count toward the 8 g)"),
  row("CO", "recreational", "per day", OZ, 8, "1 oz flower, 8 g concentrate and 800 mg THC of edibles a day", { edibleMg: 800 }),
  row("CT", "recreational", "per visit", OZ / 2, null, "½ oz of flower or the same in other forms per visit"),
  row("DE", "recreational", "per visit", OZ, 5, "1 oz, of which no more than 5 g concentrate"),
  row("IL", "recreational", "per visit", 30, 5, "30 g flower, 5 g concentrate and 500 mg THC of edibles for Illinois residents; half that for visitors", { edibleMg: 500 }),
  row("ME", "recreational", "per day", 2.5 * OZ, null, "2.5 oz of flower and concentrate together a day", { equiv: { concentrateG: 1, edible100mg: 0 } }),
  row("MD", "recreational", "per visit", 1.5 * OZ, 12, "1.5 oz flower, 12 g concentrate and 750 mg THC of edibles", { edibleMg: 750 }),
  row("MA", "recreational", "per day", OZ, 5, "1 oz flower, 5 g concentrate and 500 mg THC of edibles a day", { edibleMg: 500 }),
  row("MN", "recreational", "per visit", 2 * OZ, 8, "2 oz flower, 8 g concentrate and 800 mg THC of edibles", { edibleMg: 800 }),
  row("MT", "recreational", "per visit", null, null, "Montana caps the THC in each product (10 mg a serving, 100 mg a package for edibles), not the amount you buy"),
  row("NV", "recreational", "per visit", OZ, 3.54, "1 oz flower, ⅛ oz concentrate, or edibles up to 3,543 mg THC", { edibleMg: 3543 }),
  row("NJ", "recreational", "per visit", OZ, null, "1 oz flower, or 4 g concentrate, or 1,000 mg THC of edibles, or a mix of them", { equiv: { concentrateG: OZ / 4, edible100mg: OZ / 10 } }),
  row("NM", "recreational", "per visit", 2 * OZ, 16, "2 oz flower, 16 g concentrate and 800 mg THC of edibles", { edibleMg: 800 }),
  row("NY", "recreational", "per day", 3 * OZ, 24, "3 oz flower and 24 g concentrate a day"),
  row("OH", "recreational", "per day", 2.5 * OZ, 15, "2.5 oz flower and 15 g extract a day"),
  row("OR", "recreational", "per day", 2 * OZ, 10, "2 oz flower, 10 g concentrate and 16 oz of solid edibles a day", { edibleNetG: 16 * OZ }),
  row("RI", "recreational", "per visit", OZ, 7.7, "1 oz flower, 7.7 g concentrate or 830 mg THC of edibles, no more than 1 oz's worth together", { edibleMg: 830, equiv: { concentrateG: OZ / 7.7, edible100mg: OZ / 8.3 } }),
  row("VT", "recreational", "per visit", OZ, null, "1 oz of flower or the same in other forms per visit"),
  row("WA", "recreational", "per day", OZ, 7, "1 oz flower, 7 g concentrate and 16 oz of solid edibles a day", { edibleNetG: 16 * OZ }),

  // ---- Medical, from IndicaOnline's table ----
  row("AK", "medical", "per day", OZ, 7, "1 oz flower, 7 g concentrate, and no more than 5,600 mg THC in all products, a day", { edibleMg: 5600 }),
  row("AL", "medical", "per 70 days", null, null, "a 70-day supply set by your physician; no smokable flower, vapes or food-form edibles"),
  row("AZ", "medical", "per 14 days", 2.5 * OZ, null, "2.5 oz every 14 days"),
  row("AR", "medical", "per 14 days", 2.5 * OZ, null, "2.5 oz every 14 days"),
  row("CA", "medical", "per day", 8 * OZ, null, "8 oz of flower a day"),
  row("CO", "medical", "per day", null, 8, "8 g of concentrate a day (2 g for ages 18 to 20)"),
  row("CT", "medical", "per 30 days", 5 * OZ, null, "5 oz a month, unless your practitioner sets another amount"),
  row("DE", "medical", "per 14 days", 3 * OZ, null, "3 oz every 14 days"),
  row("FL", "medical", "per 35 days", 2.5 * OZ, null, "2.5 oz of smokable flower every 35 days; other forms by your 70-day supply"),
  row("HI", "medical", "per 15 days", 4 * OZ, null, "4 oz (or the same in other forms) every 15 days"),
  row("IL", "medical", "per 14 days", 2.5 * OZ, null, "2.5 oz every 14 days (5 oz with a medical necessity exemption)"),
  row("KY", "medical", "per 30 days", null, null, "a 30-day supply set by your physician"),
  row("LA", "medical", "per 14 days", 2.5 * OZ, null, "2.5 oz of flower every 14 days; other forms as your physician sets"),
  row("ME", "medical", "per day", 2.5 * OZ, null, "2.5 oz of flower and concentrate together a day", { equiv: { concentrateG: 1, edible100mg: 0 } }),
  row("MD", "medical", "per 30 days", 120, null, "120 g of flower, or 36 g of THC in other products, every 30 days"),
  row("MA", "medical", "per 60 days", 10 * OZ, null, "10 oz every 60 days"),
  row("MN", "medical", "per 30 days", null, null, "a 30-day supply set by the dispensing pharmacist"),
  row("MS", "medical", "per 7 days", 6 * 3.5, null, "6 units a week and 24 a month (1 unit is 3.5 g flower, 1 g concentrate or 100 mg THC)", { equiv: { concentrateG: 3.5, edible100mg: 3.5 }, also: "24 units (84 g of flower) in 30 days" }),
  row("MT", "medical", "per day", OZ, null, "1 oz of flower or the same a day (1 oz = 8 g concentrate = 800 mg THC), and 5 oz a month", { equiv: { concentrateG: OZ / 8, edible100mg: OZ / 8 }, also: "5 oz a month" }),
  row("NV", "medical", "per visit", OZ, null, "1 oz per visit"),
  row("NH", "medical", "per 10 days", 2 * OZ, null, "2 oz every 10 days"),
  row("NJ", "medical", "per 30 days", 3 * OZ, null, "3 oz every 30 days"),
  row("NM", "medical", "per 90 days", 15 * OZ, null, "15 oz (425 units) in any 90 days"),
  row("NY", "medical", "per 30 days", null, null, "a 30-day supply as your practitioner sets"),
  row("ND", "medical", "per 30 days", 2.5 * OZ, null, "2.5 oz of flower (6 oz for cancer) and 6,000 mg THC in other products every 30 days", { edibleMg: 6000 }),
  row("OH", "medical", "per 90 days", null, null, "a 90-day supply as your physician sets"),
  row("OR", "medical", "per day", 24 * OZ, 5, "24 oz flower, 5 g extract and 16 oz of solid edibles a day", { edibleNetG: 16 * OZ }),
  row("PA", "medical", "per 30 days", null, null, "a 30-day supply as your physician sets"),
  row("RI", "medical", "per 15 days", 2.5 * OZ, null, "2.5 oz every 15 days"),
  row("SD", "medical", "per 14 days", 3 * OZ, null, "3 oz in any 14 days"),
  row("UT", "medical", "per 30 days", 113, null, "113 g of flower and 20 g of THC in other forms every 30 days", { also: "20 g of THC in other forms" }),
  row("VT", "medical", "per visit", 2 * OZ, null, "2 oz at a time"),
  row("VA", "medical", "per 30 days", 4 * OZ, null, "4 oz of flower every 30 days; other products by a 90-day supply"),
  row("WA", "medical", "per visit", 3 * OZ, 21, "3 oz flower, 21 g concentrate and 48 oz of solid edibles", { edibleNetG: 48 * OZ }),
  row("DC", "medical", "per 30 days", 4 * OZ, null, "4 oz every 30 days"),
  row("WV", "medical", "per 30 days", null, null, "a 30-day supply as your physician sets"),
];

/** States without adult-use sales, for a recreational buyer. */
const MEDICAL_ONLY: Record<string, string> = {
  OK: "Oklahoma has no recreational sales: buying needs an Oklahoma medical card (or a temporary one for visitors).",
  AL: "Alabama has medical sales only.", AR: "Arkansas has medical sales only.", FL: "Florida has medical sales only.",
  HI: "Hawaii has medical sales only.", KY: "Kentucky has medical sales only.", LA: "Louisiana has medical sales only.",
  MS: "Mississippi has medical sales only.", NE: "Nebraska has medical sales only.", NH: "New Hampshire has medical sales only.",
  ND: "North Dakota has medical sales only.", PA: "Pennsylvania has medical sales only.", SD: "South Dakota has medical sales only.",
  UT: "Utah has medical sales only.", WV: "West Virginia has medical sales only.",
  VA: "Virginia has no recreational stores yet (sales are set to start January 1, 2027).",
  DC: "DC has no recreational sales (adults may only give it away); medical sales only.",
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

const stateName = (code: string) => STATES.find((s) => s.code === code)?.name ?? code;
const ozText = (g: number) => `${Math.round((g / OZ) * 10) / 10} oz`;

/** Why one item on its own is over the limit, or null. */
export function overLimit(l: PurchaseLimit, type: string, weightG: number | null, thcMg: number | null): string | null {
  const name = stateName(l.state);
  const who = l.license === "medical" ? "medical" : "recreational";
  if (CONCENTRATE.has(type) && l.concentrateG !== null && weightG !== null && weightG > l.concentrateG) {
    return `over ${name}'s ${who} limit of ${Math.round(l.concentrateG * 10) / 10} g concentrate ${l.period}`;
  }
  if (EDIBLE.has(type) && l.edibleNetG && weightG !== null && weightG > l.edibleNetG) {
    return `over ${name}'s ${who} edible limit ${l.period}`;
  }
  if (EDIBLE.has(type) && l.edibleMg && thcMg !== null && thcMg > l.edibleMg) {
    return `over ${name}'s ${who} limit of ${l.edibleMg.toLocaleString()} mg THC ${l.period}`;
  }
  const eq = flowerEquivalent(l, type, weightG, thcMg);
  if (eq !== null && l.flowerG !== null && eq > l.flowerG) {
    return `over ${name}'s ${who} limit of ${ozText(l.flowerG)} ${l.equiv && !FLOWER.has(type) ? "flower equivalent " : ""}${l.period}`;
  }
  return null;
}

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
    const name = stateName(state);
    for (const g of groups) {
      const where = perStore ? `At ${g[0].storeName}: ` : "";
      const sum = (f: (i: LimitItem) => number | null) => g.reduce((n, i) => n + (f(i) ?? 0), 0);
      const flower = sum((i) => (FLOWER.has(i.productType!) ? i.weightG ?? null : null));
      const conc = sum((i) => (CONCENTRATE.has(i.productType!) ? i.weightG ?? null : null));
      const edible = sum((i) => (EDIBLE.has(i.productType!) ? i.weightG ?? null : null));
      const edibleMg = sum((i) => (EDIBLE.has(i.productType!) ? i.thcMg ?? null : null));
      const lim = `${name}'s ${buyer} limit`;
      if (l.concentrateG !== null && conc > l.concentrateG) {
        out.push(`${where}${g1(conc)} of concentrate is over ${lim} of ${Math.round(l.concentrateG * 10) / 10} g ${l.period}.`);
      }
      if (l.edibleNetG && edible > l.edibleNetG) out.push(`${where}${g1(edible)} of edibles is over ${lim} ${l.period}.`);
      if (l.edibleMg && edibleMg > l.edibleMg) {
        out.push(`${where}${edibleMg.toLocaleString()} mg THC of edibles is over ${lim} of ${l.edibleMg.toLocaleString()} mg ${l.period}.`);
      }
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
