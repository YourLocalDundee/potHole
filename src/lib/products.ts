// Product names: splitting them into parts, multipack sizes, the strain type a name states,
// and the master product key used to compare one product across stores.
// The name splitting follows LJrobinson/MenuGoblinNormalizer (brand first, then category
// hints, weight aliases, then what's left is the product).

import { GRAMS_PER_OUNCE } from "./normalize";

export interface NameParts {
  brand: string | null;
  product: string;
  category: string | null;
  weightG: number | null;
  packCount: number | null;
  /** high: brand, product, category and weight all found. medium: two or three. low: fewer. */
  confidence: "high" | "medium" | "low";
}

const WEIGHT_WORDS: [RegExp, number][] = [
  [/\bhalf\s*(?:a\s*)?gram\b/i, 0.5],
  [/\b(?:1\/8(?:\s*oz)?|eighth)\b/i, 3.5],
  [/\b(?:1\/4(?:\s*oz)?|quarter)\b/i, 7],
  [/\b(?:1\/2\s*oz|half\s*(?:an?\s*)?(?:oz|ounce))\b/i, 14],
  [/\b(?:1\s*oz|ounce|zip)\b/i, GRAMS_PER_OUNCE],
];

const CATEGORY_HINTS: [string, RegExp][] = [
  ["Infused Pre-rolls", /\binfused\s*(?:pre[\s-]*rolls?|joints?|blunts?)\b/i],
  ["Pre-rolls", /\b(?:pre[\s-]*rolls?|prerolls?|joints?|blunts?|pr)\b/i],
  ["Vape Pens", /\b(?:carts?|cartridges?|vapes?|disposables?|pods?|aio|all[\s-]*in[\s-]*one|510)\b/i],
  ["Concentrates", /\b(?:badder|budder|batter|shatter|wax|crumble|diamonds|sauce|rosin|resin|sugar|hash|kief|rso|distillate|concentrates?|dabs?)\b/i],
  ["Edibles", /\b(?:gumm(?:y|ies)|chocolates?|cookies?|brownies?|edibles?|candies|candy|mints?|chews?|lozenges?|taffy)\b/i],
  ["Drinks", /\b(?:drinks?|sodas?|seltzers?|beverages?|shots?|tea|lemonade)\b/i],
  ["Flower", /\b(?:flower|buds?|smalls|shake|popcorn|eighth|1\/8)\b/i],
];

/** "5pk 0.5g", "5 x 0.5g", "5x.5g", "(5) 0.5g", "0.5g x 5", "5 pack - 0.5g". Null when there is no multipack. */
export function packSize(name: string): { count: number; pieceG: number; totalG: number } | null {
  const g = String.raw`(\d*\.?\d+)\s*(?:g|grams?)\b`;
  const patterns: [RegExp, (m: RegExpMatchArray) => [number, number]][] = [
    [new RegExp(String.raw`\b(\d+)\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b[^0-9.]{0,12}${g}`, "i"), (m) => [+m[1], +m[2]]],
    [new RegExp(String.raw`${g}[^0-9.]{0,12}\b(\d+)\s*(?:pk|pack|ct|count|pc|pcs|piece|pieces)\b`, "i"), (m) => [+m[2], +m[1]]],
    [new RegExp(String.raw`\b(\d+)\s*[x×]\s*${g}`, "i"), (m) => [+m[1], +m[2]]],
    [new RegExp(String.raw`${g}\s*[x×]\s*(\d+)\b`, "i"), (m) => [+m[2], +m[1]]],
    [new RegExp(String.raw`\((\d+)\)\s*${g}`, "i"), (m) => [+m[1], +m[2]]],
  ];
  for (const [re, pick] of patterns) {
    const m = name.match(re);
    if (!m) continue;
    const [count, pieceG] = pick(m);
    if (count > 1 && count <= 100 && pieceG > 0 && pieceG <= 3.5) {
      return { count, pieceG, totalG: Math.round(count * pieceG * 1000) / 1000 };
    }
  }
  return null;
}

// Under this a gram, a multipack's price is one piece's, not the pack's (2026-10-19: "Cadillac Rainbow | Infused Joints |
// 1g each | 28pk" at $3, sold as "1 g", read as $3 for 28 g). The cheapest real packs of joints run about $0.50 a gram.
const PACK_MIN_PRICE_PER_G = 0.3;

