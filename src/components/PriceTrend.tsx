"use client";

// The price trend on the Reports screen (FEATURES.md, 2026-10-19; Joseph: "Number three first"): whether prices of
// the same items are going up or down, by category, for a state or the whole US, and potHole's median eighth against
// WeedBuddy's published one (/api/price-index).
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { money } from "./ui";
import styles from "./App.module.css";

interface Point { day: string; paid: number; shelf: number }
interface Category {
  category: string; items: number; points: Point[]; change7: number; change30: number; sinceStart: number;
  shelfSinceStart: number; up7: number; down7: number;
}
interface Compare { state: string; city: string; theirs: number; sample: number | null; as_of: string; ours: number; prices: number; stores: number }
interface Trend { state: string; states: string[]; start: string | null; categories: Category[]; weedbuddy: Compare[] }

const COLORS: Record<string, string> = {
  All: "currentColor", Flower: "#16a34a", Vapes: "#2563eb", "Pre-rolls": "#d97706", Concentrates: "#9333ea", Edibles: "#db2777",
};
const signed = (n: number) => `${n > 0 ? "+" : ""}${n.toFixed(1)}%`;
const shortDay = (d: string) => new Date(`${d}T12:00:00Z`).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });

function Chart({ cats }: { cats: Category[] }) {
  const W = 600, H = 180, PAD = 34;
  const all = cats.flatMap((c) => c.points.map((p) => p.paid));
  const days = [...new Set(cats.flatMap((c) => c.points.map((p) => p.day)))].sort();
  if (days.length < 2) return null;
  const lo = Math.min(99, ...all), hi = Math.max(101, ...all);
  const x = (d: string) => PAD + ((W - PAD - 8) * days.indexOf(d)) / (days.length - 1);
  const y = (v: number) => 8 + ((H - 28) * (hi - v)) / (hi - lo);
  return (
    <svg viewBox={`0 0 ${W} ${H}`} width="100%" role="img" aria-label="Price index by day" style={{ maxWidth: 720 }}>
      <line x1={PAD} x2={W - 8} y1={y(100)} y2={y(100)} stroke="currentColor" strokeOpacity={0.25} strokeDasharray="4 4" />
      <text x={2} y={y(hi) + 4} fontSize={11} fill="currentColor">{hi.toFixed(1)}</text>
      <text x={2} y={y(100) + 4} fontSize={11} fill="currentColor">100</text>
      <text x={2} y={y(lo) + 4} fontSize={11} fill="currentColor">{lo.toFixed(1)}</text>
      <text x={PAD} y={H - 4} fontSize={11} fill="currentColor">{shortDay(days[0])}</text>
      <text x={W - 8} y={H - 4} fontSize={11} fill="currentColor" textAnchor="end">{shortDay(days[days.length - 1])}</text>
      {cats.map((c) => (
        <polyline key={c.category} fill="none" stroke={COLORS[c.category] ?? "#64748b"} strokeWidth={c.category === "All" ? 2.5 : 1.5}
          points={c.points.map((p) => `${x(p.day)},${y(p.paid)}`).join(" ")} />
      ))}
    </svg>
  );
}

export default function PriceTrend() {
  const [state, setState] = useState("US");
  const [t, setT] = useState<Trend | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api<Trend>(`/api/price-index?state=${state}`).then(setT).catch((e) => setError((e as Error).message));
  }, [state]);
  // The whole US: one row a state. A state: it and its cities.
  const compare = (t?.weedbuddy ?? []).filter((r) => (state === "US" ? !r.city : r.state === state));

  return (
    <>
      <h3>Price trend</h3>
      {error && <p className={styles.error}>{error}</p>}
      {!t && !error && <p className={styles.hint}>Loading…</p>}
      {t && !t.categories.length && (
        <p className={styles.hint}>Not worked out yet. The worker adds each finished day after midnight, Central time.</p>
      )}
      {t && t.categories.length > 0 && (
        <>
          <label className={styles.inline}>Where{" "}
            <select value={state} onChange={(e) => setState(e.target.value)}>
              {t.states.map((s) => <option key={s} value={s}>{s === "US" ? "Whole US" : s}</option>)}
            </select>
          </label>
          <p className={styles.hint}>
            How the same items&apos; prices moved, day by day: 100 is {t.start ? shortDay(t.start) : "the start"}, so 102 means 2%
            higher. New stores and states being loaded don&apos;t move it, only stores changing their own prices. Sale prices
            count; &quot;Without sales&quot; uses regular prices. It gets more telling after a few weeks.
          </p>
          <Chart cats={t.categories} />
          <div className={styles.scrollX}>
            <table className={styles.table}>
              <thead>
                <tr><th>Category</th><th>Prices tracked</th><th>Last 7 days</th><th>Last 30 days</th><th>Since start</th>
                  <th>Without sales</th><th>Went up / down (7 days)</th></tr>
              </thead>
              <tbody>
                {t.categories.map((c) => (
                  <tr key={c.category}>
                    <td><span style={{ color: COLORS[c.category] ?? "#64748b" }}>■</span> {c.category === "All" ? "Everything" : c.category}</td>
                    <td>{c.items.toLocaleString()}</td>
                    <td>{signed(c.change7)}</td>
                    <td>{signed(c.change30)}</td>
                    <td>{signed(c.sinceStart)}</td>
                    <td>{signed(c.shelfSinceStart)}</td>
                    <td>{c.up7.toLocaleString()} / {c.down7.toLocaleString()}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
      {t && compare.length > 0 && (
        <>
          <h3>Median eighth against WeedBuddy</h3>
          <p className={styles.hint}>
            A check on potHole&apos;s prices: WeedBuddy publishes the median price of an eighth by state and city from
            recreational menus (as of {compare[0].as_of}){state === "US" ? "; pick a state above for its cities" : ""}. potHole&apos;s is today&apos;s, with the same rules
            (recreational, $8 to $120, at least 50 prices for a state and 15 for a city). Data:{" "}
            <a href="https://github.com/sarmis500-web/cannabis-price-index" target="_blank" rel="noreferrer">WeedBuddy Cannabis
            Price Index</a>, CC BY 4.0.
          </p>
          <div className={styles.scrollX}>
            <table className={styles.table}>
              <thead><tr><th>Where</th><th>WeedBuddy</th><th>potHole</th><th>Difference</th></tr></thead>
              <tbody>
                {compare.map((r) => (
                  <tr key={`${r.state}|${r.city}`} className={r.city ? "" : styles.current}>
                    <td>{r.city ? `${r.city}, ${r.state}` : `All of ${r.state}`}</td>
                    <td>{money(r.theirs)}{r.sample ? <span className={styles.sub}> · {r.sample.toLocaleString()} prices</span> : null}</td>
                    <td>{money(r.ours)}<span className={styles.sub}> · {r.prices.toLocaleString()} prices, {r.stores} {r.stores === 1 ? "store" : "stores"}</span></td>
                    <td>{signed(((r.ours - r.theirs) / r.theirs) * 100)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
    </>
  );
}
