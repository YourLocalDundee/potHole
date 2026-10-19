// The trip's bill and trip history (PLAN-BILLS.md; Joseph, 2026-10-18), per profile like the cart.
// GET ?rates=1,2,3: each store's tax for the bill (src/server/tax.ts). GET: the profile's finished trips, newest first.
// POST {bill, items}: finishes a trip, saving its bill.
import { z } from "zod";
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { profileOf } from "@/server/profile";
import { storeTaxes } from "@/server/tax";

export async function GET(req: Request) {
  await connection();
  const rates = new URL(req.url).searchParams.get("rates");
  if (rates !== null) {
    const ids = rates.split(",").map(Number).filter((n) => Number.isInteger(n) && n > 0).slice(0, 50);
    return Response.json({ rates: Object.fromEntries(await storeTaxes(ids)) });
  }
  const profile = profileOf(req);
  if (!profile) return Response.json({ trips: [] });
  const { rows } = await pool.query(
    `SELECT t.id, t.finished_at, t.bill, t.items, t.total::float8, t.paid::float8, t.saved::float8, t.photo_key,
            COALESCE((SELECT array_agg(p.store_id) FROM trip_photos p WHERE p.trip_id = t.id), '{}') AS photo_stores
       FROM trips t WHERE t.profile_id = $1 ORDER BY t.finished_at DESC LIMIT 200`, [profile]);
  return Response.json({ trips: rows });
}

const Finish = z.object({
  bill: z.object({
    stores: z.array(z.object({ storeId: z.number().int(), storeName: z.string().max(200) }).passthrough()).min(1).max(30),
    total: z.number(), paid: z.number().nullable(), saleSavings: z.number(), typicalSavings: z.number(),
  }).passthrough(),
  items: z.array(z.object({ name: z.string().max(300), storeId: z.number().int(), price: z.number() }).passthrough()).max(100),
});

export async function POST(req: Request) {
  const profile = profileOf(req);
  if (!profile) return Response.json({ error: "No profile" }, { status: 400 });
  const parsed = Finish.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const { bill, items } = parsed.data;
  // Savings: what sales took off plus how far under the typical prices nearby the trip was.
  const saved = Math.round((bill.saleSavings + Math.max(0, bill.typicalSavings)) * 100) / 100;
  const { rows } = await pool.query<{ id: number }>(
    `INSERT INTO trips (profile_id, bill, items, total, paid, saved, photo_key) VALUES ($1, $2, $3, $4, $5, $6, $7)
     RETURNING id`,
    [profile, JSON.stringify(bill), JSON.stringify(items), bill.total, bill.paid, saved, Array.from(crypto.getRandomValues(new Uint8Array(12)), (x) => x.toString(16).padStart(2, "0")).join("")]);
  return Response.json({ id: rows[0].id });
}