/**
 * A multipack listed at the size of one piece ("5pk 0.5g" sold as 0.5 g) is usually priced for the pack, so its weight
 * becomes the pack's. When that would make it implausibly cheap, the price is for one piece and the weight stays.
 */
export function packTier<T extends { price: number; weightG: number | null; weightSource: string }>(
  tiers: T[], pack: { count: number; pieceG: number; totalG: number } | null,
): T[] {
  const t = tiers[0];
  if (!pack || tiers.length !== 1 || !t.weightG || Math.abs(t.weightG - pack.pieceG) >= 0.01) return tiers;
  if (t.price / pack.totalG < PACK_MIN_PRICE_PER_G) {
    return [{ ...t, weightSource: `one piece of a ${pack.count}-pack (too cheap for the whole pack)` }];
  }
  return [{ ...t, weightG: pack.totalG, weightSource: `multipack in name (${pack.count} × ${pack.pieceG} g)` }];
}

/** A strain type the product name states outright: "(Sativa)", "Indica Dominant", "- Hybrid". */
export function strainFromName(name: string): "Indica" | "Sativa" | "Hybrid" | null {
  const found = new Set<string>();
  for (const m of name.matchAll(/\b(indica|sativa|hybrid)\b/gi)) found.add(m[1].toLowerCase());
  // "Indica-dominant hybrid" and "Sativa hybrid" are hybrids.
  if (found.has("hybrid")) return "Hybrid";
  if (found.size === 1) return found.has("indica") ? "Indica" : "Sativa";
  if (found.size > 1) return "Hybrid";
  return null;
}

const titleCase = (s: string) =>
  s.split(" ").map((w) => (/\d/.test(w) || w.length <= 2 && w === w.toUpperCase() ? w : w[0].toUpperCase() + w.slice(1).toLowerCase())).join(" ");

