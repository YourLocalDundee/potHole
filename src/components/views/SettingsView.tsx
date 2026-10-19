"use client";

import OfflineAreas from "../OfflineAreas";
import { useEffect, useState } from "react";
import { api, isNativeApp } from "@/lib/api";
import { ELIGIBILITY, ELIGIBILITY_LABELS, type Eligibility } from "@/lib/deals";
import { loadPrefs, savePrefs, type MyDiscount, type Prefs } from "@/lib/prefs";
import GetTheApp from "../GetTheApp";
import ProfileSettings from "../ProfileSettings";
import RemoteSettings from "../RemoteSettings";
import styles from "../App.module.css";


export default function SettingsView() {
  const [prefs, setPrefs] = useState<Prefs>(() => loadPrefs());
  const [msg, setMsg] = useState<string | null>(null);
  const [storeQ, setStoreQ] = useState("");
  const [storeHits, setStoreHits] = useState<{ id: number; name: string; city: string | null }[]>([]);
  const [newDisc, setNewDisc] = useState<MyDiscount>({ pct: 10 });

  useEffect(() => {
    if (storeQ.trim().length < 2) return;
    const t = setTimeout(() => {
      api<{ stores: { id: number; name: string; city: string | null }[] }>(`/api/stores?q=${encodeURIComponent(storeQ)}`)
        .then((r) => setStoreHits(r.stores)).catch(() => undefined);
    }, 250);
    return () => clearTimeout(t);
  }, [storeQ]);

  const updatePrefs = (p: Prefs) => { setPrefs(p); savePrefs(p); };

  return (
    <div className={styles.view}>
      <h2>Settings</h2>
      {msg && <p className={styles.notice} onClick={() => setMsg(null)}>{msg}</p>}

      {!isNativeApp() && <GetTheApp />}
      <ProfileSettings />
      {isNativeApp() && <RemoteSettings />}
      {isNativeApp() && <OfflineAreas />}


      <section className={styles.card}>
        <h3>Which price counts</h3>
        {(["best", "sale", "regular"] as const).map((b) => (
          <label key={b} className={styles.check}>
            <input type="radio" name="basis" checked={prefs.priceBasis === b} onChange={() => updatePrefs({ ...prefs, priceBasis: b })} />
            {{ best: "Best: sale price, minus your discounts and deals you qualify for", sale: "Menu price (sales included)", regular: "Regular price (ignore sales)" }[b]}
          </label>
        ))}
        <h3>Deals I qualify for</h3>
        <p className={styles.hint}>Store deals for these groups (read from the store&apos;s own deal text) are taken off the price when ranking.</p>
        <div className={styles.chips}>
          {ELIGIBILITY.map((e) => (
            <label key={e} className={styles.chip}>
              <input type="checkbox" checked={prefs.eligibility.includes(e)} onChange={() => updatePrefs({
                ...prefs, eligibility: prefs.eligibility.includes(e) ? prefs.eligibility.filter((x) => x !== e) : [...prefs.eligibility, e as Eligibility],
              })} /> {ELIGIBILITY_LABELS[e]}
            </label>
          ))}
        </div>
        <h3>My discounts</h3>
        <p className={styles.hint}>Patient card, loyalty or employee discounts, at one store, for one brand, or everywhere.</p>
        <ul className={styles.plainList}>
          {prefs.discounts.map((d, i) => (
            <li key={i}>{d.pct}% off {d.storeName ? `at ${d.storeName}` : d.brand ? `${d.brand} products` : "everywhere"}{d.brand && d.storeName ? ` (${d.brand})` : ""}
              {d.note ? ` — ${d.note}` : ""}{" "}
              <button type="button" onClick={() => updatePrefs({ ...prefs, discounts: prefs.discounts.filter((_, k) => k !== i) })}>Remove</button></li>
          ))}
        </ul>
        <div className={styles.form}>
          <label>Store (leave empty for every store)
            <input value={newDisc.storeName ?? storeQ} onChange={(e) => { setStoreQ(e.target.value); setNewDisc({ ...newDisc, storeId: undefined, storeName: undefined }); }} />
          </label>
          {storeQ.trim().length >= 2 && storeHits.length > 0 && !newDisc.storeId && (
            <ul className={styles.plainList}>
              {storeHits.map((h) => (
                <li key={h.id}><button type="button" onClick={() => { setNewDisc({ ...newDisc, storeId: h.id, storeName: h.name }); setStoreHits([]); }}>
                  {h.name}{h.city ? `, ${h.city}` : ""}</button></li>
              ))}
            </ul>
          )}
          <label>Brand (optional)
            <input value={newDisc.brand ?? ""} onChange={(e) => setNewDisc({ ...newDisc, brand: e.target.value || undefined })} />
          </label>
          <div className={styles.two}>
            <label>Percent off
              <input type="number" min={1} max={100} value={newDisc.pct} onChange={(e) => setNewDisc({ ...newDisc, pct: Number(e.target.value) })} />
            </label>
            <label>Note
              <input value={newDisc.note ?? ""} placeholder="patient card" onChange={(e) => setNewDisc({ ...newDisc, note: e.target.value || undefined })} />
            </label>
          </div>
          <button type="button" onClick={() => {
            updatePrefs({ ...prefs, discounts: [...prefs.discounts, newDisc] });
            setNewDisc({ pct: 10 });
            setStoreQ("");
          }} disabled={!newDisc.pct}>Add discount</button>
        </div>
      </section>


    </div>
  );
}
