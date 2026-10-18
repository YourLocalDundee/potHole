"use client";

import { useCallback, useEffect, useState } from "react";
import { api } from "@/lib/api";
import { dateTime } from "../ui";
import styles from "../App.module.css";

interface Key {
  key: string; product_type: string; example: string; brand: string | null; items: number; stores: number;
  merged_from: string[] | null; image_url: string | null;
}

/** Merge two products that are the same, so their prices are compared together. */
export default function ProductsView() {
  const [q, setQ] = useState("");
  const [keys, setKeys] = useState<Key[]>([]);
  const [merges, setMerges] = useState<{ from_key: string; to_key: string; merged_at: string }[]>([]);
  const [pick, setPick] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback((text: string) => {
    api<{ keys: Key[]; merges: typeof merges }>(`/api/products?q=${encodeURIComponent(text)}`)
      .then((r) => { setKeys(r.keys); setMerges(r.merges); }).catch((e) => setError((e as Error).message));
  }, []);
  useEffect(() => {
    const t = setTimeout(() => load(q), 300);
    return () => clearTimeout(t);
  }, [q, load]);

  async function merge(fromKey: string, toKey: string) {
    try {
      await api("/api/products", { body: { fromKey, toKey } });
      setPick([]);
      load(q);
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function undo(fromKey: string) {
    await api(`/api/products?fromKey=${encodeURIComponent(fromKey)}`, { method: "DELETE" }).catch((e) => setError((e as Error).message));
    load(q);
  }

  const [a, b] = pick.map((k) => keys.find((x) => x.key === k)!).filter(Boolean);
  return (
    <div className={styles.view}>
      <h2>Products</h2>
      <p className={styles.hint}>
        Each product gets a key from its brand, name words and type. When two keys are really the same product
        (&quot;GLP Miss X Eighth&quot; and &quot;G.L.P. Miss X 1/8&quot;), pick both and merge them.
      </p>
      <input aria-label="Find products" placeholder="Find by name or brand" value={q} onChange={(e) => setQ(e.target.value)} />
      {error && <p className={styles.error}>{error}</p>}
      {a && b && (
        <div className={styles.card}>
          <p>Merge <b>{a.example}</b> ({a.stores} stores) and <b>{b.example}</b> ({b.stores} stores)?</p>
          <div className={styles.row}>
            <button type="button" className={styles.primary} onClick={() => merge(a.key, b.key)}>Keep the second one&apos;s key</button>
            <button type="button" onClick={() => merge(b.key, a.key)}>Keep the first one&apos;s key</button>
            <button type="button" onClick={() => setPick([])}>Cancel</button>
          </div>
        </div>
      )}
      <div className={styles.scrollX}>
        <table className={styles.table}>
          <thead><tr><th></th><th>Example name</th><th>Type</th><th>Stores</th><th>Items</th><th>Key</th></tr></thead>
          <tbody>
            {keys.map((k) => (
              <tr key={k.key} className={pick.includes(k.key) ? styles.current : ""}>
                <td><input type="checkbox" checked={pick.includes(k.key)} aria-label={`Pick ${k.example}`}
                  onChange={() => setPick(pick.includes(k.key) ? pick.filter((x) => x !== k.key) : [...pick, k.key].slice(-2))} /></td>
                <td>{k.example}{k.brand ? <div className={styles.sub}>{k.brand}</div> : null}
                  {k.merged_from?.length ? <div className={styles.sub}>merged from {k.merged_from.length}</div> : null}</td>
                <td>{k.product_type}</td><td>{k.stores}</td><td>{k.items}</td>
                <td className={styles.sub}><code>{k.key}</code></td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {q.length >= 2 && !keys.length && <p className={styles.hint}>No products match.</p>}

      <h3>Merged</h3>
      {!merges.length && <p className={styles.hint}>Nothing merged yet.</p>}
      <ul className={styles.plainList}>
        {merges.map((m) => (
          <li key={m.from_key}><code>{m.from_key}</code> → <code>{m.to_key}</code> <span className={styles.hint}>{dateTime(m.merged_at)}</span>{" "}
            <button type="button" onClick={() => undo(m.from_key)}>Undo</button></li>
        ))}
      </ul>
    </div>
  );
}
