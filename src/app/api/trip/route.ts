// Shopping-list trip: pick the stores that make the list cheapest (up to a number of
// stops), find the fastest order to drive them, and the window of times to leave so every
// store is open while you're there.
import { z } from "zod";
import { pool } from "@/lib/db";
import type { WeekHours } from "@/lib/hours";
import { AREA_SQL, Geometry, ItemFilters, itemWhere } from "@/lib/search-sql";
import { cheapestSets, planRoute, type Offer, type TripStore } from "@/lib/trip";
import { matrix, route } from "@/lib/valhalla";
import { serverError } from "@/server/errors";
import { areaInputs, SearchError } from "@/server/search";
import { mapsLink, routesLeaveState } from "@/server/trip";

const Line = ItemFilters.pick({
  productTypes: true, sizesG: true, text: true, brand: true, forms: true, strainTypes: true, infused: true,
  minThcPct: true, maxPricePerG: true,
});

const Body = z.object({
  area: Geometry.nullable().optional(),
  areas: z.array(Geometry).max(10).optional(),
  travelMiles: z.number().min(0).max(200).default(0),
  travelMinutes: z.number().min(0).max(120).optional(),
  state: z.string().length(2).nullable().default(null),
  start: z.object({ lat: z.number(), lon: z.number() }).nullable().default(null),
  lines: z.array(Line).min(1).max(10),
  maxStops: z.number().int().min(1).max(4).default(2),
  minutesPerStop: z.number().int().min(1).max(120).default(15),
  leaveAfter: z.string().datetime({ offset: true }).optional(),
  hideFlagged: z.boolean().default(true),
  license: z.enum(["medical", "recreational"]).optional(), // applies to every list line
  excludeStoreIds: z.array(z.number().int()).optional(),
});

const OPTIONS = 5;

export async function POST(req: Request) {
  try {
    return await planTrip(req);
  } catch (e) {
    return serverError(e, "Trip planning");
  }
}

