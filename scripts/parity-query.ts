// The TypeScript side of the free-text check (PLAN-REWRITE.md milestone 7): `parseQuery` on typed searches, for
// `cargo test -p search --test query` to match field for field. The searches are hand-picked ones plus pieces of the
// patterns put together at random (the same ones every run).
//   npx tsx scripts/parity-query.ts
// Writes testdata/parity/query.json.gz: [[input, parsed], ...].
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { parseQuery } from "../src/lib/query-text";

const HAND = [
  "concentrate under $10/g", "sativa eighth over 25% thc on sale", "live rosin 1g under 30", "blue dream 3.5g",
  "under 2.5%", "under 25%", "21g", "find me some Blue Dream", "cheapest ounce near me", "best deals on carts",
  "no shake top shelf indica", "infused pre rolls", "non-infused prerolls", "gummies under 20", "delivery open now",
  "2g disposable", "half oz", "1/8 oz exotic", "half a gram live resin", "$5 per gram shake", "over 30% thc flower",
  "28g zips", "badder/budder", "rso oil syringe", "hybrids nearest", "drinks 100mg", "x<5", "max 12.50", "a gram",
  "one gram cart", "7g quarter", "14g", ".5g", "0.5 g", "3.5 g", "25%+ thc", "at least 20 % thc", "below $40",
  "cheaper than 15/g", "less than 9 a gram", "sugar cones", "Cookies Gary Payton", "O.G. Kush", "GG#4 smalls",
  "ground flower without trim", "not infused edibles", "craft mids", "mid-shelf premium", "", "   ", "日本 vape",
  "ſativa", "Indicas", "joints & blunts", "under 10 per g", "under$10/g", "show me the price of any wax",
  "1.7g", "2.5g", "10.5g", "1.28g", "13.5g", "1.14g", "eighth 3.5g", "3.5.5g", "a 3.5g eighth",
];

const PIECES = [
  "under", "below", "less than", "max", "<", "<=", "cheaper than", "over", "above", "at least", "min", ">", ">=",
  "$", "10", "12.5", "2.5", "25", "30", "0.5", "3.5", "7", "14", "28", "1", "2", "%", "% thc", "thc", "/g", "per g",
  "a gram", "g", "grams", "gram", "oz", "1/8", "1/4", "1/2 oz", "eighth", "eighths", "quarter", "half", "half a gram",
  "half an ounce", "ounce", "zip", "best deal", "top deals", "on sale", "sale", "deals", "discounted", "open now",
  "delivery", "delivered", "infused", "not infused", "non-infused", "no shake", "without trim", "no ground",
  "no smalls", "shake", "trim", "smalls", "ground flower", "top shelf", "mid shelf", "exotic", "premium", "mids",
  "craft", "live rosin", "live resin", "cured resin", "rosin", "diamonds", "sauce", "sugar", "badder", "budder",
  "shatter", "wax", "crumble", "hash", "kief", "rso", "oil", "distillate", "isolate", "jam", "disposable", "pods",
  "cart", "cartridges", "battery", "batterys", "pre-rolls", "pre rolls", "prerolls", "joint", "blunts",
  "concentrates", "dabs", "extract", "vape", "vape pens", "edibles", "gummy", "gummies", "chocolate", "drinks",
  "beverage", "soda", "flower", "buds", "indica", "sativas", "hybrid", "cheapest", "lowest price", "best price",
  "closest", "nearest", "nearby", "find", "show me", "the", "some", "cheap", "any", "with", "in", "near", "and",
  "i want", "need", "price", "blue dream", "Gelato", "GMO", "O.G.", "Cookies", "Wedding Cake", "#4", "&", "'s",
  "-", ".", "!", "(", ")", "5", "100mg", "x",
];

// A small fixed generator, so every run writes the same searches.
let seed = 20261024;
const rand = (n: number) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % n;
};

const inputs = [...HAND];
for (let i = 0; i < 20000; i++) {
  const n = 1 + rand(5);
  const parts: string[] = [];
  for (let k = 0; k < n; k++) parts.push(PIECES[rand(PIECES.length)]);
  // Mostly spaced, sometimes run together ("under$10/g").
  inputs.push(parts.join(rand(4) === 0 ? "" : " "));
}

const out = inputs.map((q) => [q, parseQuery(q)]);
writeFileSync("testdata/parity/query.json.gz", gzipSync(JSON.stringify(out)));
console.log(`${out.length} searches`);
