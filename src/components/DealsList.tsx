"use client";

// Every deal the stores in the searched area offer (store_deals: Dutchie specials, Weedmaps' deals feed, Jane and Leafly),
// nearest store first. Joseph, 2026-10-17: "a deal that the stores offer per store ... so I can scroll through deals in
// the area to help save some money instead of just raw price".
import { useMemo, useState } from "react";
import type { SearchStore, StoreDeal } from "@/lib/search-types";
import { DEAL_KIND_LABELS, ELIGIBILITY_LABELS, endingSoon, WEEKDAY_NAMES, type DealKind, type Eligibility } from "@/lib/deals";
import { navigateUrl } from "@/lib/place";
import styles from "./App.module.css";

const SOURCE_NAMES: Record<string, string> = { weedmaps: "Weedmaps", dutchie: "Dutchie", jane: "Jane", leafly: "Leafly", website: "Store website" };

function when(d: StoreDeal): string | null {
  const parts: string[] = [];
  if (d.weekdays.length && d.weekdays.length < 7) parts.push(d.weekdays.map((w) => WEEKDAY_NAMES[w]).join(", "));
  if (d.endsAt) {
    const end = new Date(d.endsAt);
    // Weedmaps' feed lists the deals running today, each ending at the end of the day.
    parts.push(end.getTime() - Date.now() > 36 * 3600000
      ? `until ${end.toLocaleDateString(undefined, { month: "short", day: "numeric" })}` : "today");
  }
  return parts.length ? parts.join(" · ") : null;
}

/** The deal's full text: Weedmaps' deal text, or a Dutchie special's description when it's more than a short label. */
const more = (d: StoreDeal): string | null =>
  d.detail ?? (d.discountLabel && d.discountLabel.length > 30 ? d.discountLabel : null);

/** Long deal text folds to its start; a tap shows all of it. */
function Detail({ text }: { text: string }) {
  if (text.length <= 160) return <div className={styles.sub}>{text}</div>;
  return (
    <details className={styles.sub}>
      <summary>{text.slice(0, 140).trimEnd()}… more</summary>
      {text}
    </details>
  );
}

export function DealsList({ stores }: { stores: SearchStore[] }) {
  const [kinds, setKinds] = useState<DealKind[]>([]);
  const [text, setText] = useState("");
  const [noCards, setNoCards] = useState(false);
  const rows = useMemo(() => {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    return stores
      .flatMap((s) => s.deals.map((d) => ({ s, d })))
      .filter(({ d }) => !kinds.length || (d.kind !== null && kinds.includes(d.kind as DealKind)))
      .filter(({ d }) => !noCards || d.eligibility.length === 0)
      .filter(({ d }) => words.every((w) => d.title.toLowerCase().includes(w)))
      .sort((a, b) => (a.s.driveMin ?? a.s.miles * 2) - (b.s.driveMin ?? b.s.miles * 2) || a.s.name.localeCompare(b.s.name));
  }, [stores, kinds, text, noCards]);
  const total = stores.reduce((n, s) => n + s.deals.length, 0);
  const toggle = (k: DealKind) => setKinds((ks) => (ks.includes(k) ? ks.filter((x) => x !== k) : [...ks, k]));

  return (
    <div>
      <div className={styles.row}>
        <input type="search" placeholder="Find a deal: carts, 28g, edibles ..." value={text}
          onChange={(e) => setText(e.target.value)} aria-label="Find a deal" />
      </div>
      <div className={styles.chips}>
        {(Object.keys(DEAL_KIND_LABELS) as DealKind[]).map((k) => (
          <label key={k} className={styles.chip}>
            <input type="checkbox" checked={kinds.includes(k)} onChange={() => toggle(k)} /> {DEAL_KIND_LABELS[k]}
          </label>
        ))}
        <label className={styles.chip}>
          <input type="checkbox" checked={noCards} onChange={(e) => setNoCards(e.target.checked)} /> Open to everyone
        </label>
      </div>
      <p className={styles.sub}>{rows.length} of {total} deals at {stores.filter((s) => s.deals.length).length} stores, nearest first</p>
      {rows.length === 0 ? (
        <p className={styles.hint}>{total ? "No deals match. Clear the filters above." : "The stores in this area list no deals."}</p>
      ) : (
        <table className={styles.results}>
          <thead>
            <tr><th>Store</th><th>Deal</th><th>Kind</th><th>When</th><th>Source</th></tr>
          </thead>
          <tbody>
            {rows.map(({ s, d }, i) => (
              <tr key={`${s.id}:${d.source}:${i}`}>
                <td data-label="Store">
                  {s.name}
                  <div className={styles.sub}>
                    {[s.city, s.driveMin !== null ? `${s.driveMin} min` : `${s.miles.toFixed(1)} mi`].filter(Boolean).join(" · ")}
                    {" · "}<a href={navigateUrl(s.lat, s.lon)} target="_blank" rel="noreferrer">navigate</a>
                  </div>
                </td>
                <td data-label="Deal">
                  {d.title}
                  {more(d) && <Detail text={more(d)!} />}
                  {d.eligibility.length > 0 && (
                    <div className={styles.sale}>For {d.eligibility.map((e) => ELIGIBILITY_LABELS[e as Eligibility]?.toLowerCase() ?? e).join(", ")}</div>
                  )}
                </td>
                <td data-label="Kind">{d.kind ? DEAL_KIND_LABELS[d.kind as DealKind] ?? d.kind : ""}
                  {d.discountLabel && !more(d) && <div className={styles.sub}>{d.discountLabel}</div>}</td>
                <td data-label="When">{when(d) ?? "ongoing"}
                  {endingSoon(d) && <div><span className={styles.badge}>{endingSoon(d)}</span></div>}</td>
                <td data-label="Source">{SOURCE_NAMES[d.source] ?? d.source}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
