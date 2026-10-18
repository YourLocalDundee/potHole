// Saved-search alerts (checked after every refresh) and the daily / weekly digest.
import { pool } from "@/lib/db";
import type { SearchItem } from "@/lib/search-types";
import { search, SearchBody } from "./search";

export const ALERT_KINDS = ["new_low", "drop", "new_match", "follow_cheapest"] as const;
export type AlertKind = (typeof ALERT_KINDS)[number];

interface Saved {
  id: number;
  name: string;
  query: unknown;
  alert: AlertKind | null;
  drop_pct: string | null;
  last_best: string | null;
  last_best_label: string | null;
  seen_keys: string[];
}

const money = (n: number) => `$${n.toFixed(2)}`;
/** The number an alert follows: price per gram when the item has one, else the price. */
const value = (i: SearchItem) => i.effPricePerG ?? i.effPrice;
const unit = (i: SearchItem) => (i.effPricePerG !== null ? "/g" : "");
const describe = (i: SearchItem) =>
  `${i.name}${i.weightG ? ` (${i.weightG} g)` : ""} at ${i.storeName}${i.city ? `, ${i.city}` : ""}: ` +
  `${money(i.effPrice)}${i.effPricePerG !== null ? ` (${money(i.effPricePerG)}/g)` : ""}`;

async function addAlert(savedId: number, kind: string, title: string, body: string, data: unknown) {
  await pool.query(
    `INSERT INTO alerts (saved_search_id, kind, title, body, data) VALUES ($1, $2, $3, $4, $5)`,
    [savedId, kind, title, body, JSON.stringify(data)],
  );
}

/** Runs every saved search that has an alert and records new alerts. Returns how many were raised. */
export async function checkAlerts(): Promise<number> {
  const { rows } = await pool.query<Saved>(`SELECT * FROM saved_searches WHERE alert IS NOT NULL ORDER BY id`);
  let raised = 0;
  for (const s of rows) {
    const parsed = SearchBody.safeParse(s.query);
    if (!parsed.success) continue;
    const sort = s.alert === "new_match" ? "distance" : "price_per_g";
    let items: SearchItem[];
    try {
      items = (await search({ ...parsed.data, sort, limit: 200, group: false })).items;
    } catch {
      continue; // routing server down, area no longer valid, ...
    }
    const best = [...items].sort((a, b) => value(a) - value(b))[0];
    const last = s.last_best === null ? null : Number(s.last_best);
    let newBest = last;
    let newLabel = s.last_best_label;
    let seen = s.seen_keys;

    if (s.alert === "new_low" && best) {
      if (last !== null && value(best) < last - 0.005) {
        await addAlert(s.id, "new_low", `New low for "${s.name}": ${money(value(best))}${unit(best)}`,
          `${describe(best)}. The lowest before was ${money(last)}${unit(best)}.`, { itemId: best.id, tier: best.tier });
        raised++;
      }
      if (last === null || value(best) < last) newBest = value(best);
    } else if (s.alert === "drop" && best) {
      const pct = Number(s.drop_pct ?? 10);
      if (last !== null && value(best) <= last * (1 - pct / 100)) {
        await addAlert(s.id, "drop", `"${s.name}" dropped ${Math.round((1 - value(best) / last) * 100)}%`,
          `${describe(best)}. It was ${money(last)}${unit(best)}.`, { itemId: best.id, tier: best.tier });
        raised++;
      }
      newBest = value(best);
    } else if (s.alert === "new_match") {
      const keys = items.map((i) => `${i.source}:${i.id}`);
      if (seen.length) {
        const known = new Set(seen);
        const fresh = items.filter((i) => !known.has(`${i.source}:${i.id}`));
        const uniq = [...new Map(fresh.map((i) => [i.id, i])).values()];
        if (uniq.length) {
          await addAlert(s.id, "new_match", `${uniq.length} new for "${s.name}"`,
            uniq.slice(0, 5).map(describe).join("\n") + (uniq.length > 5 ? `\n…and ${uniq.length - 5} more` : ""),
            { itemIds: uniq.map((i) => i.id) });
          raised++;
        }
      }
      seen = [...new Set([...keys, ...seen])].slice(0, 5000);
    } else if (s.alert === "follow_cheapest" && best) {
      const label = best.storeName;
      if (s.last_best_label && s.last_best_label !== label) {
        await addAlert(s.id, "follow_cheapest", `Cheapest for "${s.name}" is now ${label}`,
          `${describe(best)}. Before it was ${s.last_best_label}${last !== null ? ` at ${money(last)}${unit(best)}` : ""}.`,
          { storeId: best.storeId, itemId: best.id });
        raised++;
      }
      newBest = value(best);
      newLabel = label;
    }
    await pool.query(
      `UPDATE saved_searches SET last_best = $2, last_best_label = $3, seen_keys = $4, checked_at = now() WHERE id = $1`,
      [s.id, newBest, newLabel, seen],
    );
  }
  return raised;
}

export interface DigestSection {
  savedSearchId: number;
  name: string;
  topDeals: SearchItem[];
  alerts: { title: string; body: string | null; createdAt: string }[];
}

/** The digest for saved searches marked daily or weekly: their best deals now and the alerts in the period. */
export async function buildDigest(
  period: "daily" | "weekly", onlyMarked = true, profile: string | null = null,
): Promise<DigestSection[]> {
  const { rows } = await pool.query<{ id: number; name: string; query: unknown }>(
    `SELECT id, name, query FROM saved_searches
      WHERE ${onlyMarked ? "digest = $1" : "$1::text IS NOT NULL"} AND profile_id IS NOT DISTINCT FROM $2 ORDER BY id`,
    [period, profile],
  );
  const since = period === "daily" ? "1 day" : "7 days";
  const out: DigestSection[] = [];
  for (const s of rows) {
    const parsed = SearchBody.safeParse(s.query);
    if (!parsed.success) continue;
    let top: SearchItem[] = [];
    try {
      top = (await search({ ...parsed.data, sort: "deal_score", limit: 5, group: true })).items;
    } catch {
      top = [];
    }
    const a = await pool.query<{ title: string; body: string | null; created_at: string }>(
      `SELECT title, body, created_at FROM alerts WHERE saved_search_id = $1 AND created_at > now() - $2::interval
        ORDER BY created_at DESC`,
      [s.id, since],
    );
    out.push({
      savedSearchId: s.id, name: s.name, topDeals: top,
      alerts: a.rows.map((x) => ({ title: x.title, body: x.body, createdAt: x.created_at })),
    });
  }
  return out;
}

export function digestText(period: "daily" | "weekly", sections: DigestSection[]): string {
  const lines = [`potHole ${period} digest`];
  for (const s of sections) {
    lines.push("", `${s.name}`);
    for (const a of s.alerts) lines.push(`• ${a.title}`);
    if (s.topDeals.length) lines.push("Best deals now:");
    for (const i of s.topDeals) lines.push(`  - ${describe(i)}${i.dealReasons.length ? ` (${i.dealReasons.slice(0, 2).join(", ")})` : ""}`);
    if (!s.alerts.length && !s.topDeals.length) lines.push("Nothing new.");
  }
  return lines.join("\n");
}
