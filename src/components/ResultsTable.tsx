"use client";

import { useSyncExternalStore } from "react";
import type { SearchItem, SearchResult, SearchStore } from "@/lib/search-types";
import { addToCart, cartKey, getCart, onCartChange, removeFromCart } from "@/lib/cart";
import { navigateUrl } from "@/lib/place";
import { limitFor, overLimit, type Buyer } from "@/lib/limits";
import { ago, money } from "./ui";
import styles from "./App.module.css";

const SOURCE_NAMES: Record<string, string> = { weedmaps: "Weedmaps", dutchie: "Dutchie", jane: "Jane", leafly: "Leafly", website: "Store website" };

function taxNote(s: SearchStore | undefined, it: SearchItem): string {
  if (!s) return "";
  if (s.sources.some((x) => x.saysOutTheDoor)) return "store says tax included";
  if (s.sources.some((x) => x.taxesIncludedFlag)) return "source says tax included";
  return it.taxRate ? `+${it.taxRate}% tax` : "tax unknown";
}

// Edibles and drinks are sold by the package and dosed in mg: a gram size or a THC percent means nothing on them.
const DOSE_TYPES = new Set(["Edibles", "Drinks"]);

/** The package's THC in mg, from the price and the price per 100 mg (the ingest's whole-package figure). */
function packMg(it: SearchItem): number | null {
  if (!DOSE_TYPES.has(it.productType ?? "") || !it.effPricePer100mgThc || !it.effPrice) return null;
  return Math.round((it.effPrice / it.effPricePer100mgThc) * 100);
}

function thcText(it: SearchItem): string {
  if (it.thc === null) return "";
  if (it.thcUnit === "%") return DOSE_TYPES.has(it.productType ?? "") ? "" : `${it.thc}%`;
  return `${it.thc} ${it.thcUnit ?? ""}`;
}

const days = (iso: string) => Math.max(1, Math.round((Date.now() - Date.parse(iso)) / 86400000));

// Column headers that sort (FEATURES.md: click once for low to high, again for high to low). Best deal starts with the
// best. Notes and the buttons column don't sort.
const COLUMNS: [label: string, sort: string | null][] = [
  ["Store", "store"], ["Distance", "distance"], ["Product", "product"], ["Size", "size"], ["Price", "price"],
  ["$/g", "price_per_g"], ["$/100 mg THC", "price_per_100mg_thc"], ["After tax", "after_tax"], ["THC", "thc"],
  ["vs. nearby", "deal_score"], ["Source", "source"], ["Notes", null], ["", null],
];
const BEST_FIRST = new Set(["deal_score"]);

