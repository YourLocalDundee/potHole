// Finding a city, address or ZIP code to jump the map to, and measuring a drawn area.
// Places come from Photon (photon.komoot.io, OpenStreetMap data); 5-digit ZIP codes from
// zippopotam.us. Both are free and need no key.

export interface Place {
  label: string;
  lat: number;
  lon: number;
  /** [west, south, east, north] when the place is an area (a city, a county). */
  bbox?: [number, number, number, number];
}

interface PhotonFeature {
  geometry: { coordinates: [number, number] };
  properties: {
    name?: string; housenumber?: string; street?: string; city?: string; county?: string; state?: string;
    postcode?: string; countrycode?: string; extent?: [number, number, number, number]; type?: string;
  };
}

export async function findPlaces(q: string, near?: { lat: number; lon: number }, signal?: AbortSignal): Promise<Place[]> {
  const text = q.trim();
  if (text.length < 2) return [];
  if (/^\d{5}$/.test(text)) {
    const res = await fetch(`https://api.zippopotam.us/us/${text}`, { signal });
    if (!res.ok) return [];
    const d = (await res.json()) as { places: { "place name": string; state: string; latitude: string; longitude: string }[] };
    return d.places.map((p) => ({
      label: `${text} · ${p["place name"]}, ${p.state}`, lat: Number(p.latitude), lon: Number(p.longitude),
    }));
  }
  const params = new URLSearchParams({ q: text, limit: "6", lang: "en" });
  if (near) {
    params.set("lat", String(near.lat));
    params.set("lon", String(near.lon));
  }
  // Keep results in the US (and nearby) so "Miami" doesn't jump to Florida first when you're in Oklahoma.
  params.set("bbox", "-170,15,-60,72");
  const res = await fetch(`https://photon.komoot.io/api/?${params}`, { signal });
  if (!res.ok) return [];
  const d = (await res.json()) as { features: PhotonFeature[] };
  return d.features.map((f) => {
    const p = f.properties;
    const street = [p.housenumber, p.street].filter(Boolean).join(" ");
    const parts = [p.name && p.name !== street ? p.name : null, street || null, p.city && p.city !== p.name ? p.city : null,
      p.state, p.postcode].filter(Boolean);
    const [lon, lat] = f.geometry.coordinates;
    const e = p.extent;
    return {
      label: [...new Set(parts)].join(", "),
      lat, lon,
      // Photon's extent is [west, north, east, south].
      bbox: e ? [e[0], e[3], e[2], e[1]] as [number, number, number, number] : undefined,
    };
  });
}

const R = 6371008.8; // mean Earth radius, meters
const SQ_MI = 2589988.11;

/** Area of a lon/lat ring in square meters (spherical, like turf.area). */
export function ringArea(ring: number[][]): number {
  let total = 0;
  const n = ring.length;
  if (n < 3) return 0;
  const rad = Math.PI / 180;
  for (let i = 0; i < n; i++) {
    const [x1, y1] = ring[i];
    const [x2, y2] = ring[(i + 1) % n];
    total += (x2 - x1) * rad * (2 + Math.sin(y1 * rad) + Math.sin(y2 * rad));
  }
  return Math.abs((total * R * R) / 2);
}

/** Size of a drawn polygon in square miles, and the radius of a circle that size. */
export function areaStats(g: GeoJSON.Geometry | null): { sqMi: number; radiusMi: number } | null {
  if (!g) return null;
  let m2 = 0;
  if (g.type === "Polygon") m2 = ringArea(g.coordinates[0]) - g.coordinates.slice(1).reduce((s, h) => s + ringArea(h), 0);
  else if (g.type === "MultiPolygon") m2 = g.coordinates.reduce((s, p) => s + ringArea(p[0]), 0);
  else return null;
  const sqMi = m2 / SQ_MI;
  return { sqMi, radiusMi: Math.sqrt(sqMi / Math.PI) };
}

/** Largest area that can be drawn, in square meters (about 20,000 square miles). */
export const MAX_DRAWN_AREA_M2 = 20000 * SQ_MI;

/** Directions link: opens Google Maps (the maps app on a phone). */
export function navigateUrl(lat: number, lon: number): string {
  return `https://www.google.com/maps/dir/?api=1&destination=${lat},${lon}&travelmode=driving`;
}

/** The OpenStreetMap editor at a spot, where anyone can add or fix a camera; DeFlock's map reads OpenStreetMap. */
export const osmEditUrl = (lat: number, lon: number) =>
  `https://www.openstreetmap.org/edit?editor=id#map=19/${lat.toFixed(6)}/${lon.toFixed(6)}`;
