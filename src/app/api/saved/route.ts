// Saved searches: the search request, an optional alert and an optional digest.
import { z } from "zod";
import { connection } from "next/server";
import { pool } from "@/lib/db";
import { profileOf } from "@/server/profile";
import { SearchBody } from "@/server/search";

const SavedBody = z.object({
  name: z.string().min(1).max(120),
  query: SearchBody,
  alert: z.enum(["new_low", "drop", "new_match", "follow_cheapest"]).nullable().default(null),
  dropPct: z.number().min(1).max(90).nullable().default(null),
  digest: z.enum(["daily", "weekly"]).nullable().default(null),
});

export async function GET(req: Request) {
  await connection();
  const { rows } = await pool.query(
    `SELECT s.id, s.name, s.query, s.alert, s.drop_pct::float8, s.digest, s.last_best::float8, s.last_best_label,
            s.created_at, s.checked_at,
            (SELECT count(*)::int FROM alerts a WHERE a.saved_search_id = s.id AND a.read_at IS NULL) AS unread
       FROM saved_searches s WHERE s.profile_id IS NOT DISTINCT FROM $1 ORDER BY s.created_at DESC`,
    [profileOf(req)],
  );
  return Response.json({ saved: rows });
}

export async function POST(req: Request) {
  const parsed = SavedBody.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const s = parsed.data;
  const { rows } = await pool.query<{ id: number }>(
    `INSERT INTO saved_searches (name, query, alert, drop_pct, digest, profile_id) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id`,
    [s.name, JSON.stringify(s.query), s.alert, s.dropPct, s.digest, profileOf(req)],
  );
  return Response.json({ id: rows[0].id });
}
