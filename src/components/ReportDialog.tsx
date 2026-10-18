"use client";

import { useState } from "react";
import { api } from "@/lib/api";
import type { SearchItem } from "@/lib/search-types";
import { Modal, money } from "./ui";
import styles from "./App.module.css";

const KINDS: [string, string][] = [
  ["user_price", "I saw a different price"],
  ["wrong_price", "The price is wrong"],
  ["wrong_size", "The size is wrong"],
  ["not_in_stock", "It's not in stock"],
  ["other", "Something else"],
];

/** "Report this price", or enter the price you saw (with an optional shelf or receipt photo). */
export default function ReportDialog({ item, onClose, onDone }: {
  item: SearchItem; onClose: () => void; onDone: (msg: string) => void;
}) {
  const [kind, setKind] = useState("user_price");
  const [price, setPrice] = useState("");
  const [note, setNote] = useState("");
  const [photo, setPhoto] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function send() {
    setBusy(true);
    setError(null);
    try {
      const form = new FormData();
      form.set("menuItemId", String(item.id));
      form.set("tier", String(item.tier));
      form.set("kind", kind);
      if (price) form.set("reportedPrice", price);
      if (note) form.set("note", note);
      if (photo) form.set("photo", photo);
      await api("/api/reports", { method: "POST", form });
      onDone(kind === "user_price"
        ? "Thanks. Your price is used for this item until the menu price changes (up to 14 days)."
        : "Thanks. The report is in the review queue.");
      onClose();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal title="Report this price" onClose={onClose}>
      <p><strong>{item.name}</strong>{item.weightG ? ` · ${item.weightG} g` : item.label ? ` · ${item.label}` : ""}<br />
        <span className={styles.hint}>{item.storeName} · menu says {money(item.price)}</span></p>
      <div className={styles.form}>
        <label>What&apos;s wrong
          <select value={kind} onChange={(e) => setKind(e.target.value)}>
            {KINDS.map(([k, l]) => <option key={k} value={k}>{l}</option>)}
          </select>
        </label>
        {(kind === "user_price" || kind === "wrong_price") && (
          <label>Price you saw ($)
            <input type="number" min={0} step="0.01" inputMode="decimal" value={price} onChange={(e) => setPrice(e.target.value)} />
          </label>
        )}
        <label>Note (optional)
          <textarea rows={2} value={note} onChange={(e) => setNote(e.target.value)} maxLength={1000} />
        </label>
        <label>Shelf or receipt photo (optional)
          <input type="file" accept="image/*" capture="environment" onChange={(e) => setPhoto(e.target.files?.[0] ?? null)} />
        </label>
        {error && <p className={styles.error}>{error}</p>}
        <div className={styles.row}>
          <button type="button" className={styles.primary} onClick={send} disabled={busy}>{busy ? "Sending…" : "Send"}</button>
          <button type="button" onClick={onClose}>Cancel</button>
        </div>
      </div>
    </Modal>
  );
}
