"use client";

import { useEffect, type ReactNode } from "react";
import styles from "./App.module.css";

export const money = (v: number | string | null | undefined) =>
  v === null || v === undefined || v === "" ? "" : `$${Number(v).toFixed(2)}`;

/** "5 min ago", "3 h ago", "2 d ago" */
export function ago(iso: string | null | undefined): string {
  if (!iso) return "";
  const min = (Date.now() - Date.parse(iso)) / 60000;
  if (min < 60) return `${Math.max(1, Math.round(min))} min ago`;
  if (min < 48 * 60) return `${Math.round(min / 60)} h ago`;
  return `${Math.round(min / 1440)} d ago`;
}

export const dateTime = (iso: string | null | undefined) =>
  iso ? new Date(iso).toLocaleString("en-US", { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }) : "";

/** Green for the cheapest, through amber, to red for the most expensive. */
export function priceColor(v: number | null, min: number, max: number): string {
  if (v === null || !Number.isFinite(v)) return "#9ca3af";
  const t = max > min ? Math.min(1, Math.max(0, (v - min) / (max - min))) : 0;
  const stops = [[21, 128, 61], [202, 138, 4], [185, 28, 28]];
  const [a, b, u] = t < 0.5 ? [stops[0], stops[1], t * 2] : [stops[1], stops[2], (t - 0.5) * 2];
  const c = a.map((x, i) => Math.round(x + (b[i] - x) * u));
  return `rgb(${c[0]}, ${c[1]}, ${c[2]})`;
}

export function Modal({ title, onClose, children, wide }: { title: string; onClose: () => void; children: ReactNode; wide?: boolean }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className={styles.backdrop} onClick={onClose}>
      <div className={`${styles.modal} ${wide ? styles.modalWide : ""}`} role="dialog" aria-label={title}
        onClick={(e) => e.stopPropagation()}>
        <div className={styles.modalHead}>
          <h2>{title}</h2>
          <button type="button" className={styles.close} onClick={onClose} aria-label="Close">×</button>
        </div>
        <div className={styles.modalBody}>{children}</div>
      </div>
    </div>
  );
}

export interface HistoryPoint { observed_at: string; price: number; original_price: number | null; on_sale: boolean | null }

/** Step chart of a price over time (each point holds until the next change). */
export function PriceChart({ points, width = 520, height = 160 }: { points: HistoryPoint[]; width?: number; height?: number }) {
  if (!points.length) return <p className={styles.hint}>No price history yet.</p>;
  const xs = points.map((p) => Date.parse(p.observed_at));
  // The last price holds to the right edge (a day past the last change).
  const t0 = Math.min(...xs), t1 = Math.max(...xs) + 86400000;
  const ys = points.flatMap((p) => [p.price, p.original_price ?? p.price]);
  const lo = Math.min(...ys) * 0.95, hi = Math.max(...ys) * 1.05 || 1;
  const pad = { l: 44, r: 10, t: 10, b: 24 };
  const X = (t: number) => pad.l + ((t - t0) / Math.max(1, t1 - t0)) * (width - pad.l - pad.r);
  const Y = (v: number) => pad.t + (1 - (v - lo) / Math.max(0.01, hi - lo)) * (height - pad.t - pad.b);
  let d = "";
  points.forEach((p, i) => {
    const x = X(xs[i]), y = Y(p.price);
    d += i === 0 ? `M${x},${y}` : `H${x}V${y}`;
  });
  d += `H${X(t1)}`;
  const ticks = [lo, (lo + hi) / 2, hi];
  return (
    <svg className={styles.chart} viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Price history">
      {ticks.map((v) => (
        <g key={v}>
          <line x1={pad.l} x2={width - pad.r} y1={Y(v)} y2={Y(v)} className={styles.chartGrid} />
          <text x={pad.l - 6} y={Y(v) + 4} textAnchor="end" className={styles.chartText}>${v.toFixed(hi - lo < 10 ? 2 : 0)}</text>
        </g>
      ))}
      <path d={d} className={styles.chartLine} />
      {points.map((p, i) => (
        <circle key={i} cx={X(xs[i])} cy={Y(p.price)} r={3.5} className={p.on_sale ? styles.chartSale : styles.chartDot}>
          <title>{`${dateTime(p.observed_at)}: ${money(p.price)}${p.on_sale ? ` (sale, was ${money(p.original_price)})` : ""}`}</title>
        </circle>
      ))}
      <text x={pad.l} y={height - 6} className={styles.chartText}>{new Date(t0).toLocaleDateString()}</text>
      <text x={width - pad.r} y={height - 6} textAnchor="end" className={styles.chartText}>{new Date(Math.max(...xs)).toLocaleDateString()}</text>
    </svg>
  );
}

/** Downloads text as a file (CSV export). */
export function download(name: string, text: string, type = "text/csv") {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function csv(rows: (string | number | null | undefined)[][]): string {
  return rows.map((r) => r.map((v) => {
    const s = v === null || v === undefined ? "" : String(v);
    return /[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
  }).join(",")).join("\n") + "\n";
}
