import { serverError } from "@/server/errors";
import { SearchBody, SearchError } from "@/server/search";
import { cachedSearch } from "@/server/search-cache";
import { markStateUse } from "@/server/use";

export type { SearchInput as SearchBody } from "@/server/search";

export async function POST(req: Request) {
  const parsed = SearchBody.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  try {
    const { json, area, hit } = await cachedSearch(parsed.data);
    // The states searched, for the refresh tiers (src/server/use.ts); it doesn't hold up the answer.
    markStateUse(area).catch(() => undefined);
    return new Response(json, { headers: { "content-type": "application/json", "x-pothole-cache": hit ? "hit" : "miss" } });
  } catch (e) {
    if (e instanceof SearchError) return Response.json({ error: e.message }, { status: e.status });
    return serverError(e, "Search");
  }
}
