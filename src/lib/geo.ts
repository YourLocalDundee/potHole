// Small geometry helpers that don't need the database.

type Ring = [number, number][];

function inRing(lon: number, lat: number, ring: Ring): boolean {
  let inside = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i];
    const [xj, yj] = ring[j];
    if (yi > lat !== yj > lat && lon < ((xj - xi) * (lat - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}

function inPolygon(lon: number, lat: number, rings: Ring[]): boolean {
  if (!inRing(lon, lat, rings[0])) return false;
  return !rings.slice(1).some((hole) => inRing(lon, lat, hole));
}

/**
 * Points to measure drive time from: a pin itself, or for a drawn area its middle plus up to
 * `max - 1` corners spread evenly around the outline.
 */
export function samplePoints(g: GeoJSON.Geometry, max = 8): { lat: number; lon: number }[] {
  const pt = (c: number[]) => ({ lon: c[0], lat: c[1] });
  if (g.type === "Point") return [pt(g.coordinates)];
  if (g.type === "MultiPoint") return g.coordinates.slice(0, max).map(pt);
  const rings: number[][][] =
    g.type === "Polygon" ? [g.coordinates[0]] : g.type === "MultiPolygon" ? g.coordinates.map((p) => p[0]) : [];
  const out: { lat: number; lon: number }[] = [];
  for (const ring of rings) {
    const n = ring.length - 1;
    if (n < 3) continue;
    const mid = ring.slice(0, n).reduce((a, c) => [a[0] + c[0] / n, a[1] + c[1] / n], [0, 0]);
    out.push(pt(mid));
    const step = Math.max(1, Math.floor(n / Math.max(1, Math.floor((max - 1) / rings.length))));
    for (let i = 0; i < n && out.length < max; i += step) out.push(pt(ring[i]));
  }
  return out.slice(0, max);
}

/** True when the point is inside any Polygon or MultiPolygon in the GeoJSON. */
export function pointInGeoJSON(lon: number, lat: number, gj: GeoJSON.GeoJSON): boolean {
  const geoms: GeoJSON.Geometry[] =
    gj.type === "FeatureCollection" ? gj.features.map((f) => f.geometry)
    : gj.type === "Feature" ? [gj.geometry]
    : [gj as GeoJSON.Geometry];
  return geoms.some((g) =>
    g?.type === "Polygon" ? inPolygon(lon, lat, g.coordinates as Ring[])
    : g?.type === "MultiPolygon" ? (g.coordinates as Ring[][]).some((p) => inPolygon(lon, lat, p))
    : false,
  );
}