export default function ResultsTable({ result, grouped, sort, sortDesc, onSort, onProduct, buyer }: {
  result: SearchResult;
  grouped: boolean;
  sort: string;
  sortDesc: boolean;
  /** A header was clicked: that column, low to high, or the other way round when it's already the sort. */
  onSort: (sort: string, desc: boolean) => void;
  onProduct: (it: SearchItem) => void;
  /** "Buying as" on the Search screen; blank goes by the item's own license type. */
  buyer: string;
}) {
  const storeById = new Map(result.stores.map((s) => [s.id, s]));
  const cart = useSyncExternalStore(onCartChange, getCart, getCart);
  const inCart = new Set(cart.map((c) => c.key));
  const toggleCart = (it: SearchItem, s: SearchStore | undefined) => {
    const key = cartKey(it.id, it.tier);
    if (inCart.has(key)) return removeFromCart(key);
    if (!s) return;
    addToCart({
      menuItemId: it.id, tier: it.tier, storeId: it.storeId, storeName: it.storeName, city: it.city, lat: s.lat, lon: s.lon,
      name: it.name, brand: it.brand, size: it.weightG ? `${it.weightG} g` : it.label, price: it.effPrice,
      itemUrl: it.itemUrl, state: s.state, productType: it.productType, weightG: it.weightG,
      thcMg: it.thcUnit === "mg" ? it.thc : null, licenseType: it.licenseType,
      // For the trip's bill.
      originalPrice: it.onSale ? it.originalPrice : null, taxRate: it.taxRate, taxIncluded: it.taxIncluded,
      typicalPrice: it.typicalPricePerG != null && it.weightG ? Math.round(it.typicalPricePerG * it.weightG * 100) / 100 : null,
    });
  };
  return (
    <>
    <p className={styles.sub}>
      <span className={styles.licM}>M</span> medical (blue rows) · <span className={styles.licR}>R</span> recreational
      (green rows)
    </p>
    <table className={styles.results}>
      <thead>
        <tr>
          {COLUMNS.map(([label, key]) => {
            if (!key) return <th key={label || "actions"}>{label}</th>;
            const active = sort === key;
            const up = BEST_FIRST.has(key) ? sortDesc : !sortDesc; // the values run low to high
            return (
              <th key={label} aria-sort={active ? (up ? "ascending" : "descending") : undefined}>
                <button type="button" className={`${styles.sortHead} ${active ? styles.sortOn : ""}`}
                  title={active ? "Click to sort the other way" : `Sort by ${label}`}
                  onClick={() => onSort(key, active ? !sortDesc : false)}>
                  {label}{active ? (up ? " ▲" : " ▼") : ""}
                </button>
              </th>
            );
          })}
        </tr>
      </thead>
      <tbody>
        {result.items.map((it) => {
          const s = storeById.get(it.storeId);
          const src = s?.sources.find((x) => x.source === it.source);
          const notes = [
            ...it.flags, ...it.autoFlags,
            ...(src?.menuStatus === "kept" ? [`last refresh kept back: ${src.menuNote}`] : []),
          ];
          const mg = packMg(it);
          const dose = DOSE_TYPES.has(it.productType ?? "");
          const badges: string[] = [];
          if (it.lowestDays) badges.push(`Lowest in ${it.lowestDays} days`);
          if (it.saleSince) badges.push(`On sale ${days(it.saleSince)} d`);
          if (it.userPrice !== null) badges.push(`User price ${ago(it.userPriceAt)}`);
          if (it.discountPct > 0) badges.push(`−${it.discountPct}% yours`);
          // M or R, and the row's color (Joseph, 2026-10-18): the item's own license, else a store that sells only one.
          const lic = it.licenseType === "medical" || it.licenseType === "recreational" ? it.licenseType
            : s?.licenseType === "medical" || s?.licenseType === "recreational" ? s.licenseType : null;
          // Over the state's purchase limit: still shown, marked (Joseph, 2026-10-17).
          const who: Buyer = buyer === "medical" || (!buyer && it.licenseType === "medical") ? "medical" : "recreational";
          const lim = s ? limitFor(s.state, who) : null;
          const over = lim ? overLimit(lim, it.productType, it.weightG, it.thcUnit === "mg" ? it.thc : null) : null;
          if (over) badges.push(over.charAt(0).toUpperCase() + over.slice(1));
          return (
            <tr key={`${it.id}-${it.tier}`} className={lic === "medical" ? styles.rowMed : lic === "recreational" ? styles.rowRec : ""}>
              <td data-label="Store" className={styles.storeCell}>
                {lic && <span className={lic === "medical" ? styles.licM : styles.licR}
                  title={lic === "medical" ? "Medical price (card holders)" : "Recreational price"}>{lic === "medical" ? "M" : "R"}</span>}{" "}
                <strong>{it.storeName}</strong>
                <div className={styles.sub}>{it.city}</div>
                {s && <div className={s.openNow ? styles.open : styles.sub} title={s.week.join("\n")}>
                  {s.status}{s.licenseType ? ` · ${s.licenseType}` : ""}</div>}
                {/* The store's own notes (other names it's listed under and so on), once here, not in every row's Notes. */}
                {s?.flags?.length ? <div className={styles.sub} title={s.flags.join("\n")}>store notes ({s.flags.length})</div> : null}
              </td>
              <td data-label="Distance">{it.miles} mi{it.driveMin !== null && <div className={styles.sub}>{Math.round(it.driveMin)} min drive</div>}
                {s && <div><a className={styles.sub} href={navigateUrl(s.lat, s.lon)} target="_blank" rel="noreferrer">navigate</a></div>}</td>
              <td data-label="Product">
                <button type="button" className={styles.linkBtn} onClick={() => onProduct(it)} title="Every store's price for this product">
                  {it.name}
                </button>
                {it.brand && <div className={styles.sub}>{it.brand}</div>}
                <div className={styles.sub}>
                  {[it.productType, it.form ?? it.subtype, it.strainType, it.infused ? "infused" : null, it.licenseType].filter(Boolean).join(" · ")}
                </div>
                {it.dealTitle && <div className={styles.sale}>{it.dealTitle}</div>}
                {badges.map((b) => <span key={b} className={styles.badge}>{b}</span>)}
                {grouped && it.groupStores > 1 && (
                  <button type="button" className={styles.more} onClick={() => onProduct(it)}>
                    +{it.groupStores - 1} more store{it.groupStores > 2 ? "s" : ""} ({money(it.groupMin)}–{money(it.groupMax)})
                  </button>
                )}
              </td>
              <td data-label="Size" className={styles.nowrap}>{it.weightG && !dose ? `${it.weightG} g` : it.label}
                {mg !== null && <div className={styles.sub}>{mg} mg THC</div>}
                {/* Dutchie's count: shown when it's running low. */}
                {it.stock != null && it.stock <= 10 && <div className={styles.sale}>{it.stock === 0 ? "sold out" : `${it.stock} left`}</div>}</td>
              <td data-label="Price">
                <b>{money(it.effPrice)}</b>
                {it.effPrice !== it.price && <div className={styles.sub}>menu {money(it.price)}</div>}
                {it.onSale && <div className={styles.sale}>was {money(it.originalPrice)}</div>}
              </td>
              <td data-label="$/g">{money(it.effPricePerG)}
                {it.typicalPricePerG !== null && it.effPricePerG !== null && <div className={styles.sub} title="Median price per gram for this type and size at the stores in the area">typical {money(it.typicalPricePerG)}</div>}</td>
              <td data-label="$/100 mg THC">{money(it.effPricePer100mgThc)}
                {it.typicalPricePer100mg !== null && it.effPricePer100mgThc !== null && it.effPricePerG === null && <div className={styles.sub}>typical {money(it.typicalPricePer100mg)}</div>}</td>
              <td data-label="After tax">{money(it.afterTax)}<div className={styles.sub}>{taxNote(s, it)}</div></td>
              <td data-label="THC">{thcText(it)}
                {dose && mg !== null && it.thcUnit === "mg" && it.thc !== null && mg > it.thc && <div className={styles.sub}>each piece</div>}
                {it.thca !== null && <div className={styles.sub}>THCa {it.thca}%</div>}</td>
              {/* How the price compares with the same type and size nearby, no score number (Joseph, 2026-10-17). */}
              <td data-label="vs. nearby" title={it.dealReasons.join("\n")}>
                {it.dealReasons[0]}
              </td>
              <td data-label="Source">{SOURCE_NAMES[it.source] ?? it.source}
                <div className={styles.sub}>{ago(it.fetchedAt)}</div>
                <div className={it.confidence >= 70 ? styles.sub : styles.flags} title={it.confidenceNotes.join("\n") || "No problems found"}>
                  trust {it.confidence}%</div>
                {it.itemUrl && <a className={styles.sub} href={it.itemUrl} target="_blank" rel="noreferrer">check it</a>}</td>
              <td data-label="Notes" className={`${styles.flags} ${styles.notesCell}`}>{notes.join("; ")}{it.openReports ? ` (${it.openReports} open report${it.openReports > 1 ? "s" : ""})` : ""}</td>
              <td>
                <button type="button" className={`${styles.smallBtn} ${styles.nowrap}${inCart.has(cartKey(it.id, it.tier)) ? ` ${styles.on}` : ""}`}
                  onClick={() => toggleCart(it, s)}>
                  {inCart.has(cartKey(it.id, it.tier)) ? "In cart ✓" : "Add to trip"}
                </button>{" "}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
    </>
  );
}
