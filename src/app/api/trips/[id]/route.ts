// One finished trip: DELETE removes it from the profile's history. PATCH {paid: {storeId: amount}} fills in receipt
// totals after the trip.
import { z } from "zod";
import { pool } from "@/lib/db";
import { profileOf } from "@/server/profile";

export async function DELETE(req: Request, ctx: { params: Promise<{ id: string }> }) {
  const profile = profileOf(req);
  const id = Number((await ctx.params).id);
  await pool.query(`DELETE FROM trips WHERE id = $1 AND profile_id = $2`, [id, profile]);
  return Response.json({ ok: true });
}

const Paid = z.object({ paid: z.record(z.string(), z.number().min(0).nullable()) });

export async function PATCH(req: Request, ctx: { params: Promise<{ id: string }> }) {
  const profile = profileOf(req);
  const id = Number((await ctx.params).id);
  const parsed = Paid.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const { rows } = await pool.query<{ bill: { stores: { storeId: number; paid: number | null }[] } }>(
    `SELECT bill FROM trips WHERE id = $1 AND profile_id = $2`, [id, profile]);
  if (!rows[0]) return Response.json({ error: "Not your trip" }, { status: 404 });
  const bill = rows[0].bill;
  for (const s of bill.stores) if (String(s.storeId) in parsed.data.paid) s.paid = parsed.data.paid[String(s.storeId)];
  const all = bill.stores.every((s) => s.paid != null);
  const paid = all ? Math.round(bill.stores.reduce((n, s) => n + (s.paid ?? 0), 0) * 100) / 100 : null;
  await pool.query(`UPDATE trips SET bill = $3, paid = $4 WHERE id = $1 AND profile_id = $2`,
    [id, profile, JSON.stringify({ ...bill, paid }), paid]);
  return Response.json({ ok: true, paid });
}