async function planTrip(req: Request): Promise<Response> {
  const parsed = Body.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const b = parsed.data;
  const state = b.state ? b.state.toUpperCase() : null;
  let inputs;
  try {
    inputs = await areaInputs({ ...b, nearest: undefined });
  } catch (e) {
    if (e instanceof SearchError) return Response.json({ error: e.message }, { status: e.status });
    throw e;
  }
  const areaArgs = [inputs.geom, b.travelMiles, state, inputs.extra];
  const notBefore = b.leaveAfter ? Date.parse(b.leaveAfter) : Date.now();

  const db = await pool.connect();
  let offersByLine: Offer[][];
  let start: { lat: number; lon: number };
  const stores = new Map<number, TripStore>();
  try {
    if (b.start) start = b.start;
    else {
      const c = await db.query<{ lat: number; lon: number }>(
        `${AREA_SQL} SELECT ST_Y(ST_GeometryN(center, 1)) AS lat, ST_X(ST_GeometryN(center, 1)) AS lon FROM area`,
        areaArgs);
      start = c.rows[0];
    }

    // For each list line, the cheapest matching price at each store in the area.
    offersByLine = [];
    for (const line of b.lines) {
      const args: unknown[] = [...areaArgs];
      const where = itemWhere({
        ...line, hideFlagged: b.hideFlagged, license: b.license, excludeStoreIds: b.excludeStoreIds,
      }, args);
      const { rows } = await db.query(
        `${AREA_SQL}
         SELECT DISTINCT ON (st.id)
                st.id AS store_id, p.price, p.price_per_g, mi.id AS menu_item_id, p.tier, mi.name, mi.brand,
                p.weight_g, p.label, mi.item_url, mi.fetched_at
           FROM area
           JOIN stores st ON ST_Covers(area.g, st.geom) AND ($3::text IS NULL OR st.state = $3)
           JOIN menu_items mi ON mi.store_id = st.id
           JOIN prices p ON p.menu_item_id = mi.id
          WHERE ${where.join(" AND ")}
          ORDER BY st.id, p.price ASC`,
        args,
      );
      offersByLine.push(rows.map((r) => ({
        storeId: r.store_id, price: Number(r.price), pricePerG: r.price_per_g === null ? null : Number(r.price_per_g),
        menuItemId: r.menu_item_id, tier: r.tier, name: r.name, brand: r.brand,
        weightG: r.weight_g === null ? null : Number(r.weight_g), label: r.label, itemUrl: r.item_url,
        fetchedAt: r.fetched_at,
      })));
    }

    const ids = [...new Set(offersByLine.flat().map((o) => o.storeId))];
    if (ids.length) {
      const { rows } = await db.query<{
        id: number; name: string; city: string | null; lat: number; lon: number;
        hours: WeekHours | null; timezone: string | null;
      }>(
        `SELECT id, name, city, ST_Y(geom) AS lat, ST_X(geom) AS lon, hours, timezone FROM stores WHERE id = ANY($1)`,
        [ids],
      );
      for (const r of rows) stores.set(r.id, r);
    }
  } finally {
    db.release();
  }

  const sets = cheapestSets(offersByLine, b.maxStops);
  if (!sets.length) {
    return Response.json({ start, options: [], note: "No store in the area sells anything on the list." });
  }
  // The best you can do at one store, for the "saves $X vs one store" line.
  const single = cheapestSets(offersByLine, 1, 1)[0] ?? null;

  // Drive times between the start and every store that appears in any candidate set.
  const used = [...new Set(sets.flatMap((s) => s.storeIds))];
  const indexOf = new Map(used.map((id, i) => [id, i + 1]));
  let m;
  try {
    m = await matrix([start, ...used.map((id) => stores.get(id)!)]);
  } catch (e) {
    return Response.json({ error: (e as Error).message }, { status: 502 });
  }

  const planned = sets.map((set) => ({
    set,
    plan: planRoute(set.storeIds, stores, m.sec, m.miles, indexOf, b.minutesPerStop, notBefore),
  }));
  // Fits store hours first, then fewest missing items, then cheapest, then shortest drive.
  planned.sort((x, y) =>
    Number(!x.plan.leaveWindow) - Number(!y.plan.leaveWindow) ||
    x.set.missing.length - y.set.missing.length ||
    x.set.cost - y.set.cost ||
    x.plan.driveSec - y.plan.driveSec);

  const options = [];
  for (const { set, plan } of planned.slice(0, OPTIONS)) {
    let line: GeoJSON.LineString | null = null;
    if (plan.stops.length) {
      try {
        line = (await route([start, ...plan.order.map((id) => stores.get(id)!)])).line;
      } catch {
        line = null;
      }
    }
    const stops = plan.stops.map((s) => {
      const st = stores.get(s.storeId)!;
      return {
        ...s, name: st.name, city: st.city, lat: st.lat, lon: st.lon, timezone: st.timezone,
        mapsUrl: `https://www.google.com/maps/dir/?api=1&destination=${st.lat},${st.lon}&travelmode=driving`,
      };
    });
    options.push({
      cost: Math.round(set.cost * 100) / 100,
      // Saving against the cheapest single store that has as many of the list's items.
      savesVsOneStore: single && set.storeIds.length > 1 && single.missing.length <= set.missing.length
        ? Math.round((single.cost - set.cost) * 100) / 100 : null,
      oneStoreName: single ? stores.get(single.storeIds[0])?.name ?? null : null,
      missing: set.missing,
      picks: set.picks,
      driveMin: Math.round(plan.driveSec / 60),
      driveMiles: Math.round(plan.driveMiles * 10) / 10,
      // No upper limit when no store on the route has known hours.
      leaveWindow: plan.leaveWindow
        ? { from: plan.leaveWindow.from, to: Number.isFinite(plan.leaveWindow.to) ? plan.leaveWindow.to : null }
        : null,
      leaveAt: plan.leaveAt,
      problems: plan.problems,
      stops,
      line,
      leavesState: false as boolean,
      mapsUrl: stops.length ? mapsLink(start, stops) : null,
    });
  }

  // With a locked state: routes that cross out of it are flagged and ranked after the ones that don't.
  if (state) {
    const outside = await routesLeaveState(options.map((o) => o.line), state);
    options.forEach((o, k) => {
      if (outside[k]) {
        o.leavesState = true;
        o.problems.push(`The driving route leaves ${state}`);
      }
    });
    options.sort((x, y) => Number(x.leavesState) - Number(y.leavesState));
  }
  return Response.json({ start, notBefore, options });
}
