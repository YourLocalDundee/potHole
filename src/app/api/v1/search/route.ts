// Search API for scripts and AI agents: everything in the query string, pick the fields you
// want, JSON, JSON lines or CSV out, and errors as JSON with a code.
//
//   /api/v1/search?lat=36.87&lon=-94.88&miles=15&q=concentrate+under+$10/g&fields=name,effPrice,storeName
//   /api/v1/search?lat=36.87&lon=-94.88&minutes=20&type=Flower&size=3.5&sort=deal_score&format=jsonl
//   /api/v1/search?lat=36.87&lon=-94.88&nearest=5&state=OK&format=csv
//
// Parameters: lat, lon (a pin) or area (GeoJSON geometry); miles, minutes or nearest; state;
// q (free text); type, form, strain, size, brand (repeatable); maxPrice, maxPricePerG, minThc;
// onSale=1, openNow=1, delivery=1; sort (desc=1 for the other way round); group=1; priceBasis; limit; fields; format.
import { search, SearchBody, SearchError, SORTS } from "@/server/search";
import { markStateUse } from "@/server/use";
import type { SearchItem } from "@/lib/search-types";

const err = (status: number, code: string, message: string, details?: unknown) =>
  Response.json({ error: { code, message, details } }, { status });

function csvCell(v: unknown): string {
  if (v === null || v === undefined) return "";
  const s = Array.isArray(v) ? v.join("; ") : typeof v === "object" ? JSON.stringify(v) : String(v);
  return /[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

export async function GET(req: Request) {
  const u = new URL(req.url).searchParams;
  const all = (k: string) => u.getAll(k).flatMap((v) => v.split(",")).map((v) => v.trim()).filter(Boolean);
  const numParam = (k: string) => (u.has(k) ? Number(u.get(k)) : undefined);

  let area: unknown = null;
  if (u.has("area")) {
    try {
      area = JSON.parse(u.get("area")!);
    } catch {
      return err(400, "bad_area", "area must be a GeoJSON geometry");
    }
  } else if (u.has("lat") && u.has("lon")) {
    area = { type: "Point", coordinates: [Number(u.get("lon")), Number(u.get("lat"))] };
  } else {
    return err(400, "no_area", "Give lat and lon, or area as GeoJSON");
  }
  const sort = u.get("sort") ?? "price_per_g";
  if (!(SORTS as readonly string[]).includes(sort)) return err(400, "bad_sort", `sort must be one of ${SORTS.join(", ")}`);

  const body = {
    area,
    travelMiles: numParam("miles") ?? 0,
    travelMinutes: numParam("minutes"),
    nearest: numParam("nearest"),
    state: u.get("state"),
    q: u.get("q") ?? undefined,
    filters: {
      productTypes: all("type").length ? all("type") : undefined,
      forms: all("form").length ? all("form") : undefined,
      strainTypes: all("strain").length ? all("strain") : undefined,
      sizesG: all("size").length ? all("size").map(Number) : undefined,
      brands: all("brand").length ? all("brand") : undefined,
      maxPrice: numParam("maxPrice"),
      maxPricePerG: numParam("maxPricePerG"),
      minThcPct: numParam("minThc"),
      onSaleOnly: u.get("onSale") === "1" || undefined,
      openNow: u.get("openNow") === "1" || undefined,
      services: u.get("delivery") === "1" ? ["delivery"] : undefined,
      hideFlagged: u.get("hideFlagged") === "0" ? undefined : true,
    },
    sort,
    sortDesc: u.get("desc") === "1",
    group: u.get("group") === "1",
    priceBasis: u.get("priceBasis") ?? undefined,
    driveTimes: u.get("drive") === "1",
    limit: numParam("limit") ?? 50,
  };
  const parsed = SearchBody.safeParse(body);
  if (!parsed.success) return err(400, "bad_request", "Some parameters are not valid", parsed.error.issues);

  let result;
  try {
    result = await search(parsed.data);
    markStateUse(result.area).catch(() => undefined);
  } catch (e) {
    if (e instanceof SearchError) return err(e.status, e.status === 502 ? "routing_unavailable" : "bad_request", e.message);
    return err(500, "server_error", (e as Error).message);
  }

  const fields = all("fields") as (keyof SearchItem)[];
  const pickFields = (i: SearchItem) =>
    fields.length ? Object.fromEntries(fields.map((f) => [f, i[f] ?? null])) : i;
  const rows = result.items.map(pickFields);
  const format = u.get("format") ?? "json";
  if (format === "jsonl") {
    return new Response(rows.map((r) => JSON.stringify(r)).join("\n") + "\n", {
      headers: { "content-type": "application/x-ndjson; charset=utf-8" },
    });
  }
  if (format === "csv") {
    const cols = fields.length ? fields : (Object.keys(rows[0] ?? {}) as string[]);
    const lines = [cols.join(","), ...rows.map((r) => cols.map((c) => csvCell((r as Record<string, unknown>)[c])).join(","))];
    return new Response(lines.join("\n") + "\n", { headers: { "content-type": "text/csv; charset=utf-8" } });
  }
  return Response.json({
    count: rows.length,
    total: result.total,
    areaSqMi: result.areaSqMi,
    refreshed: result.refreshed,
    warnings: result.warnings,
    items: rows,
    stores: u.get("stores") === "1" ? result.stores : undefined,
  });
}
