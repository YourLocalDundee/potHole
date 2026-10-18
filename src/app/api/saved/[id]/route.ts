import { z } from "zod";
import { pool } from "@/lib/db";
import { profileOf } from "@/server/profile";
import { SearchBody } from "@/server/search";

const Patch = z.object({
  name: z.string().min(1).max(120).optional(),
  query: SearchBody.optional(),
  alert: z.enum(["new_low", "drop", "new_match", "follow_cheapest"]).nullable().optional(),
  dropPct: z.number().min(1).max(90).nullable().optional(),
  digest: z.enum(["daily", "weekly"]).nullable().optional(),
});

export async function PATCH(req: Request, ctx: RouteContext<"/api/saved/[id]">) {
  const id = Number((await ctx.params).id);
  const parsed = Patch.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const p = parsed.data;
  const sets: string[] = [];
  const args: unknown[] = [id, profileOf(req)];
  const set = (col: string, v: unknown) => { args.push(v); sets.push(`${col} = $${args.length}`); };
  if (p.name !== undefined) set("name", p.name);
  if (p.query !== undefined) set("query", JSON.stringify(p.query));
  if (p.alert !== undefined) {
    set("alert", p.alert);
    // A new alert type starts from a fresh baseline.
    sets.push("last_best = NULL", "last_best_label = NULL", "seen_keys = '{}'");
  }
  if (p.dropPct !== undefined) set("drop_pct", p.dropPct);
  if (p.digest !== undefined) set("digest", p.digest);
  // Only the profile's own saved search.
  if (sets.length) {
    await pool.query(`UPDATE saved_searches SET ${sets.join(", ")} WHERE id = $1 AND profile_id IS NOT DISTINCT FROM $2`, args);
  }
  return Response.json({ ok: true });
}

export async function DELETE(req: Request, ctx: RouteContext<"/api/saved/[id]">) {
  await pool.query(`DELETE FROM saved_searches WHERE id = $1 AND profile_id IS NOT DISTINCT FROM $2`,
    [Number((await ctx.params).id), profileOf(req)]);
  return Response.json({ ok: true });
}
