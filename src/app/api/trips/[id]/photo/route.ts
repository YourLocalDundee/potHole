// A store's receipt photo on a finished trip. POST (multipart: store, photo) adds or replaces it, for the trip's owner.
// GET ?store=&key= shows it; the key is the trip's own (given only to its owner), since an <img> can't send the profile.
import { pool } from "@/lib/db";
import { profileOf } from "@/server/profile";

const MAX_PHOTO = 6 * 1024 * 1024;

export async function GET(req: Request, ctx: { params: Promise<{ id: string }> }) {
  const id = Number((await ctx.params).id);
  const u = new URL(req.url);
  const { rows } = await pool.query<{ photo: Uint8Array; photo_type: string }>(
    `SELECT p.photo, p.photo_type FROM trip_photos p JOIN trips t ON t.id = p.trip_id
      WHERE p.trip_id = $1 AND p.store_id = $2 AND t.photo_key = $3`,
    [id, Number(u.searchParams.get("store")), u.searchParams.get("key") ?? ""]);
  if (!rows[0]) return new Response("no photo", { status: 404 });
  return new Response(new Uint8Array(rows[0].photo), {
    headers: { "content-type": rows[0].photo_type, "cache-control": "private, max-age=86400" },
  });
}

export async function POST(req: Request, ctx: { params: Promise<{ id: string }> }) {
  const profile = profileOf(req);
  const id = Number((await ctx.params).id);
  const form = await req.formData().catch(() => null);
  const file = form?.get("photo");
  const store = Number(form?.get("store"));
  if (!file || typeof file === "string" || !Number.isInteger(store)) {
    return Response.json({ error: "Send a store and a photo" }, { status: 400 });
  }
  if (file.size > MAX_PHOTO) return Response.json({ error: "Photo is over 6 MB" }, { status: 400 });
  if (!/^image\/(jpeg|png|webp|heic|heif)$/.test(file.type)) {
    return Response.json({ error: "Photo must be a JPEG, PNG, WebP or HEIC image" }, { status: 400 });
  }
  const own = await pool.query(`SELECT 1 FROM trips WHERE id = $1 AND profile_id = $2`, [id, profile]);
  if (!own.rowCount) return Response.json({ error: "Not your trip" }, { status: 404 });
  await pool.query(
    `INSERT INTO trip_photos (trip_id, store_id, photo, photo_type) VALUES ($1, $2, $3, $4)
     ON CONFLICT (trip_id, store_id) DO UPDATE SET photo = EXCLUDED.photo, photo_type = EXCLUDED.photo_type, added_at = now()`,
    [id, store, new Uint8Array(await file.arrayBuffer()), file.type]);
  return Response.json({ ok: true });
}
