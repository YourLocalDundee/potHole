// Review a report: accept (a wrong price is hidden while the menu still shows it; a user price
// keeps counting), reject (a user price stops counting), or reopen. Every change is logged.
import { z } from "zod";
import { pool } from "@/lib/db";

const Review = z.object({
  status: z.enum(["open", "accepted", "rejected"]),
  note: z.string().max(1000).optional(),
});

export async function PATCH(req: Request, ctx: RouteContext<"/api/reports/[id]">) {
  const id = Number((await ctx.params).id);
  const parsed = Review.safeParse(await req.json().catch(() => null));
  if (!parsed.success || !Number.isInteger(id)) return Response.json({ error: "bad request" }, { status: 400 });
  const { status, note } = parsed.data;
  const db = await pool.connect();
  try {
    await db.query("BEGIN");
    const { rows } = await db.query<{ menu_item_id: number; tier: number; kind: string; menu_price: string | null }>(
      `UPDATE price_reports SET status = $2, reviewed_at = now(), review_note = $3 WHERE id = $1
       RETURNING menu_item_id, tier, kind, menu_price`,
      [id, status, note ?? null],
    );
    const r = rows[0];
    if (!r) {
      await db.query("ROLLBACK");
      return Response.json({ error: "not found" }, { status: 404 });
    }
    if (r.kind !== "user_price") {
      // Hide the price while the menu still shows what was reported; un-hide on reject or reopen.
      if (status === "accepted") {
        await db.query(
          `UPDATE prices SET hidden_by_report = $1 WHERE menu_item_id = $2 AND tier = $3 AND price = $4`,
          [id, r.menu_item_id, r.tier, r.menu_price],
        );
      } else {
        await db.query(`UPDATE prices SET hidden_by_report = NULL WHERE hidden_by_report = $1`, [id]);
      }
    }
    await db.query(`INSERT INTO price_report_log (report_id, action, note) VALUES ($1, $2, $3)`,
      [id, status === "open" ? "reopened" : status, note ?? null]);
    await db.query("COMMIT");
    return Response.json({ ok: true });
  } catch (e) {
    await db.query("ROLLBACK");
    throw e;
  } finally {
    db.release();
  }
}

export async function DELETE(_req: Request, ctx: RouteContext<"/api/reports/[id]">) {
  const id = Number((await ctx.params).id);
  await pool.query(`UPDATE prices SET hidden_by_report = NULL WHERE hidden_by_report = $1`, [id]);
  await pool.query(`DELETE FROM price_reports WHERE id = $1`, [id]);
  return Response.json({ ok: true });
}
