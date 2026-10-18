"use client";

import { useEffect, useState } from "react";
import { api, isNativeApp } from "@/lib/api";
import { ELIGIBILITY, ELIGIBILITY_LABELS, type Eligibility } from "@/lib/deals";
import { loadPrefs, savePrefs, type MyDiscount, type Prefs } from "@/lib/prefs";
import GetTheApp from "../GetTheApp";
import ProfileSettings from "../ProfileSettings";
import RemoteSettings from "../RemoteSettings";
import styles from "../App.module.css";

interface TaxRate { state: string; city: string; layer: string; applies_to: string; rate: number; note: string | null }
interface ServerSettings { scheduleEnabled: boolean; spreadMinutes: number }

export default function SettingsView() {
  const [prefs, setPrefs] = useState<Prefs>(() => loadPrefs());
  const [server, setServerSettings] = useState<ServerSettings | null>(null);
  const [taxes, setTaxes] = useState<TaxRate[]>([]);
  const [msg, setMsg] = useState<string | null>(null);
  const [storeQ, setStoreQ] = useState("");
  const [storeHits, setStoreHits] = useState<{ id: number; name: string; city: string | null }[]>([]);
  const [newDisc, setNewDisc] = useState<MyDiscount>({ pct: 10 });

  useEffect(() => {
    api<{ settings: ServerSettings; taxRates: TaxRate[] }>("/api/settings")
      .then((r) => { setServerSettings(r.settings); setTaxes(r.taxRates); }).catch((e) => setMsg((e as Error).message));
  }, []);

  useEffect(() => {
    if (storeQ.trim().length < 2) return;
    const t = setTimeout(() => {
      api<{ stores: { id: number; name: string; city: string | null }[] }>(`/api/stores?q=${encodeURIComponent(storeQ)}`)
        .then((r) => setStoreHits(r.stores)).catch(() => undefined);
    }, 250);
    return () => clearTimeout(t);
  }, [storeQ]);

  const updatePrefs = (p: Prefs) => { setPrefs(p); savePrefs(p); };

  async function saveServer(patch: Partial<ServerSettings>) {
    try {
      await api("/api/settings", { method: "PUT", body: { settings: patch } });
      setServerSettings((s) => (s ? { ...s, ...patch } : s));
      setMsg("Saved.");
    } catch (e) {
      setMsg((e as Error).message);
    }
  }

  async function saveTaxes() {
    try {
      await api("/api/settings", {
        method: "PUT",
        body: { taxRates: taxes.map((t) => ({ state: t.state, city: t.city, layer: t.layer, appliesTo: t.applies_to, rate: Number(t.rate), note: t.note ?? undefined })) },
      });
      setMsg("Tax rates saved.");
    } catch (e) {
      setMsg((e as Error).message);
    }
  }

  const setTax = (i: number, patch: Partial<TaxRate>) => setTaxes(taxes.map((t, k) => (k === i ? { ...t, ...patch } : t)));

  return (
    <div className={styles.view}>
      <h2>Settings</h2>
      {msg && <p className={styles.notice} onClick={() => setMsg(null)}>{msg}</p>}

      {!isNativeApp() && <GetTheApp />}
      <ProfileSettings />
      {isNativeApp() && <RemoteSettings />}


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

      <section className={styles.card}>
        <h3>Tax rates</h3>
        <p className={styles.hint}>
          Used for &quot;after tax&quot; prices when a store doesn&apos;t say its prices include tax. A rate with no city applies
          to the whole state. Oklahoma&apos;s state sales tax and medical excise are filled in; add your city&apos;s and county&apos;s
          sales tax for exact totals.
        </p>
        <div className={styles.scrollX}>
          <table className={styles.table}>
            <thead><tr><th>State</th><th>City</th><th>Tax</th><th>Applies to</th><th>Rate %</th><th>Note</th><th></th></tr></thead>
            <tbody>
              {taxes.map((t, i) => (
                <tr key={i}>
                  <td><input className={styles.tiny} value={t.state} maxLength={2} onChange={(e) => setTax(i, { state: e.target.value.toUpperCase() })} /></td>
                  <td><input value={t.city} placeholder="(statewide)" onChange={(e) => setTax(i, { city: e.target.value })} /></td>
                  <td><select value={t.layer} onChange={(e) => setTax(i, { layer: e.target.value })}>
                    <option value="state_sales">State sales</option><option value="cannabis_excise">Cannabis excise</option>
                    <option value="county_sales">County sales</option><option value="city_sales">City sales</option>
                  </select></td>
                  <td><select value={t.applies_to} onChange={(e) => setTax(i, { applies_to: e.target.value })}>
                    <option value="all">Everyone</option><option value="medical">Medical</option><option value="recreational">Recreational</option>
                  </select></td>
                  <td><input className={styles.tiny} type="number" min={0} max={50} step="0.001" value={t.rate} onChange={(e) => setTax(i, { rate: Number(e.target.value) })} /></td>
                  <td><input value={t.note ?? ""} onChange={(e) => setTax(i, { note: e.target.value })} /></td>
                  <td><button type="button" onClick={() => setTaxes(taxes.filter((_, k) => k !== i))}>×</button></td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className={styles.row}>
          <button type="button" onClick={() => setTaxes([...taxes, { state: "OK", city: "", layer: "city_sales", applies_to: "all", rate: 0, note: null }])}>Add a rate</button>
          <button type="button" className={styles.primary} onClick={saveTaxes}>Save tax rates</button>
        </div>
      </section>

      {server && (
        <section className={styles.card}>
          <h3>Menu refresh</h3>
          <label className={styles.check}>
            <input type="checkbox" checked={server.scheduleEnabled} onChange={(e) => saveServer({ scheduleEnabled: e.target.checked })} />
            Refresh menus on a schedule while potHole is running
          </label>
          <label>Spread each refresh over (minutes)
            <input type="number" min={0} max={1440} defaultValue={server.spreadMinutes} onBlur={(e) => saveServer({ spreadMinutes: Number(e.target.value) })} />
          </label>
        </section>
      )}
    </div>
  );
}
