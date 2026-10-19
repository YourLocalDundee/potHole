"use client";

import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { api } from "@/lib/api";
import { addToCart, cartKey, getCart, onCartChange, removeFromCart } from "@/lib/cart";
import { navigateUrl } from "@/lib/place";
import { ago, Modal, money, PriceChart, type HistoryPoint } from "./ui";
import styles from "./App.module.css";

interface Offer {
  id: number; name: string; brand: string | null; item_url: string | null; image_url: string | null; fetched_at: string;
  store_id: number; store_name: string; city: string | null; lat: number; lon: number; tier: number; price: number;
  original_price: number | null; on_sale: boolean | null; weight_g: number | null; label: string | null;
  price_per_g: number | null; price_per_100mg_thc: number | null; problems: number; matched_by: string;
}

interface Product {
  item: {
    id: number; name: string; brand: string | null; product_type: string; subtype: string | null; form: string | null;
    strain_type: string | null; thc: number | null; thc_unit: string | null; item_url: string | null; image_url: string | null;
    name_parts: { brand: string | null; product: string; category: string | null; weightG: number | null; confidence: string } | null;
    pkey: string; product_key: string; store_name: string; city: string | null; first_seen_at: string; removed_at: string | null;
    terpenes: { name: string; value: number | null; unit: string | null }[] | null;
  };
  offers: Offer[];
  stores: number;
  similar: { key: string; name: string; brand: string | null; score: number; reason: "similar name" | "same photo"; items: number }[];
  history: (HistoryPoint & { tier: number; weight_g: number | null })[];
}

const miles = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) => {
  const r = Math.PI / 180;
  const h = Math.sin(((b.lat - a.lat) * r) / 2) ** 2 +
    Math.cos(a.lat * r) * Math.cos(b.lat * r) * Math.sin(((b.lon - a.lon) * r) / 2) ** 2;
  return 7917.5 * Math.asin(Math.sqrt(h));
};

const toCart = (o: Offer) => addToCart({
  menuItemId: o.id, tier: o.tier, storeId: o.store_id, storeName: o.store_name, city: o.city, lat: o.lat, lon: o.lon,
  name: o.name, brand: o.brand, size: o.weight_g ? `${o.weight_g} g` : o.label, price: o.price, itemUrl: o.item_url,
  originalPrice: o.on_sale ? o.original_price : null,
});

/**
 * Product page: every store's price for this product, its price history, and look-alikes to merge. Any store's
 * price can go in the trip cart, or potHole picks the cheapest or closest store for the size (`from` is where
 * "closest" measures from: the trip start or the search area).
 */
