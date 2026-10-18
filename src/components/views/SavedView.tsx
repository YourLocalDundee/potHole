"use client";

import { useCallback, useEffect, useState } from "react";
import { api } from "@/lib/api";
import type { SearchInput } from "@/server/search";
import { ago, money } from "../ui";
import styles from "../App.module.css";

interface Saved {
  id: number;
  name: string;
  query: SearchInput;
  alert: string | null;
  drop_pct: number | null;
  last_best: number | null;
  last_best_label: string | null;
  created_at: string;
  checked_at: string | null;
  unread: number;
}

interface DigestSection {
  savedSearchId: number;
  name: string;
  topDeals: { id: number; name: string; storeName: string; effPrice: number; effPricePerG: number | null; weightG: number | null; dealReasons: string[] }[];
  alerts: { title: string; body: string | null; createdAt: string }[];
}

const ALERTS: [string, string][] = [
  ["", "No alert"],
  ["new_low", "New lowest price"],
  ["drop", "Price drops by…"],
  ["new_match", "Something new matches (a brand or strain shows up)"],
  ["follow_cheapest", "The cheapest store changes"],
];

/** Saved searches: run them, and choose their alerts and digests. */
export default function SavedView({ onRun, refresh }: { onRun: (q: SearchInput) => void; refresh: number }) {
  const [saved, setSaved] = useState<Saved[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [digest, setDigest] = useState<{ period: string; sections: DigestSection[] } | null>(null);
  const [checking, setChecking] = useState(false);

  const load = useCallback(() => {
    api<{ saved: Saved[] }>("/api/saved").then((r) => setSaved(r.saved)).catch((e) => setError((e as Error).message));
  }, []);
  useEffect(load, [load, refresh]);

  async function patch(id: number, body: Record<string, unknown>) {
    try {
      await api(`/api/saved/${id}`, { method: "PATCH", body });
      load();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function remove(id: number) {
    await api(`/api/saved/${id}`, { method: "DELETE" }).catch((e) => setError((e as Error).message));
    load();
  }

  async function checkNow() {
    setChecking(true);
    try {
      const r = await api<{ raised: number }>("/api/alerts", { body: { check: true } });
      setError(r.raised ? null : "No new alerts.");
      load();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setChecking(false);
    }
  }

  async function showDigest(period: "daily" | "weekly") {
    try {
      setDigest(await api(`/api/digest?period=${period}&all=1`));
    } catch (e) {
      setError((e as Error).message);
    }
  }

  return (
    <div className={styles.view}>
      <h2>Saved searches</h2>
      <p className={styles.hint}>
        Save a search from the Search screen. Alerts are checked after every menu refresh and show on the Alerts
        screen. A digest lists each saved search&apos;s best deals now and its alerts from the day or week.
      </p>
      <div className={styles.row}>
        <button type="button" onClick={checkNow} disabled={checking}>{checking ? "Checking…" : "Check alerts now"}</button>
        <button type="button" onClick={() => showDigest("daily")}>Today&apos;s digest</button>
        <button type="button" onClick={() => showDigest("weekly")}>This week&apos;s digest</button>
      </div>
      {error && <p className={styles.hint}>{error}</p>}
      {saved && !saved.length && <p className={styles.hint}>No saved searches yet.</p>}
      <div className={styles.cards}>
        {saved?.map((s) => (
          <div key={s.id} className={styles.card}>
            <div className={styles.cardHead}>
              <strong>{s.name}</strong>
              {s.unread > 0 && <span className={styles.badge}>{s.unread} new</span>}
            </div>
            <p className={styles.hint}>
              Saved {ago(s.created_at)}{s.checked_at ? ` · checked ${ago(s.checked_at)}` : ""}
              {s.last_best !== null ? ` · best so far ${money(s.last_best)}${s.last_best_label ? ` at ${s.last_best_label}` : ""}` : ""}
            </p>
            <div className={styles.form}>
              <label>Alert me when
                <select value={s.alert ?? ""} onChange={(e) => patch(s.id, { alert: e.target.value || null })}>
                  {ALERTS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
                </select>
              </label>
              {s.alert === "drop" && (
                <label>Drop of at least (%)
                  <input type="number" min={1} max={90} defaultValue={s.drop_pct ?? 10}
                    onBlur={(e) => patch(s.id, { dropPct: Number(e.target.value) })} />
                </label>
              )}
            </div>
            <div className={styles.row}>
              <button type="button" className={styles.primary} onClick={() => onRun(s.query)}>Run</button>
              <button type="button" onClick={() => remove(s.id)}>Delete</button>
            </div>
          </div>
        ))}
      </div>

      {digest && (
        <div className={styles.card}>
          <div className={styles.cardHead}>
            <strong>{digest.period === "daily" ? "Daily" : "Weekly"} digest</strong>
            <button type="button" onClick={() => setDigest(null)}>Close</button>
          </div>
          {!digest.sections.length && <p className={styles.hint}>No saved searches.</p>}
          {digest.sections.map((sec) => (
            <div key={sec.savedSearchId}>
              <h3>{sec.name}</h3>
              {sec.alerts.map((a) => <p key={a.createdAt + a.title}>• {a.title}</p>)}
              <ul className={styles.plainList}>
                {sec.topDeals.map((d) => (
                  <li key={d.id}>{d.name}{d.weightG ? ` (${d.weightG} g)` : ""} at {d.storeName}: <b>{money(d.effPrice)}</b>
                    {d.effPricePerG !== null && ` (${money(d.effPricePerG)}/g)`} <span className={styles.hint}>{d.dealReasons.slice(0, 2).join(", ")}</span></li>
                ))}
              </ul>
              {!sec.alerts.length && !sec.topDeals.length && <p className={styles.hint}>Nothing new.</p>}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
