"use client";

// Trip history (PLAN-BILLS.md; Joseph, 2026-10-18): every finished trip's bill, per profile and synced like the cart,
// with totals by month. Receipt totals can be filled in afterwards, and a receipt photo added for each store (on a
// phone the camera opens).
import { useCallback, useEffect, useState } from "react";
import { api, assetUrl } from "@/lib/api";
import type { TripBill } from "@/lib/bill";
import BillTable from "../BillTable";
import { dateTime, money } from "../ui";
import styles from "../App.module.css";

interface Trip {
  id: number; finished_at: string; bill: TripBill; items: { name: string; storeId: number; price: number; size?: string | null }[];
  total: number; paid: number | null; saved: number; photo_key: string; photo_stores: number[];
}

const monthOf = (iso: string) => new Date(iso).toLocaleDateString(undefined, { year: "numeric", month: "long" });

export default function TripsView() {
  const [trips, setTrips] = useState<Trip[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    api<{ trips: Trip[] }>("/api/trips").then((r) => setTrips(r.trips)).catch((e) => setError((e as Error).message));
  }, []);
  useEffect(load, [load]);

  async function setPaid(t: Trip, storeId: number, amount: number | null) {
    try {
      await api(`/api/trips/${t.id}`, { method: "PATCH", body: { paid: { [String(storeId)]: amount } } });
      load();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function addPhoto(t: Trip, storeId: number, file: File) {
    const form = new FormData();
    form.set("store", String(storeId));
    form.set("photo", file);
    try {
      await api(`/api/trips/${t.id}/photo`, { method: "POST", form });
      load();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function remove(t: Trip) {
    try {
      await api(`/api/trips/${t.id}`, { method: "DELETE" });
      load();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  // Totals by month: what was paid where it was entered, else the estimate.
  const months = new Map<string, { spent: number; saved: number; trips: number }>();
  for (const t of trips ?? []) {
    const m = months.get(monthOf(t.finished_at)) ?? { spent: 0, saved: 0, trips: 0 };
    m.spent += t.paid ?? t.total;
    m.saved += t.saved;
    m.trips++;
    months.set(monthOf(t.finished_at), m);
  }

  return (
    <div className={styles.view}>
      <h2>Trips</h2>
      <p className={styles.hint}>
        Each trip you finish from the cart (&quot;Finish trip and save the bill&quot;), with what it cost. Your profile keeps
        them, so they show on your other devices too.
      </p>
      {error && <p className={styles.error}>{error}</p>}
      {trips && trips.length === 0 && <p className={styles.hint}>No trips yet.</p>}
      {months.size > 0 && (
        <table className={styles.table}>
          <thead><tr><th>Month</th><th>Trips</th><th>Spent</th><th>Saved</th></tr></thead>
          <tbody>
            {[...months].map(([m, v]) => (
              <tr key={m}><td>{m}</td><td>{v.trips}</td><td>{money(Math.round(v.spent * 100) / 100)}</td>
                <td>{money(Math.round(v.saved * 100) / 100)}</td></tr>
            ))}
          </tbody>
        </table>
      )}
      {(trips ?? []).map((t) => (
        <details key={t.id} className={styles.card}>
          <summary>
            <b>{dateTime(t.finished_at)}</b> · {t.bill.stores.map((s) => s.storeName).join(", ")} ·{" "}
            {t.paid != null ? <>paid <b>{money(t.paid)}</b></> : <>about <b>{money(t.total)}</b></>}
            {t.saved > 0 ? ` · saved ${money(t.saved)}` : ""}
          </summary>
          <BillTable bill={t.bill} onPaid={(id, amount) => void setPaid(t, id, amount)} />
          <ul className={styles.plainList}>
            {t.bill.stores.map((s) => (
              <li key={s.storeId}>
                <b>{s.storeName}</b>:{" "}
                {t.items.filter((i) => i.storeId === s.storeId).map((i) => `${i.name}${i.size ? ` (${i.size})` : ""} ${money(i.price)}`).join("; ")}
                <div className={styles.row}>
                  {t.photo_stores.includes(s.storeId) && (
                    // assetUrl: on the phone the photo comes through the app (there's no web server for a link).
                    <button type="button" onClick={() => void assetUrl(`/api/trips/${t.id}/photo?store=${s.storeId}&key=${t.photo_key}`)
                      .then((u) => window.open(u, "_blank")).catch((e) => setError((e as Error).message))}>
                      Receipt photo
                    </button>
                  )}
                  <label className={styles.sub}>
                    {t.photo_stores.includes(s.storeId) ? "Replace the receipt photo" : "Add a receipt photo"}{" "}
                    <input type="file" accept="image/*" capture="environment"
                      onChange={(e) => { const f = e.target.files?.[0]; if (f) void addPhoto(t, s.storeId, f); }} />
                  </label>
                </div>
              </li>
            ))}
          </ul>
          <button type="button" onClick={() => void remove(t)}>Remove this trip</button>
        </details>
      ))}
    </div>
  );
}
