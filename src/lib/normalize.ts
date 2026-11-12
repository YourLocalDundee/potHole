// Turns raw menu sizes and prices into numbers that can be compared across stores.

export const GRAMS_PER_OUNCE = 28; // the industry convention (1/8 oz = 3.5 g)

// Product types where price per gram is meaningful.
export const WEIGHT_TYPES = new Set([
  "Flower",
  "Pre-rolls",
  "Infused Pre-rolls",
  "Concentrates",
  "Vape Pens",
]);

// Product types where price per 100 mg THC is meaningful.
export const DOSE_TYPES = new Set(["Edibles", "Drinks"]);

/** "1/8" -> 0.125, "2.5" -> 2.5, junk -> null */
export function parseQuantity(q: string | number | null | undefined): number | null {
  if (q === null || q === undefined) return null;
  const s = String(q).trim();
  const frac = s.match(/^(\d+)\s*\/\s*(\d+)$/);
  if (frac) {
    const d = Number(frac[2]);
    return d ? Number(frac[1]) / d : null;
  }
  const n = Number(s);
  return Number.isFinite(n) && n > 0 ? n : null;
}

// A number that doesn't start in the middle of another one: ".75g" is 0.75, not 75, and the
// "8 oz" in "1/8 oz" isn't eight ounces.
const NUMBER = String.raw`(?<![\d./])(\d*\.\d+|\d+)`;

const GRAMS = String.raw`\s*(?:g|gr|gram|grams)\b`;

const NAME_WEIGHT_PATTERNS: [RegExp, (m: RegExpMatchArray) => number][] = [
  // "1g+1g", "0.5g + 0.5g": the sum.
  [new RegExp(String.raw`${NUMBER}${GRAMS}\s*\+\s*${NUMBER}${GRAMS}`, "i"), (m) => Number(m[1]) + Number(m[2])],
  // "2 x 1g", "(5x.7g)": count times size.
  [new RegExp(String.raw`\b(\d{1,3})\s*[x×]\s*${NUMBER}${GRAMS}`, "i"), (m) => Number(m[1]) * Number(m[2])],
  [new RegExp(String.raw`${NUMBER}${GRAMS}`, "i"), (m) => Number(m[1])],
  [new RegExp(String.raw`${NUMBER}\s*oz\b`, "i"), (m) => Number(m[1]) * GRAMS_PER_OUNCE],
  [/\b1\/8(?:th)?\b|\beighth\b/i, () => 3.5],
  [/\b1\/4(?:th)?\b|\bquarter\b/i, () => 7],
  [/\b1\/2\s*oz\b|\bhalf\s*oz\b/i, () => 14],
  [/\boz\b|\bounce\b/i, () => GRAMS_PER_OUNCE],
];

/** Pulls a weight in grams out of a product name, e.g. "Badder | 7g" -> 7. */
export function weightFromName(name: string): number | null {
  for (const [re, fn] of NAME_WEIGHT_PATTERNS) {
    const m = name.match(re);
    if (m) return fn(m);
  }
  return null;
}

export function round(n: number | null | undefined, places = 2): number | null {
  if (n === null || n === undefined || !Number.isFinite(n)) return null;
  const f = 10 ** places;
  return Math.round(n * f) / f;
}

export function pricePerGram(price: number | null, grams: number | null, productType: string): number | null {
  if (!price || !grams || !WEIGHT_TYPES.has(productType)) return null;
  return round(price / grams);
}

export function pricePer100mg(price: number | null, thcMg: number | null, productType: string): number | null {
  if (!price || !thcMg || !DOSE_TYPES.has(productType)) return null;
  return round((price / thcMg) * 100);
}

/** True when two weights differ by more than 20%. */
export function weightsConflict(a: number, b: number): boolean {
  return Math.abs(a - b) / Math.max(a, b) > 0.2;
}

