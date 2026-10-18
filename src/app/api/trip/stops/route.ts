// The cart's trip: the stores in the cart are fixed stops. Works out the fastest order to drive them from the
// start, and the window of times to leave so every store is open while you're there (planRoute()).
import { z } from "zod";
import { pool } from "@/lib/db";
import type { WeekHours } from "@/lib/hours";
import { AREA_SQL, Geometry } from "@/lib/search-sql";
import { planRoute, type TripStore } from "@/lib/trip";
import { matrix, route } from "@/lib/valhalla";
import { serverError } from "@/server/errors";
import { areaInputs, SearchError } from "@/server/search";
import { mapsLink, routesLeaveState } from "@/server/trip";

// Every visiting order is tried: 8 stops is 40,320 orders.
const MAX_STOPS = 8;

const Body = z.object({
  storeIds: z.array(z.number().int()).min(1).max(MAX_STOPS),
  start: z.object({ lat: z.number(), lon: z.number() }).nullable().default(null),
  // Without a start, the center of the search area.
  area: Geometry.nullable().optional(),
  areas: z.array(Geometry).max(10).optional(),
  travelMiles: z.number().min(0).max(200).default(0),
  travelMinutes: z.number().min(0).max(120).optional(),
  state: z.string().length(2).nullable().default(null),
  minutesPerStop: z.number().int().min(1).max(120).default(15),
  leaveAfter: z.string().datetime({ offset: true }).optional(),
});

export async function POST(req: Request) {
  try {
    return await planStops(req);
  } catch (e) {
    if (e instanceof SearchError) return Response.json({ error: e.message }, { status: e.status });
    return serverError(e, "Trip planning");
  }
}

async function planStops(req: Request): Promise<Response> {
  const parsed = Body.safeParse(await req.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: parsed.error.issues }, { status: 400 });
  const b = parsed.data;
  const ids = [...new Set(b.storeIds)];
  const state = b.state ? b.state.toUpperCase() : null;
  const notBefore = b.leaveAfter ? Date.parse(b.leaveAfter) : Date.now();

  let start = b.start;
  if (!start) {
    if (!b.area && !b.areas?.length) {
      return Response.json({ error: "Pick a start, or search an area first." }, { status: 400 });
    }
    const inputs = await areaInputs({ ...b, nearest: undefined });
    const c = await pool.query<{ lat: number; lon: number }>(
      `${AREA_SQL} SELECT ST_Y(ST_GeometryN(center, 1)) AS lat, ST_X(ST_GeometryN(center, 1)) AS lon FROM area`,
      [inputs.geom, b.travelMiles, state, inputs.extra]);
    start = c.rows[0];
  }

  const { rows } = await pool.query<TripStore & { hours: WeekHours | null }>(
    `SELECT id, name, city, ST_Y(geom) AS lat, ST_X(geom) AS lon, hours, timezone FROM stores WHERE id = ANY($1)`,
    [ids]);
  const stores = new Map(rows.map((r) => [r.id, r]));
  const gone = ids.filter((id) => !stores.has(id));
  if (gone.length) {
    return Response.json({ error: `A store in the cart is no longer in potHole (id ${gone.join(", ")}).` }, { status: 404 });
  }

  const indexOf = new Map(ids.map((id, i) => [id, i + 1]));
  let m;
  try {
    m = await matrix([start, ...ids.map((id) => stores.get(id)!)]);
  } catch (e) {
    return Response.json({ error: (e as Error).message }, { status: 502 });
  }
  const plan = planRoute(ids, stores, m.sec, m.miles, indexOf, b.minutesPerStop, notBefore);
  if (!plan.stops.length) return Response.json({ error: "No road route reaches every store in the cart." }, { status: 422 });

  let line: GeoJSON.LineString | null = null;
  try {
    line = (await route([start, ...plan.order.map((id) => stores.get(id)!)])).line;
  } catch {
    line = null;
  }
  const stops = plan.stops.map((s) => {
    const st = stores.get(s.storeId)!;
    return {
      ...s, name: st.name, city: st.city, lat: st.lat, lon: st.lon, timezone: st.timezone,
      mapsUrl: `https://www.google.com/maps/dir/?api=1&destination=${st.lat},${st.lon}&travelmode=driving`,
    };
  });
  const problems = [...plan.problems];
  const leavesState = state ? (await routesLeaveState([line], state))[0] : false;
  if (leavesState) problems.push(`The driving route leaves ${state}`);

  return Response.json({
    start,
    stops,
    line,
    mapsUrl: mapsLink(start, stops),
    driveMin: Math.round(plan.driveSec / 60),
    driveMiles: Math.round(plan.driveMiles * 10) / 10,
    // No upper limit when no store on the route has known hours.
    leaveWindow: plan.leaveWindow
      ? { from: plan.leaveWindow.from, to: Number.isFinite(plan.leaveWindow.to) ? plan.leaveWindow.to : null }
      : null,
    leaveAt: plan.leaveAt,
    leavesState,
    problems,
  });
}
