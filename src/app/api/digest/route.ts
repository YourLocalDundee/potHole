// The daily or weekly digest: each saved search's best deals now and its alerts in the period.
// ?all=1 includes saved searches that aren't marked for a digest.
import { buildDigest, digestText } from "@/server/alerts";
import { profileOf } from "@/server/profile";

export async function GET(req: Request) {
  const u = new URL(req.url);
  const period = u.searchParams.get("period") === "weekly" ? "weekly" : "daily";
  const sections = await buildDigest(period, u.searchParams.get("all") !== "1", profileOf(req));
  if (u.searchParams.get("format") === "text") {
    return new Response(digestText(period, sections), { headers: { "content-type": "text/plain; charset=utf-8" } });
  }
  return Response.json({ period, sections });
}
