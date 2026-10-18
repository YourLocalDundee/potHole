// Settings shared by every screen, and the tax rates used for "after tax" prices.
import { z } from "zod";
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { getSettings, setSettings } from "@/server/settings";

export async function GET() {
  await connection();
  const s = await getSettings();
  const tax = await pool.query(
    `SELECT state, city, layer, applies_to, rate::float8, note FROM tax_rates ORDER BY state, city, layer, applies_to`);
  return Response.json({
    settings: s,
    taxRates: tax.rows,
  });
}

const TaxRate = z.object({
  state: z.string().length(2).transform((s) => s.toUpperCase()),
  city: z.string().max(80).default(""),
  layer: z.enum(["state_sales", "cannabis_excise", "county_sales", "city_sales"]),
  appliesTo: z.enum(["all", "medical", "recreational"]).default("all"),
  rate: z.number().min(0).max(50),
  note: z.string().max(200).optional(),
});

const Put = z.object({
  settings: z.object({
    scheduleEnabled: z.boolean().optional(),
    spreadMinutes: z.number().min(0).max(24 * 60).optional(),
    coreStates: z.array(z.string().length(2).transform((s) => s.toUpperCase())).max(60).optional(),
  }).optional(),
  /** Replaces the whole tax table when given. */
  taxRates: z.array(TaxRate).max(500).optional(),
});

export async function PUT(req: Request) {
  const parsed = Put.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const b = parsed.data;
  if (b.settings) await setSettings(b.settings);
  if (b.taxRates) {
    const db = await pool.connect();
    try {
      await db.query("BEGIN");
      await db.query(`DELETE FROM tax_rates`);
      for (const t of b.taxRates) {
        await db.query(
          `INSERT INTO tax_rates (state, city, layer, applies_to, rate, note) VALUES ($1, $2, $3, $4, $5, $6)
           ON CONFLICT (state, city, layer, applies_to) DO UPDATE SET rate = EXCLUDED.rate, note = EXCLUDED.note`,
          [t.state, t.city.trim(), t.layer, t.appliesTo, t.rate, t.note ?? null],
        );
      }
      await db.query("COMMIT");
    } catch (e) {
      await db.query("ROLLBACK");
      throw e;
    } finally {
      db.release();
    }
  }
  return Response.json({ ok: true });
}
