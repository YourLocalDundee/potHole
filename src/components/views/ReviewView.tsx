"use client";

import { useCallback, useEffect, useState } from "react";
import { api, assetUrl } from "@/lib/api";
import { dateTime, money } from "../ui";
import styles from "../App.module.css";

/** A report's photo. On the web it links to the full-size image; the phone app shows it in place. */
function Photo({ id }: { id: number }) {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    let made: string | null = null;
    let live = true;
    assetUrl(`/api/reports/${id}/photo`).then((u) => {
      made = u;
      if (live) setUrl(u);
      else if (u.startsWith("blob:")) URL.revokeObjectURL(u);
    }).catch(() => undefined);
    return () => {
      live = false;
      if (made?.startsWith("blob:")) URL.revokeObjectURL(made);
    };
  }, [id]);
  if (!url) return null;
  const img = <img className={styles.reportPhoto} src={url} alt="Shelf or receipt" />;
  return url.startsWith("blob:") ? img : <a href={url} target="_blank" rel="noreferrer">{img}</a>;
}

interface Report {
  id: number; menu_item_id: number; tier: number; kind: string; reported_price: number | null; menu_price: number | null;
  note: string | null; status: string; created_at: string; reviewed_at: string | null; review_note: string | null;
  has_photo: boolean; name: string | null; brand: string | null; item_url: string | null; store_name: string | null;
  city: string | null; current_price: number | null; weight_g: number | null; label: string | null;
  log: { at: string; action: string; note: string | null }[] | null;
}

const KIND: Record<string, string> = {
  user_price: "Saw a different price", wrong_price: "Price is wrong", wrong_size: "Size is wrong",
  not_in_stock: "Not in stock", other: "Other",
};

/** The review queue for "report this price" and user-entered prices, with each report's history. */
export default function ReviewView() {
  const [status, setStatus] = useState("open");
  const [reports, setReports] = useState<Report[] | null>(null);
  const [notes, setNotes] = useState<Record<number, string>>({});
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    api<{ reports: Report[] }>(`/api/reports?status=${status}`).then((r) => setReports(r.reports))
      .catch((e) => setError((e as Error).message));
  }, [status]);
  useEffect(load, [load]);

  async function review(id: number, next: string) {
    try {
      await api(`/api/reports/${id}`, { method: "PATCH", body: { status: next, note: notes[id] || undefined } });
      load();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  return (
    <div className={styles.view}>
      <h2>Review queue</h2>
      <p className={styles.hint}>
        Accepting a &quot;wrong price&quot; report hides that price until the menu shows a different one. A user-entered price
        is used in searches until the menu price changes or 14 days pass; rejecting it stops that.
      </p>
      <div className={styles.segmented}>
        {["open", "accepted", "rejected", "all"].map((x) => (
          <button key={x} type="button" className={status === x ? styles.on : ""} onClick={() => setStatus(x)}>{x}</button>
        ))}
      </div>
      {error && <p className={styles.error}>{error}</p>}
      {reports && !reports.length && <p className={styles.hint}>Nothing here.</p>}
      <div className={styles.cards}>
        {reports?.map((r) => (
          <div key={r.id} className={styles.card}>
            <div className={styles.cardHead}>
              <strong>{KIND[r.kind] ?? r.kind}</strong>
              <span className={styles.badge}>{r.status}</span>
            </div>
            <p>
              {r.item_url ? <a href={r.item_url} target="_blank" rel="noreferrer">{r.name}</a> : r.name}
              {r.weight_g ? ` · ${r.weight_g} g` : r.label ? ` · ${r.label}` : ""}<br />
              <span className={styles.hint}>{r.store_name}{r.city ? `, ${r.city}` : ""} · reported {dateTime(r.created_at)}</span>
            </p>
            <p>
              Menu price when reported: {money(r.menu_price)} · now: {money(r.current_price)}
              {r.reported_price !== null && <> · <b>seen: {money(r.reported_price)}</b></>}
            </p>
            {r.note && <p className={styles.quote}>{r.note}</p>}
            {r.has_photo && <Photo id={r.id} />}
            <input aria-label="Review note" placeholder="Note (optional)" value={notes[r.id] ?? ""}
              onChange={(e) => setNotes({ ...notes, [r.id]: e.target.value })} />
            <div className={styles.row}>
              {r.status !== "accepted" && <button type="button" className={styles.primary} onClick={() => review(r.id, "accepted")}>Accept</button>}
              {r.status !== "rejected" && <button type="button" onClick={() => review(r.id, "rejected")}>Reject</button>}
              {r.status !== "open" && <button type="button" onClick={() => review(r.id, "open")}>Reopen</button>}
            </div>
            {r.log && (
              <ul className={styles.log}>
                {r.log.map((l, i) => <li key={i}>{dateTime(l.at)}: {l.action}{l.note ? ` — ${l.note}` : ""}</li>)}
              </ul>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