/** How many pieces a name says the package holds: "10ct", "4pk", "20 pieces" (2 to 100), else null. */
export function pieceCount(name: string): number | null {
  const m = name.match(/\b(\d+)\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b/i);
  const n = m ? Number(m[1]) : 0;
  return n > 1 && n <= 100 ? n : null;
}

/** The first milligram amount in a name: "Gummies | 100mg | 10ct" -> 100. */
export function mgFromName(name: string): number | null {
  const m = name.match(new RegExp(String.raw`${NUMBER}\s*mg\b`, "i"));
  const n = m ? Number(m[1]) : 0;
  return n > 0 ? n : null;
}

/**
 * The THC in a whole edible or drink package, in mg. Weedmaps' `compliance_net_mg` on these is the package's THC
 * (what state limits count), not its weight; its THC number is one piece's. When the piece count times the amount
 * matches the name's total ("100mg | 10ct" with 10 mg), the amount was one piece's and the package has the count.
 */
export function packThcMg(complianceMg: number | null, thcMg: number | null, name: string): number | null {
  const base = complianceMg && complianceMg > 0 ? complianceMg : thcMg && thcMg > 0 ? thcMg : null;
  if (!base) return null;
  const count = pieceCount(name);
  const total = mgFromName(name);
  if (count && total && !weightsConflict(base * count, total)) return round(base * count, 3);
  return base;
}

// ---- address matching helpers ----

const ADDRESS_WORDS: Record<string, string> = {
  east: "e", west: "w", north: "n", south: "s", boulevard: "blvd", highway: "hwy",
  street: "st", avenue: "ave", road: "rd", drive: "dr", lane: "ln", us: "hwy", ok: "hwy",
};

