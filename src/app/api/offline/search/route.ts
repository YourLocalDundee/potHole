// A search on the phone's own database even while minime answers, to check a kept area against minime (the Offline
// areas "Check" in Settings; PLAN-NO-NODE.md "Phone backup" item 4, the same code on both databases). Phone only.
import { search, SearchBody } from "@/server/search";

export async function POST(req: Request) {
  const parsed = SearchBody.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  return Response.json(await search(parsed.data));
}
