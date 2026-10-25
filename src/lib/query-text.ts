// Free-text searches like "concentrate under $10/g", "sativa eighth over 25% thc on sale" or
// "live rosin 1g under 30" turned into search filters. Words that aren't understood are
// kept as the name/strain/brand text.
import { CONCENTRATE_FORM_NAMES, VAPE_FORM_NAMES } from "./normalize";

export interface ParsedQuery {
  productTypes?: string[];
  forms?: string[];
  strainTypes?: string[];
  sizesG?: number[];
  maxPrice?: number;
  maxPricePerG?: number;
  minThcPct?: number;
  onSaleOnly?: boolean;
  infused?: "only" | "exclude";
  services?: ("delivery" | "storefront" | "pickup")[];
  openNow?: boolean;
  /** Flower kinds to show only, or to hide ("no shake"), and shelf words ("top shelf"). */
  flowerKinds?: string[];
  excludeFlowerKinds?: string[];
  tiers?: string[];
  text?: string;
  sort?: string;
}

const TYPE_WORDS: [RegExp, string][] = [
  [/\binfused\s+pre[\s-]*rolls?\b/i, "Infused Pre-rolls"],
  [/\b(?:pre[\s-]*rolls?|prerolls?|joints?|blunts?)\b/i, "Pre-rolls"],
  [/\b(?:concentrates?|dabs?|extracts?)\b/i, "Concentrates"],
  [/\b(?:vapes?|vape\s*pens?|carts?|cartridges?|disposables?|pods?)\b/i, "Vape Pens"],
  [/\b(?:edibles?|gumm(?:y|ies)|chocolates?)\b/i, "Edibles"],
  [/\b(?:drinks?|beverages?|sodas?)\b/i, "Drinks"],
  [/\b(?:flower|buds?|eighths?|ounces?|zips?|quarters?)\b/i, "Flower"],
];

// None starts inside a number: "3.5g" isn't ".5g" (half a gram), nor "1.7g" "7g" (2026-10-25).
const SIZE_WORDS: [RegExp, number][] = [
  [/(?<![\d.])\b(?:half\s*(?:a\s*)?gram|\.5\s*g|0\.5\s*g)\b/i, 0.5],
  [/(?<![\d.])\b(?:eighths?|1\/8(?:\s*oz)?|3\.5\s*g)\b/i, 3.5],
  [/(?<![\d.])\b(?:quarters?|1\/4(?:\s*oz)?|7\s*g)\b/i, 7],
  [/(?<![\d.])\b(?:half\s*(?:an?\s*)?(?:oz|ounce)|1\/2\s*oz|14\s*g)\b/i, 14],
  [/(?<![\d.])\b(?:ounces?|zips?|1\s*oz|28\s*g)\b/i, 28],
  [/(?<![\d.])(?:1\s*g|one\s+gram|a\s+gram)\b/i, 1],
  [/(?<![\d.])2\s*g\b/i, 2],
];

/** Words in the form lists ("Live Rosin", "Badder/Budder", "Cartridge") as regexes. */
function formRules(): [RegExp, string, string][] {
  const rules: [RegExp, string, string][] = [];
  for (const f of CONCENTRATE_FORM_NAMES) {
    const words = f.split("/").map((w) => w.trim().toLowerCase().replace(/\s+/g, "\\s*"));
    rules.push([new RegExp(`\\b(?:${words.join("|")})\\b`, "i"), f, "Concentrates"]);
  }
  for (const f of VAPE_FORM_NAMES) {
    const w = f.toLowerCase();
    const re = w === "cartridge" ? "carts?|cartridges?" : w === "disposable" ? "disposables?" : w === "pod" ? "pods?" : `${w}s?`;
    rules.push([new RegExp(`\\b(?:${re})\\b`, "i"), f, "Vape Pens"]);
  }
  // Longer names first so "live rosin" wins over "rosin".
  return rules.sort((a, b) => b[1].length - a[1].length);
}
const FORM_RULES = formRules();

