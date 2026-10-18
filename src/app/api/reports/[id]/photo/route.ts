import { pool } from "@/lib/db";

export async function GET(_req: Request, ctx: RouteContext<"/api/reports/[id]/photo">) {
  const id = Number((await ctx.params).id);
  const { rows } = await pool.query<{ photo: Uint8Array | null; photo_type: string | null }>(
    `SELECT photo, photo_type FROM price_reports WHERE id = $1`, [id]);
  const r = rows[0];
  if (!r?.photo) return new Response("no photo", { status: 404 });
  return new Response(new Uint8Array(r.photo), {
    headers: { "content-type": r.photo_type ?? "image/jpeg", "cache-control": "private, max-age=86400" },
  });
}
