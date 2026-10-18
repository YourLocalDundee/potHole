// Street cameras in the map's view (the camera layer): GET ?bbox=west,south,east,north. From OpenStreetMap
// through src/server/cameras.ts.
import { camerasIn } from "@/server/cameras";
import { serverError } from "@/server/errors";

export async function GET(req: Request) {
  const b = (new URL(req.url).searchParams.get("bbox") ?? "").split(",").map(Number);
  if (b.length !== 4 || b.some((v) => !Number.isFinite(v)) || b[0] >= b[2] || b[1] >= b[3]) {
    return Response.json({ error: "bbox must be west,south,east,north" }, { status: 400 });
  }
  try {
    const r = await camerasIn(b[0], b[1], b[2], b[3]);
    return Response.json({ ...r, attribution: "© OpenStreetMap contributors" });
  } catch (e) {
    if (/Zoom in/.test((e as Error).message)) return Response.json({ error: (e as Error).message }, { status: 400 });
    return serverError(e, "Cameras");
  }
}