export function parseQuery(input: string): ParsedQuery {
  let s = ` ${input} `;
  const out: ParsedQuery = {};
  const take = (re: RegExp) => {
    const m = s.match(re);
    if (m) s = s.replace(re, " ");
    return m;
  };

  // Prices first, so their numbers aren't read as sizes.
  let m = take(/\b(?:under|below|less\s+than|max|<=?|cheaper\s+than)\s*\$?\s*(\d+(?:\.\d+)?)\s*(?:\/|per|a)\s*(?:g|gram)\b/i);
  if (m) out.maxPricePerG = Number(m[1]);
  m = take(/\$\s*(\d+(?:\.\d+)?)\s*(?:\/|per|a)\s*(?:g|gram)\b/i);
  if (m && out.maxPricePerG === undefined) out.maxPricePerG = Number(m[1]);
  m = take(/\b(?:under|below|less\s+than|max|<=?|cheaper\s+than)\s*\$?\s*(\d+(?:\.\d+)?)\b(?!\s*%)/i);
  if (m) out.maxPrice = Number(m[1]);
  m = take(/\b(?:over|above|at\s+least|min|>=?)\s*(\d+(?:\.\d+)?)\s*%\s*(?:thc)?/i) ?? take(/\b(\d+(?:\.\d+)?)\s*%\s*\+?\s*thc\b/i);
  if (m) out.minThcPct = Number(m[1]);

  if (take(/\bbest\s+deals?\b|\btop\s+deals?\b/i)) out.sort = "deal_score";
  if (take(/\bon\s+sale\b|\bsales?\b|\bdeals?\b|\bdiscounted\b/i)) out.onSaleOnly = true;
  if (take(/\bopen\s+now\b/i)) out.openNow = true;
  if (take(/\bdelivery\b|\bdelivered\b/i)) out.services = ["delivery"];
  if (take(/\bnot\s+infused\b|\bno\s+infused\b|\bnon[\s-]*infused\b/i)) out.infused = "exclude";
  // "no shake", "without trim", "no ground": hide those kinds of flower ("no shake" used to search names for it).
  for (const [re, kind] of [[/\b(?:no|without|not)\s+(?:shake|trim)\b/i, "Shake"], [/\b(?:no|without|not)\s+ground\b/i, "Ground"],
    [/\b(?:no|without|not)\s+smalls\b/i, "Smalls"]] as [RegExp, string][]) {
    if (take(re)) (out.excludeFlowerKinds ??= []).push(kind);
  }
  for (const [re, kind] of [[/\b(?:shake|trim)\b/i, "Shake"], [/\bsmalls\b/i, "Smalls"], [/\bground\s+flower\b/i, "Ground"]] as [RegExp, string][]) {
    if (take(re)) {
      (out.flowerKinds ??= []).push(kind);
      if (!(out.productTypes ?? []).includes("Flower")) (out.productTypes ??= []).push("Flower");
    }
  }
  for (const [re, tier] of [[/\btop[\s-]*shelf\b/i, "Top shelf"], [/\bmid[\s-]*shelf\b/i, "Mid shelf"], [/\bexotics?\b/i, "Exotic"],
    [/\bpremium\b/i, "Premium"], [/\bmids\b/i, "Mids"], [/\bcraft\b/i, "Craft"]] as [RegExp, string][]) {
    if (take(re)) (out.tiers ??= []).push(tier);
  }

  for (const [re, form, type] of FORM_RULES) {
    if (take(re)) {
      (out.forms ??= []).push(form);
      if (!(out.productTypes ?? []).includes(type)) (out.productTypes ??= []).push(type);
    }
  }
  for (const [re, g] of SIZE_WORDS) {
    if (re.test(s)) {
      (out.sizesG ??= []).push(g);
      // "eighth", "ounce" and "quarter" also say flower.
      if (/eighth|ounce|zip|quarter/i.test(s.match(re)![0]) && !out.productTypes) out.productTypes = ["Flower"];
      s = s.replace(re, " ");
    }
  }
  const gram = take(/(?<![\d.$])(\d+(?:\.\d+)?)\s*(?:g|grams?)\b/i);
  if (gram) (out.sizesG ??= []).push(Number(gram[1]));
  if (take(/\binfused\b/i)) out.infused = "only";

  for (const [re, type] of TYPE_WORDS) {
    if (take(re) && !(out.productTypes ?? []).includes(type)) (out.productTypes ??= []).push(type);
  }
  for (const t of ["Indica", "Sativa", "Hybrid"]) {
    if (take(new RegExp(`\\b${t}s?\\b`, "i"))) (out.strainTypes ??= []).push(t);
  }
  if (take(/\b(?:cheapest|lowest\s+price|best\s+price)\b/i)) out.sort = "price_per_g";
  if (take(/\b(?:closest|nearest|nearby)\b/i)) out.sort = "distance";

  const rest = s
    .replace(/\b(?:find|show|me|for|the|a|an|some|cheap|any|with|in|near|around|of|and|i|want|need|price|prices)\b/gi, " ")
    .replace(/[^\w\s'&.-]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (rest) out.text = rest;
  return out;
}
