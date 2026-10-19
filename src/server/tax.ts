// Each store's sales tax for a bill: the state and local rates potHole has (tax_rates), split by medical and
// recreational, and whether the store says its prices already include tax. The same rules the search uses
// (src/server/search.ts) for its after-tax prices.
import { pool } from "@/lib/db";

export interface StoreTax {
  all: number;
  medical: number;
  recreational: number;
  /** The store says its prices include tax ("out the door"), or its listing says so. */
  included: boolean;
  /** potHole has any tax rate for the store's state (otherwise the tax is unknown, not zero). */
  known: boolean;
}

export async function storeTaxes(storeIds: number[]): Promise<Map<number, StoreTax>> {
  const out = new Map<number, StoreTax>();
  if (!storeIds.length) return out;
  const { rows: stores } = await pool.query<{ id: number; state: string | null; city: string | null; included: boolean }>(
    `SELECT st.id, st.state, st.city,
            EXISTS (SELECT 1 FROM store_sources ss WHERE ss.store_id = st.id
                     AND (ss.says_out_the_door OR ss.taxes_included_flag)) AS included
       FROM stores st WHERE st.id = ANY($1)`, [storeIds]);
  const states = [...new Set(stores.map((s) => s.state).filter((x): x is string => !!x))];
  const { rows: rates } = await pool.query<{ state: string; city: string; applies_to: string; rate: string }>(
    `SELECT state, city, applies_to, rate FROM tax_rates WHERE state = ANY($1)`, [states]);
  for (const s of stores) {
    const city = (s.city ?? "").toLowerCase();
    const t: StoreTax = { all: 0, medical: 0, recreational: 0, included: s.included, known: false };
    for (const r of rates) {
      if (r.state !== s.state || (r.city && r.city.toLowerCase() !== city)) continue;
      t.known = true;
      const v = Number(r.rate);
      if (r.applies_to === "all") { t.all += v; t.medical += v; t.recreational += v; }
      else if (r.applies_to === "medical") t.medical += v;
      else if (r.applies_to === "recreational") t.recreational += v;
    }
    out.set(s.id, t);
  }
  return out;
}
