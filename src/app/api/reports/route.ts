// "Report this price" and user-entered prices (optionally with a shelf or receipt photo).
// GET lists reports for the review queue; POST adds one (JSON, or multipart form with a photo).
import { z } from "zod";
import { profileOf } from "@/server/profile";
import { pool } from "@/lib/db";

const KINDS = ["wrong_price", "wrong_size", "not_in_stock", "other", "user_price"] as const;

const Report = z.object({
  menuItemId: z.coerce.number().int(),
  tier: z.coerce.number().int(),
  kind: z.enum(KINDS),
  reportedPrice: z.coerce.number().positive().max(10000).optional(),
  note: z.string().max(1000).optional(),
});

const MAX_PHOTO = 6 * 1024 * 1024;

export async function GET(req: Request) {
  const status = new URL(req.url).searchParams.get("status") ?? "open";
  const { rows } = await pool.query(
    `SELECT r.id, r.menu_item_id, r.tier, r.kind, r.reported_price::float8, r.menu_price::float8, r.note, r.status,
            r.created_at, r.reviewed_at, r.review_note, r.photo IS NOT NULL AS has_photo,
            mi.name, mi.brand, mi.item_url, st.name AS store_name, st.city,
            p.price::float8 AS current_price, p.weight_g::float8, p.label,
            (SELECT json_agg(json_build_object('at', l.at, 'action', l.action, 'note', l.note) ORDER BY l.at)
               FROM price_report_log l WHERE l.report_id = r.id) AS log
       FROM price_reports r
       LEFT JOIN menu_items mi ON mi.id = r.menu_item_id
       LEFT JOIN stores st ON st.id = r.store_id
       LEFT JOIN prices p ON p.menu_item_id = r.menu_item_id AND p.tier = r.tier
      WHERE $1 = 'all' OR r.status = $1
      ORDER BY r.created_at DESC
      LIMIT 300`,
    [status],
  );
  return Response.json({ reports: rows });
}

export async function POST(req: Request) {
  let fields: Record<string, unknown>;
  let photo: Uint8Array | null = null;
  let photoType: string | null = null;
  if ((req.headers.get("content-type") ?? "").startsWith("multipart/form-data")) {
    const form = await req.formData();
    fields = Object.fromEntries([...form.entries()].filter(([, v]) => typeof v === "string"));
    const file = form.get("photo");
    if (file && typeof file !== "string" && file.size > 0) {
      if (file.size > MAX_PHOTO) return Response.json({ error: "Photo is over 6 MB" }, { status: 400 });
      if (!/^image\/(jpeg|png|webp|heic|heif)$/.test(file.type)) {
        return Response.json({ error: "Photo must be a JPEG, PNG, WebP or HEIC image" }, { status: 400 });
      }
      photo = new Uint8Array(await file.arrayBuffer());
      photoType = file.type;
    }
  } else {
    fields = (await req.json().catch(() => null)) ?? {};
  }
  const parsed = Report.safeParse(fields);
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const r = parsed.data;
  if (r.kind === "user_price" && !r.reportedPrice) {
    return Response.json({ error: "Enter the price you saw" }, { status: 400 });
  }
  const cur = await pool.query<{ store_id: number; price: string }>(
    `SELECT mi.store_id, p.price FROM menu_items mi JOIN prices p ON p.menu_item_id = mi.id AND p.tier = $2
      WHERE mi.id = $1`,
    [r.menuItemId, r.tier],
  );
  if (!cur.rows[0]) return Response.json({ error: "That price isn't on the menu any more" }, { status: 404 });
  const { rows } = await pool.query<{ id: number }>(
    `INSERT INTO price_reports (menu_item_id, tier, store_id, kind, reported_price, note, photo, photo_type, menu_price,
                                profile_id)
     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id`,
    [r.menuItemId, r.tier, cur.rows[0].store_id, r.kind, r.reportedPrice ?? null, r.note ?? null, photo, photoType,
     cur.rows[0].price, profileOf(req)],
  );
  await pool.query(`INSERT INTO price_report_log (report_id, action, note) VALUES ($1, 'created', $2)`,
    [rows[0].id, r.note ?? null]);
  return Response.json({ id: rows[0].id });
}
