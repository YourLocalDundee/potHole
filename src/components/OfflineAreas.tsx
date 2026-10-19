"use client";

// Areas kept on the phone for when minime and the internet are out of reach (PLAN-NO-NODE.md "Phone backup" items 3, 4
// and 7; Joseph, 2026-10-18), in the phone app's Settings: each area's size and date, Update, Check against minime and
// Remove. "Keep this area offline" on the Search screen adds one.
import { useCallback, useEffect, useState } from "react";
import { api } from "@/lib/api";
import { ago } from "./ui";
import styles from "./App.module.css";

interface Area { id: number; name: string; area: GeoJSON.Geometry; stores: number; items: number; bytes: number; downloaded_at: string }

const mb = (n: number) => `${(n / 1048576).toFixed(1)} MB`;

/** Downloads an area from minime and keeps it in the phone's own database. */
export async function keepAreaOffline(name: string, area: GeoJSON.Geometry): Promise<string> {
  const data = await api<{ stores: unknown[] }>("/api/offline/export", { body: { area } });
  const r = await api<{ stores: number; items: number; bytes: number }>("/api/offline/import", { body: { name, data } });
  return `Kept on this phone: ${r.stores} stores and ${r.items.toLocaleString()} items (${mb(r.bytes)}). Searches and trips there work with no internet.`;
}

interface Row { storeId: number; id: number; tier: number; price: number }

/** The same search on minime and on the phone's copy: how many of the cheapest prices agree. */
async function check(a: Area): Promise<string> {
  const body = { area: a.area, sort: "price", limit: 200, priceBasis: "sale" };
  const [remote, local] = await Promise.all([
    api<{ items: Row[]; total: { offers: number } }>("/api/search", { body }),
    api<{ items: Row[]; total: { offers: number } }>("/api/offline/search", { body }),
  ]);
  const key = (r: Row) => `${r.storeId}|${r.id}|${r.tier}|${r.price}`;
  const here = new Set(local.items.map(key));
  const same = remote.items.filter((r) => here.has(key(r))).length;
  const pct = remote.items.length ? Math.round((100 * same) / remote.items.length) : 100;
  return `${a.name}: ${pct}% of minime's ${remote.items.length} cheapest prices match the phone's copy. minime has ` +
    `${remote.total.offers.toLocaleString()} offers there, the phone ${local.total.offers.toLocaleString()}. Downloaded ` +
    `${ago(a.downloaded_at)}${pct < 90 ? "; menus change, so Update brings it up to date." : "."}`;
}

export default function OfflineAreas() {
  const [areas, setAreas] = useState<Area[] | null>(null);
  const [busy, setBusy] = useState<number | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const load = useCallback(() => {
    api<{ areas: Area[] }>("/api/offline/areas").then((r) => setAreas(r.areas)).catch((e) => setMsg((e as Error).message));
  }, []);
  useEffect(load, [load]);

  async function run(id: number, f: () => Promise<string | void>) {
    setBusy(id);
    setMsg(null);
    try {
      const m = await f();
      if (m) setMsg(m);
      load();
    } catch (e) {
      setMsg((e as Error).message);
    } finally {
      setBusy(null);
    }
  }

  return (
    <section className={styles.card}>
      <h3>Offline areas</h3>
      <p className={styles.hint}>
        Areas kept on this phone, with their menus and drive times, for when minime or the internet can&apos;t be reached.
        Add one with &quot;Keep this area offline&quot; after a search (up to 100 stores). Navigation goes through your maps app,
        which has its own offline maps.
      </p>
      {msg && <p className={styles.notice}>{msg}</p>}
      {areas && areas.length === 0 && <p className={styles.hint}>None yet.</p>}
      <ul className={styles.plainList}>
        {(areas ?? []).map((a) => (
          <li key={a.id}>
            <b>{a.name}</b> · {a.stores} stores, {a.items.toLocaleString()} items, {mb(a.bytes)} · {ago(a.downloaded_at)}
            <div className={styles.row}>
              <button type="button" disabled={busy !== null} onClick={() => run(a.id, () => keepAreaOffline(a.name, a.area))}>
                {busy === a.id ? "Working…" : "Update"}</button>
              <button type="button" disabled={busy !== null} onClick={() => run(a.id, () => check(a))}>Check against minime</button>
              <button type="button" disabled={busy !== null} onClick={() => run(a.id, async () => {
                await api(`/api/offline/areas?id=${a.id}`, { method: "DELETE" });
              })}>Remove</button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}