function weightIn(text: string): number | null {
  for (const [re, g] of WEIGHT_WORDS) if (re.test(text)) return g;
  const m = text.match(/(\d*\.?\d+)\s*(?:g|gr|grams?)\b/i);
  if (m) return Number(m[1]);
  const oz = text.match(/(\d*\.?\d+)\s*oz\b/i);
  return oz ? Number(oz[1]) * GRAMS_PER_OUNCE : null;
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Splits a menu name into brand, product, category and weight. `brand` is the source's brand
 * field when it has one; the brand is also taken off the front or back of the name.
 */
export function splitName(name: string, brand: string | null, productType: string | null): NameParts {
  let rest = ` ${name} `;
  let foundBrand: string | null = null;
  if (brand) {
    const re = new RegExp(String.raw`(^|[\s\-|(\[])${escape(brand.trim())}(?=[\s\-|)\]:,]|$)`, "i");
    if (re.test(rest)) {
      rest = rest.replace(re, " ");
      foundBrand = brand.trim();
    } else foundBrand = brand.trim();
  }
  // With no brand from the source, none is guessed from the name: menus put the strain, the
  // brand or the product type first ("Slurricane | Solvent | Sugar", "Hash Rosin - Fizz Face").
  const pack = packSize(name);
  const weightG = pack ? pack.totalG : weightIn(name);
  let category: string | null = null;
  for (const [cat, re] of CATEGORY_HINTS) {
    if (re.test(name)) { category = cat; break; }
  }
  if (!category && productType) category = productType;
  if (!category && weightG === 3.5) category = "Flower";

  let product = rest
    .replace(/\b\d+\s*(?:pk|pack|ct|count|pc|pcs)\b/gi, " ")
    .replace(/\(\d+\)/g, " ")
    .replace(/\b\d*\.?\d+\s*(?:g|gr|grams?|mg|oz)\b/gi, " ")
    .replace(/\b\d+\s*\/\s*\d+(?:\s*oz)?\b/gi, " ")
    .replace(/\b(?:eighth|quarter|half\s*(?:a\s*)?gram|half\s*oz|ounce)\b/gi, " ")
    .replace(/\(\s*(?:indica|sativa|hybrid)\s*\)/gi, " ")
    .replace(/\b(?:pre[\s-]*pack(?:ed|aged)?|prepack(?:ed|aged)?)\b/gi, " ")
    .replace(/[|[\]{}()]/g, " ")
    .replace(/\s+[-–:]\s+/g, " ")
    .replace(/^\s*[-–:]+|[-–:]+\s*$/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!product) product = name.trim();
  product = titleCase(product);

  const found = [foundBrand, product, category, weightG].filter((x) => x !== null && x !== "").length;
  return {
    brand: foundBrand,
    product,
    category,
    weightG: weightG === null ? null : Math.round(weightG * 1000) / 1000,
    packCount: pack?.count ?? null,
    confidence: found >= 4 ? "high" : found >= 2 ? "medium" : "low",
  };
}

// Words that say nothing about which product it is.
const KEY_STOP = new Set([
  "flower", "buds", "bud", "the", "and", "of", "by", "with", "a", "indica", "sativa", "hybrid", "dominant",
  "cannabis", "marijuana", "thc", "pre", "pack", "prepack", "packaged", "prepackaged", "premium", "med", "medical",
  "rec", "each", "new", "strain", "x",
]);

const squashBrand = (b: string) => b.toLowerCase().replace(/[^a-z0-9]/g, "");

const words = (s: string) => s.toLowerCase().replace(/[’']/g, "").split(/[^a-z0-9]+/).filter(Boolean);

/**
 * Known brand names (ones other menus list as the brand), found inside product names that come
 * with no brand: "Cure Injoy - 2G Disposable - Green Gusherz" -> "Cure Injoy". A brand matches when
 * all its words appear together, in order; the longest match wins.
 */
export class BrandFinder {
  private byFirstWord = new Map<string, { name: string; words: string[] }[]>();

  constructor(brands: string[]) {
    for (const name of brands) {
      const w = words(name);
      // Very short one-word brands ("OG", "Gas") would match ordinary words.
      if (!w.length || (w.length === 1 && w[0].length < 5)) continue;
      const list = this.byFirstWord.get(w[0]) ?? [];
      list.push({ name, words: w });
      this.byFirstWord.set(w[0], list);
    }
    for (const list of this.byFirstWord.values()) list.sort((a, b) => b.words.length - a.words.length);
  }

  find(name: string): string | null {
    const w = words(name);
    let best: { name: string; words: string[] } | null = null;
    for (let i = 0; i < w.length; i++) {
      for (const b of this.byFirstWord.get(w[i]) ?? []) {
        if (b.words.every((x, k) => w[i + k] === x) && (!best || b.words.length > best.words.length)) best = b;
      }
    }
    return best?.name ?? null;
  }
}

// Different words menus use for the same thing.
const KEY_SYNONYMS: Record<string, string> = {
  cart: "cart", carts: "cart", cartridge: "cart", cartridges: "cart", "510": "cart",
  disposable: "disposable", disposables: "disposable", aio: "disposable", "all-in-one": "disposable",
  preroll: "preroll", prerolls: "preroll", "pre-roll": "preroll", "pre-rolls": "preroll", joint: "preroll", joints: "preroll",
  gummy: "gummy", gummies: "gummy", chocolate: "chocolate", chocolates: "chocolate",
  budder: "badder", batter: "badder", diamond: "diamonds", sauces: "sauce", pod: "pod", pods: "pod",
  og: "og", "o.g.": "og",
};

/**
 * Master product key: brand + product words + product type (+ dose for edibles and drinks).
 * The size is not part of it: each price tier has its own weight, and the same product at
 * different sizes shares one key. Word order doesn't matter.
 */
export function productKey(name: string, brand: string | null, productType: string, thcMg: number | null): string {
  const parts = splitName(name, brand, productType);
  const brandWords = new Set((brand ?? parts.brand ?? "").toLowerCase().split(/[^a-z0-9]+/).filter(Boolean));
  const words = parts.product
    .toLowerCase()
    .replace(/[’']/g, "")
    .replace(/\bpre[\s-]+rolls?\b/g, "preroll")
    .replace(/\ball[\s-]+in[\s-]+one\b/g, "disposable")
    .split(/[^a-z0-9.]+/)
    .map((w) => KEY_SYNONYMS[w] ?? w)
    .filter((w) => w && !KEY_STOP.has(w) && !brandWords.has(w));
  const unique = [...new Set(words)].sort();
  const dose = productType === "Edibles" || productType === "Drinks"
    ? (thcMg ? `|${Math.round(thcMg)}mg` : (name.match(/(\d+)\s*mg\b/i)?.[1] ? `|${name.match(/(\d+)\s*mg\b/i)![1]}mg` : ""))
    : "";
  return `${squashBrand(brand ?? parts.brand ?? "")}|${unique.join(" ")}|${productType}${dose}`;
}
