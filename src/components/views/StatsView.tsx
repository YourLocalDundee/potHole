"use client";

import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { WEEKDAY_NAMES } from "@/lib/deals";
import { dateTime, money } from "../ui";
import PriceTrend from "../PriceTrend";
import styles from "../App.module.css";

interface Stats {
  medians: { state: string; city: string; product_type: string; weight_g: number; median_ppg: number; prices: number; stores: number; state_total: number }[];
  weekdays: { dow: number; drops: number; rises: number; sales_started: number; avg_change_pct: number | null }[];
  tracking: { since: string | null; changes: number };
  builtAt?: string;
  events: { kind: string; detail: string; at: string; store_name: string; city: string | null }[];
  programs: { asOf: string; states: { code: string; name: string; program: string; note?: string; stores: number }[] };
}

const PROGRAM_LABEL: Record<string, string> = {
  "adult-use": "Adult-use", medical: "Medical", "low-THC": "Low-THC / CBD only", none: "None",
};

export default function StatsView() {
  const [st, setSt] = useState<Stats | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [state, setState] = useState("");
  useEffect(() => {
    api<Stats>("/api/stats").then((r) => {
      setSt(r);
      // The state with the most prices first.
      const counts = new Map<string, number>();
      for (const m of r.medians) if (m.state_total) counts.set(m.state, (counts.get(m.state) ?? 0) + m.prices);
      setState([...counts].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "");
    }).catch((e) => setError((e as Error).message));
  }, []);

  const rows = st?.medians.filter((m) => m.state === state) ?? [];
  const cols = [...new Map(rows.map((r) => [`${r.product_type}|${r.weight_g}`, r])).values()].map((r) => ({ type: r.product_type, w: r.weight_g }));
  const places = [...new Set(rows.map((r) => r.city))].sort((a, b) => (a === "" ? -1 : b === "" ? 1 : a.localeCompare(b)));
  const cell = (city: string, type: string, w: number) => rows.find((r) => r.city === city && r.product_type === type && r.weight_g === w);
  const maxCount = Math.max(1, ...(st?.weekdays ?? []).map((d) => d.drops + d.rises));

  return (
    <div className={styles.view}>
      <h2>Reports</h2>
      <PriceTrend />
      {error && <p className={styles.error}>{error}</p>}
      {!st && !error && <p className={styles.hint}>Loading…</p>}
      {st && (
        <>
          <h3>Median price per gram</h3>
          <label className={styles.inline}>State{" "}
            <select value={state} onChange={(e) => setState(e.target.value)}>
              {[...new Set(st.medians.map((m) => m.state))].map((x) => <option key={x}>{x}</option>)}
            </select>
          </label>
          <p className={styles.hint}>
            Prices with data problems are left out; a cell needs at least 3 prices.
            {st.builtAt ? ` Worked out ${dateTime(st.builtAt)}; updated every 6 hours.` : ""}
          </p>
          <div className={styles.scrollX}>
            <table className={styles.table}>
              <thead>
                <tr><th>City</th>{cols.map((c) => <th key={`${c.type}${c.w}`}>{c.type} {c.w} g</th>)}</tr>
              </thead>
              <tbody>
                {places.map((city) => (
                  <tr key={city} className={city === "" ? styles.current : ""}>
                    <td>{city || `All of ${state}`}</td>
                    {cols.map((c) => {
                      const m = cell(city, c.type, c.w);
                      return <td key={`${c.type}${c.w}`} title={m ? `${m.prices} prices at ${m.stores} stores` : ""}>{m ? money(m.median_ppg) : ""}</td>;
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <h3>Price changes by day of the week</h3>
          <p className={styles.hint}>
            {st.tracking.since ? `From ${st.tracking.changes.toLocaleString()} price changes seen since ${dateTime(st.tracking.since)}.` : "No price history yet."}
            {" "}Patterns get clearer after a few weeks of daily refreshes.
          </p>
          <div className={styles.bars}>
            {WEEKDAY_NAMES.map((name, dow) => {
              const d = st.weekdays.find((x) => x.dow === dow);
              return (
                <div key={name} className={styles.barRow}>
                  <span className={styles.barLabel}>{name}</span>
                  <span className={styles.barDrop} style={{ width: `${((d?.drops ?? 0) / maxCount) * 60}%` }} />
                  <span className={styles.barRise} style={{ width: `${((d?.rises ?? 0) / maxCount) * 60}%` }} />
                  <span className={styles.hint}>
                    {d ? `${d.drops} drops, ${d.rises} rises, ${d.sales_started} sales started${d.avg_change_pct !== null ? `, avg ${d.avg_change_pct > 0 ? "+" : ""}${d.avg_change_pct}%` : ""}` : "no changes"}
                  </span>
                </div>
              );
            })}
          </div>

          <h3>Store openings, closings and changes</h3>
          {!st.events.length && <p className={styles.hint}>None yet. They show up as refreshes find new, missing, renamed or re-licensed stores.</p>}
          <ul className={styles.plainList}>
            {st.events.map((e, i) => (
              <li key={i}><span className={styles.badge}>{e.kind.replace("_", " ")}</span> {e.store_name}{e.city ? `, ${e.city}` : ""}: {e.detail}
                <span className={styles.hint}> · {dateTime(e.at)}</span></li>
            ))}
          </ul>

          <h3>State programs</h3>
          <p className={styles.hint}>As of {st.programs.asOf}. Laws change: check the state&apos;s own site. Tracking new bills needs a LegiScan API key and isn&apos;t set up.</p>
          <div className={styles.scrollX}>
            <table className={styles.table}>
              <thead><tr><th>State</th><th>Program</th><th>Stores loaded</th><th>Note</th></tr></thead>
              <tbody>
                {st.programs.states.map((p) => (
                  <tr key={p.code}><td>{p.name}</td><td>{PROGRAM_LABEL[p.program] ?? p.program}</td><td>{p.stores || ""}</td><td className={styles.sub}>{p.note ?? ""}</td></tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
    </div>
  );
}