export function normalizeAddress(a: string | null | undefined): string {
  return (a ?? "")
    .toLowerCase()
    .replace(/[.,\-#&]/g, " ")
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => ADDRESS_WORDS[w] ?? w)
    .filter((w) => w !== "suite" && w !== "ste")
    .join(" ");
}

export function streetNumber(a: string | null | undefined): string | null {
  const m = (a ?? "").match(/^\s*(\d+)/);
  return m ? m[1] : null;
}

export function phoneDigits(p: string | null | undefined): string | null {
  const d = (p ?? "").replace(/\D/g, "").slice(-10);
  return d.length === 10 ? d : null;
}

const GENERIC_NAME_WORDS = new Set([
  "dispensary", "cannabis", "llc", "co", "company", "the", "medical", "marijuana", "of",
  "drive", "thru", "now", "open", "i",
]);

/** Store name without generic words or the city, for comparing names across sources. */
export function coreName(name: string, city?: string | null): string {
  const cityWords = new Set((city ?? "").toLowerCase().split(/\s+/));
  return name
    .toLowerCase()
    .replace(/[^a-z0-9 ]/g, " ")
    .split(/\s+/)
    .filter((w) => w && !GENERIC_NAME_WORDS.has(w) && !cityWords.has(w))
    .join(" ");
}

/** Similarity from 0 to 1 (Dice coefficient on character pairs). */
export function similarity(a: string, b: string): number {
  if (!a || !b) return 0;
  if (a === b) return 1;
  const pairs = (s: string) => {
    const out = new Map<string, number>();
    for (let i = 0; i < s.length - 1; i++) {
      const p = s.slice(i, i + 2);
      out.set(p, (out.get(p) ?? 0) + 1);
    }
    return out;
  };
  const pa = pairs(a);
  const pb = pairs(b);
  let overlap = 0;
  for (const [p, n] of pa) overlap += Math.min(n, pb.get(p) ?? 0);
  const total = a.length - 1 + (b.length - 1);
  return total > 0 ? (2 * overlap) / total : 0;
}

// ---- product details for the filters ----
// Keyword lists follow richard-burhans/rung (data/product_type_aliases.yml and
// obtention_aliases.yml). Order matters: the first rule that matches wins.

const squash = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

// Each rule: form name and a regex tested against the subtype and the product name.
// Live rosin, live resin and cured resin win outright. Otherwise the keyword that appears last in the
// name wins, because names usually put the strain first ("Sugar Cookie Badder").
const CONCENTRATE_FORMS: [string, RegExp][] = [
  ["Live Rosin", /\blive\s*rosin\b/i],
  ["Live Resin", /\b(live\s*resin|liquid\s*live)\b/i],
  ["Cured Resin", /\bcured\s*resin\b/i],
  ["Rosin", /\b(rosin|fresh\s*press|cold\s*cure|solventless)\b/i],
  ["Diamonds", /\b(diamonds?|thca|crystalline)\b/i],
  ["Sauce", /\b(sauce|htfse|hcfse|hte)\b/i],
  ["Sugar", /\bsugar\b/i],
  ["Badder/Budder", /\b(badder|budder|batter)\b/i],
  ["Shatter", /\b(shatter|pull\s*n\s*snap)\b/i],
  ["Wax", /\b(wax|honeycomb)\b/i],
  ["Crumble", /\bcrumble\b/i],
  ["Hash", /\b(bubble\s*hash|ice\s*water(\s*hash)?|temple\s*ball|dry\s*sift|hash)\b/i],
  ["Kief", /\bkief\b/i],
  ["RSO/Oil", /\b(rso|rick\s*simpson|feco|applicator|syringe)\b/i],
  ["Distillate", /\b(distillate|distilate)\b/i],
  ["Isolate", /\bisolate\b/i],
  ["Jam", /\bjam\b/i],
];
const STRONG_FORMS = new Set(["Live Rosin", "Live Resin", "Cured Resin"]);
export const CONCENTRATE_FORM_NAMES = CONCENTRATE_FORMS.map(([n]) => n);

const VAPE_FORMS: [string, RegExp][] = [
  ["Disposable", /\b(disposable|all[\s-]*in[\s-]*one|aio)\b/i],
  ["Pod", /\bpods?\b/i],
  ["Cartridge", /\b(cartridges?|carts?|510)\b/i],
  ["Battery", /\b(battery|batteries)\b/i],
];
export const VAPE_FORM_NAMES = VAPE_FORMS.map(([n]) => n);

function formIn(text: string, rules: [string, RegExp][]): string | null {
  let best: { form: string; at: number } | null = null;
  for (const [form, re] of rules) {
    const m = re.exec(text);
    if (!m) continue;
    if (STRONG_FORMS.has(form)) return form;
    if (!best || m.index > best.at) best = { form, at: m.index };
  }
  return best?.form ?? null;
}

/** Concentrate or vape type from the source's subtype, then the product name. Null when neither says. */
export function productForm(productType: string, subtype: string | null, name: string): string | null {
  const rules = productType === "Concentrates" ? CONCENTRATE_FORMS : productType === "Vape Pens" ? VAPE_FORMS : null;
  if (!rules) return null;
  const fromName = formIn(name, rules);
  if (fromName && STRONG_FORMS.has(fromName)) return fromName;
  return formIn(subtype ?? "", rules) ?? fromName;
}

const INFUSED_CONTAINS = ["infus", "moonrock", "dusted", "coated", "covered", "distillate", "shatter", "badder", "batter"];
const INFUSED_WORDS = /\b(kief|rosin|wax|dabs?|powder)\b/i;

/**
 * True for flower or pre-rolls with concentrate added. Null for other product types.
 * Never guesses "not infused" from silence: false only means nothing in the name or
 * subtype says infused.
 */
export function isInfused(productType: string, subtype: string | null, name: string): boolean | null {
  if (productType === "Infused Pre-rolls") return true;
  if (productType !== "Flower" && productType !== "Pre-rolls") return null;
  const text = `${subtype ?? ""} ${name}`;
  const s = squash(text);
  return INFUSED_CONTAINS.some((k) => s.includes(k)) || INFUSED_WORDS.test(text);
}

export const STRAIN_TYPES = ["Indica", "Sativa", "Hybrid"] as const;
