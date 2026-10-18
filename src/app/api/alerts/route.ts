// Alerts raised by saved searches. GET lists them; POST {read: [ids] | "all"} marks them read,
// POST {check: true} runs every saved search's alert now.
import { z } from "zod";
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { checkAlerts } from "@/server/alerts";
import { profileOf } from "@/server/profile";

export async function GET(req: Request) {
  await connection();
  // The profile's own alerts: the ones its saved searches raised.
  const { rows } = await pool.query(
    `SELECT a.id, a.saved_search_id, s.name AS search_name, a.kind, a.title, a.body, a.data, a.created_at, a.read_at
       FROM alerts a JOIN saved_searches s ON s.id = a.saved_search_id
      WHERE s.profile_id IS NOT DISTINCT FROM $1
      ORDER BY a.created_at DESC LIMIT 200`,
    [profileOf(req)],
  );
  return Response.json({ alerts: rows, unread: rows.filter((r) => !r.read_at).length });
}

const Body = z.object({
  read: z.union([z.literal("all"), z.array(z.number().int())]).optional(),
  check: z.boolean().optional(),
});

export async function POST(req: Request) {
  const parsed = Body.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const b = parsed.data;
  const mine = `saved_search_id IN (SELECT id FROM saved_searches WHERE profile_id IS NOT DISTINCT FROM $1)`;
  if (b.read === "all") await pool.query(`UPDATE alerts SET read_at = now() WHERE read_at IS NULL AND ${mine}`, [profileOf(req)]);
  else if (b.read) {
    await pool.query(`UPDATE alerts SET read_at = now() WHERE id = ANY($2) AND read_at IS NULL AND ${mine}`, [profileOf(req), b.read]);
  }
  const raised = b.check ? await checkAlerts() : 0;
  return Response.json({ ok: true, raised });
}
