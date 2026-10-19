// Street cameras in the map's view (the camera layer): GET ?bbox=west,south,east,north. From OpenStreetMap
// through src/server/cameras.ts.
import { camerasAlong, camerasIn, SUSPECTED_ATTRIBUTION, suspectedIn } from "@/server/cameras";
import { serverError } from "@/server/errors";

export async function GET(req: Request) {
  const b = (new URL(req.url).searchParams.get("bbox") ?? "").split(",").map(Number);
  if (b.length !== 4 || b.some((v) => !Number.isFinite(v)) || b[0] >= b[2] || b[1] >= b[3]) {
    return Response.json({ error: "bbox must be west,south,east,north" }, { status: 400 });
  }
  try {
    const r = await camerasIn(b[0], b[1], b[2], b[3]);
    const suspected = await suspectedIn(b[0], b[1], b[2], b[3]);
    return Response.json({ ...r, suspected, attribution: "© OpenStreetMap contributors", suspectedAttribution: SUSPECTED_ATTRIBUTION });
  } catch (e) {
    if (/Zoom in/.test((e as Error).message)) return Response.json({ error: (e as Error).message }, { status: 400 });
    return serverError(e, "Cameras");
  }
}

/** Cameras along a planned route: POST {line: [[lon, lat], ...], metres?}. */
export async function POST(req: Request) {
  const b = await req.json().catch(() => null) as { line?: unknown; metres?: unknown } | null;
  const line = Array.isArray(b?.line) ? (b.line as unknown[]).filter((p): p is [number, number] =>
    Array.isArray(p) && p.length >= 2 && Number.isFinite(p[0]) && Number.isFinite(p[1])).slice(0, 20000) : [];
  if (line.length < 2) return Response.json({ error: "line must have at least two [lon, lat] points" }, { status: 400 });
  try {
    const metres = typeof b?.metres === "number" && b.metres > 0 && b.metres <= 1000 ? b.metres : 150;
    const r = await camerasAlong(line.map((p) => [p[0], p[1]] as [number, number]), metres);
    return Response.json({ ...r, attribution: "© OpenStreetMap contributors", suspectedAttribution: SUSPECTED_ATTRIBUTION });
  } catch (e) {
    return serverError(e, "Cameras along the route");
  }
}