export default function ProductPanel({ id, tier, from, onClose }: {
  id: number; tier: number; from: { lat: number; lon: number } | null; onClose: () => void;
}) {
  const [p, setP] = useState<Product | null>(null);
  const cart = useSyncExternalStore(onCartChange, getCart, getCart);
  const inCart = new Set(cart.map((c) => c.key));
  const [picked, setPicked] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [merged, setMerged] = useState<string | null>(null);

  const load = useCallback(() => {
    api<Product>(`/api/product/${id}`).then(setP).catch((e) => setError((e as Error).message));
  }, [id]);
  useEffect(load, [load]);

  async function merge(fromKey: string) {
    if (!p) return;
    try {
      await api("/api/products", { method: "POST", body: { fromKey, toKey: p.item.pkey } });
      setMerged(fromKey);
      load();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  const sizes = p ? [...new Set(p.offers.map((o) => o.weight_g ?? -1))] : [];
  // The size that was opened, for "potHole picks the store".
  const opened = p?.offers.find((o) => o.id === id && o.tier === tier);
  const sameSize = p && opened ? p.offers.filter((o) => (o.weight_g ?? -1) === (opened.weight_g ?? -1)) : [];

  function pick(how: "cheapest" | "closest") {
    if (!sameSize.length) return;
    const best = how === "cheapest" || !from
      ? [...sameSize].sort((a, b) => a.price - b.price)[0]
      : [...sameSize].sort((a, b) => miles(from, a) - miles(from, b))[0];
    toCart(best);
    setPicked(`Added ${best.name} at ${best.store_name} (${money(best.price)}${how === "closest" && from ? `, ${miles(from, best).toFixed(1)} mi` : ""}).`);
  }
  const tiers = p ? [...new Set(p.history.map((h) => h.tier))] : [];
  const [chartTier, setChartTier] = useState(tier);

  return (
    <Modal title={p ? p.item.name : "Product"} onClose={onClose} wide>
      {error && <p className={styles.error}>{error}</p>}
      {!p && !error && <p className={styles.hint}>Loading…</p>}
      {p && (
        <>
          <div className={styles.productHead}>
            {p.item.image_url && <img src={p.item.image_url} alt="" className={styles.productImg} />}
            <div>
              <div>{[p.item.brand, p.item.product_type, p.item.form ?? p.item.subtype, p.item.strain_type].filter(Boolean).join(" · ")}</div>
              {p.item.thc !== null && <div className={styles.hint}>THC {p.item.thc}{p.item.thc_unit === "%" ? "%" : ` ${p.item.thc_unit}`}</div>}
              {p.item.name_parts && (
                <div className={styles.hint}>
                  Read from the name: {[p.item.name_parts.brand, p.item.name_parts.product, p.item.name_parts.category,
                    p.item.name_parts.weightG ? `${p.item.name_parts.weightG} g` : null].filter(Boolean).join(" / ")}
                  {" "}({p.item.name_parts.confidence} confidence)
                </div>
              )}
              {p.item.terpenes?.length ? <div className={styles.hint}>Terpenes: {p.item.terpenes.map((t) => t.name).join(", ")}</div> : null}
              <div className={styles.hint}>
                {p.stores === 1 ? "1 store carries it" : `${p.stores} stores carry it`} · first seen {ago(p.item.first_seen_at)}
                {p.item.removed_at ? ` · dropped off this menu ${ago(p.item.removed_at)}` : ""}
              </div>
            </div>
          </div>

          <h3>Price history at {p.item.store_name}</h3>
          {tiers.length > 1 && (
            <div className={styles.row}>
              {tiers.map((t) => {
                const w = p.history.find((h) => h.tier === t)?.weight_g;
                return (
                  <button key={t} type="button" className={t === chartTier ? styles.on : ""} onClick={() => setChartTier(t)}>
                    {w ? `${w} g` : `size ${t}`}
                  </button>
                );
              })}
            </div>
          )}
          <PriceChart points={p.history.filter((h) => h.tier === chartTier)} />

          <h3>Every store&apos;s price</h3>
          {sameSize.length > 1 && (
            <div className={styles.row}>
              <span className={styles.hint}>
                Add {opened?.weight_g ? `${opened.weight_g} g` : "this size"} to the trip and let potHole pick the store:
              </span>
              <button type="button" onClick={() => pick("cheapest")}>Add the cheapest</button>
              <button type="button" onClick={() => pick("closest")} disabled={!from}
                title={from ? "" : "Set a trip start or search an area first"}>Add the closest</button>
            </div>
          )}
          {picked && <p className={styles.notice} onClick={() => setPicked(null)}>{picked}</p>}
          {sizes.map((w) => (
            <div key={w}>
              <div className={styles.sizeHead}>{w === -1 ? "Size unknown" : `${w} g`}</div>
              <table className={styles.table}>
                <tbody>
                  {p.offers.filter((o) => (o.weight_g ?? -1) === w).map((o) => (
                    <tr key={`${o.id}-${o.tier}`} className={o.id === id ? styles.current : ""}>
                      <td>{o.store_name}<div className={styles.sub}>{o.city} · <a href={navigateUrl(o.lat, o.lon)} target="_blank" rel="noreferrer">navigate</a></div></td>
                      <td><b>{money(o.price)}</b>{o.on_sale && <div className={styles.sale}>was {money(o.original_price)}</div>}</td>
                      <td>{o.price_per_g !== null ? `${money(o.price_per_g)}/g` : o.price_per_100mg_thc !== null ? `${money(o.price_per_100mg_thc)}/100mg` : ""}</td>
                      <td className={styles.sub}>{o.item_url ? <a href={o.item_url} target="_blank" rel="noreferrer">{o.name}</a> : o.name}
                        <div>{o.matched_by} · {ago(o.fetched_at)}{o.problems ? ` · ${o.problems} data problem(s)` : ""}</div></td>
                      <td>
                        {inCart.has(cartKey(o.id, o.tier))
                          ? <button type="button" className={`${styles.smallBtn} ${styles.on}`} onClick={() => removeFromCart(cartKey(o.id, o.tier))}>In cart ✓</button>
                          : <button type="button" className={styles.smallBtn} onClick={() => toCart(o)}>Add to trip</button>}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ))}

          {p.similar.length > 0 && (
            <>
              <h3>Might be the same product</h3>
              <p className={styles.hint}>Merge one into this product so its prices are compared together.</p>
              <ul className={styles.plainList}>
                {p.similar.map((s) => (
                  <li key={s.key}>
                    {s.name}{s.brand ? ` · ${s.brand}` : ""} <span className={styles.hint}>({s.items} items, {s.reason === "same photo" ? "same photo" : `${Math.round(s.score * 100)}% alike`})</span>{" "}
                    {merged === s.key ? <em>merged</em> : <button type="button" onClick={() => merge(s.key)}>Merge</button>}
                  </li>
                ))}
              </ul>
            </>
          )}
          {p.item.item_url && <p><a href={p.item.item_url} target="_blank" rel="noreferrer">Check it on the store&apos;s menu</a></p>}
          <p className={styles.hint}>Product key: <code>{p.item.pkey}</code>{p.item.pkey !== p.item.product_key ? ` (merged from ${p.item.product_key})` : ""}</p>
        </>
      )}
    </Modal>
  );
}
