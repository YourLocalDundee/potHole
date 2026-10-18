// Measures store matching against the hand-checked test list (testdata/out/stores.csv): runs the
// same scoring the ingest uses on the saved Weedmaps and Leafly listings, and reports which
// Weedmaps/Leafly pairs it merges compared with the pairs a person checked.
//
//   npm run eval-matching            # at the threshold the ingest uses
//   npm run eval-matching -- --sweep # precision and recall at other thresholds too
import { readFileSync } from "node:fs";
import * as leafly from "../src/ingest/leafly";
import * as weedmaps from "../src/ingest/weedmaps";
import { MATCH_THRESHOLD, matchScore, type Candidate } from "../src/ingest/save";
import type { SourceStore } from "../src/ingest/types";

function parseCsv(text: string): Record<string, string>[] {
  const rows: string[][] = [];
  let row: string[] = [], cell = "", quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; }
      else if (c === '"') quoted = false;
      else cell += c;
    } else if (c === '"') quoted = true;
    else if (c === ",") { row.push(cell); cell = ""; }
    else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(cell); rows.push(row); row = []; cell = "";
    } else cell += c;
  }
  if (cell || row.length) { row.push(cell); rows.push(row); }
  const [head, ...body] = rows.filter((r) => r.length > 1);
  return body.map((r) => Object.fromEntries(head.map((h, i) => [h, r[i] ?? ""])));
}

const miles = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) => {
  const R = 3958.8, rad = Math.PI / 180;
  const dLat = (b.lat - a.lat) * rad, dLon = (b.lon - a.lon) * rad;
  const x = Math.sin(dLat / 2) ** 2 + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(dLon / 2) ** 2;
  return 2 * R * Math.asin(Math.sqrt(x));
};

const truth = parseCsv(readFileSync("testdata/out/stores.csv", "utf8"));
const wmSlugs = new Set(truth.map((r) => r.weedmaps_slug).filter(Boolean));
const lfSlugs = new Set(truth.map((r) => r.leafly_slug).filter(Boolean));
const truePairs = new Set(truth.filter((r) => r.weedmaps_slug && r.leafly_slug).map((r) => `${r.weedmaps_slug}|${r.leafly_slug}`));

const wmRaw = [
  ...JSON.parse(readFileSync("testdata/raw/wm/listings_p1.json", "utf8")).data.listings,
  ...JSON.parse(readFileSync("testdata/raw/wm/listings_p2.json", "utf8")).data.listings,
];
const wm: SourceStore[] = wmRaw.map((l: unknown) => weedmaps.toSourceStore(l)).filter((s: SourceStore) => wmSlugs.has(s.slug));
const lf: SourceStore[] = Object.values(JSON.parse(readFileSync("testdata/raw/leafly/stores.json", "utf8")))
  .map((s) => leafly.toSourceStore(s))
  .filter((s) => lfSlugs.has(s.slug));

/** Best-scoring Weedmaps store for each Leafly store (Weedmaps is ingested first, so it's what's stored). */
function scored() {
  return lf.map((l) => {
    let best: { slug: string; score: number; why: string[] } | null = null;
    for (const w of wm) {
      const d = miles(w, l);
      const sameCity = (w.city ?? "").toLowerCase() === (l.city ?? "").toLowerCase();
      if (d > 1 && !sameCity) continue; // the ingest only scores nearby or same-city stores
      const c: Candidate = { id: 0, name: w.name, address: w.address, city: w.city, state: w.state, phone: w.phone, miles: d, sources: ["weedmaps"] };
      const s = matchScore(l, c);
      if (!best || s.score > best.score) best = { slug: w.slug, score: s.score, why: s.why };
    }
    return { leafly: l, best };
  });
}

function evaluate(threshold: number, results: ReturnType<typeof scored>, verbose: boolean) {
  const predicted = new Set(results.filter((r) => r.best && r.best.score >= threshold).map((r) => `${r.best!.slug}|${r.leafly.slug}`));
  const tp = [...predicted].filter((p) => truePairs.has(p));
  const fp = [...predicted].filter((p) => !truePairs.has(p));
  const fn = [...truePairs].filter((p) => !predicted.has(p));
  const precision = predicted.size ? tp.length / predicted.size : 1;
  const recall = truePairs.size ? tp.length / truePairs.size : 1;
  if (verbose) {
    for (const p of fp) {
      const r = results.find((x) => `${x.best?.slug}|${x.leafly.slug}` === p)!;
      console.log(`  wrong merge: ${p} (score ${r.best!.score}: ${r.best!.why.join(", ")})`);
    }
    for (const p of fn) {
      const r = results.find((x) => p.endsWith(`|${x.leafly.slug}`));
      console.log(`  missed: ${p} (best was ${r?.best?.slug ?? "none"} at ${r?.best?.score ?? "-"})`);
    }
  }
  return { threshold, predicted: predicted.size, tp: tp.length, fp: fp.length, fn: fn.length, precision, recall };
}

const results = scored();
console.log(`${wm.length} Weedmaps and ${lf.length} Leafly stores from the test list; ${truePairs.size} hand-checked pairs`);
const main = evaluate(MATCH_THRESHOLD, results, true);
console.log(`threshold ${MATCH_THRESHOLD}: ${main.tp} right, ${main.fp} wrong merges, ${main.fn} missed — ` +
  `precision ${(main.precision * 100).toFixed(1)}%, recall ${(main.recall * 100).toFixed(1)}%`);
if (process.argv.includes("--sweep")) {
  for (const t of [0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.65, 0.7]) {
    const e = evaluate(t, results, false);
    console.log(`  ${t.toFixed(2)}: precision ${(e.precision * 100).toFixed(1)}%, recall ${(e.recall * 100).toFixed(1)}% (${e.fp} wrong, ${e.fn} missed)`);
  }
}
if (main.fp || main.fn) process.exitCode = 1;
