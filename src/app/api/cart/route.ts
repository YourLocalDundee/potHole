// The profile's trip cart, shared by every device that uses the profile's code. GET returns it; PUT replaces
// it when the device's copy is newer (the newest change wins).
import { z } from "zod";
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { profileOf } from "@/server/profile";

const Item = z.object({
  key: z.string().max(40), menuItemId: z.number().int(), tier: z.number().int(), storeId: z.number().int(),
  storeName: z.string().max(200), city: z.string().max(100).nullable(), lat: z.number(), lon: z.number(),
  name: z.string().max(300), brand: z.string().max(200).nullable(), size: z.string().max(60).nullable(),
  price: z.number(), itemUrl: z.string().max(1000).nullable(), addedAt: z.string().max(40),
  bought: z.boolean().optional(),
  // For the state's purchase limits (src/lib/limits.ts).
  state: z.string().max(2).nullable().optional(), productType: z.string().max(40).nullable().optional(),
  weightG: z.number().nullable().optional(), thcMg: z.number().nullable().optional(),
  licenseType: z.string().max(20).nullable().optional(),
  originalPrice: z.number().nullable().optional(), taxRate: z.number().nullable().optional(),
  taxIncluded: z.boolean().optional(), typicalPrice: z.number().nullable().optional(),
});
const Body = z.object({
  items: z.array(Item).max(100),
  // The receipt total at each store on the trip (the trip's bill), by store id.
  paid: z.record(z.string(), z.number().min(0)).optional(),
  updatedAt: z.string().datetime({ offset: true }),
});

export async function GET(req: Request) {
  await connection();
  const profile = profileOf(req);
  if (!profile) return Response.json({ items: [], paid: {}, updatedAt: null });
  const { rows } = await pool.query<{ items: unknown[]; paid: unknown; updated_at: string }>(
    `SELECT items, paid, updated_at FROM carts WHERE profile_id = $1`, [profile]);
  return Response.json({ items: rows[0]?.items ?? [], paid: rows[0]?.paid ?? {}, updatedAt: rows[0]?.updated_at ?? null });
}

export async function PUT(req: Request) {
  const profile = profileOf(req);
  if (!profile) return Response.json({ error: "No profile" }, { status: 400 });
  const parsed = Body.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const { items, paid, updatedAt } = parsed.data;
  // Only a newer copy replaces what's saved.
  const { rows } = await pool.query<{ items: unknown[]; paid: unknown; updated_at: string }>(
    `INSERT INTO carts (profile_id, items, paid, updated_at) VALUES ($1, $2, $3, $4)
     ON CONFLICT (profile_id) DO UPDATE SET items = EXCLUDED.items, paid = EXCLUDED.paid, updated_at = EXCLUDED.updated_at
       WHERE carts.updated_at < EXCLUDED.updated_at
     RETURNING items, paid, updated_at`,
    [profile, JSON.stringify(items), JSON.stringify(paid ?? {}), updatedAt]);
  if (rows[0]) return Response.json({ items: rows[0].items, paid: rows[0].paid ?? {}, updatedAt: rows[0].updated_at });
  const cur = await pool.query<{ items: unknown[]; paid: unknown; updated_at: string }>(
    `SELECT items, paid, updated_at FROM carts WHERE profile_id = $1`, [profile]);
  return Response.json({ items: cur.rows[0]?.items ?? [], paid: cur.rows[0]?.paid ?? {}, updatedAt: cur.rows[0]?.updated_at ?? null });
}
