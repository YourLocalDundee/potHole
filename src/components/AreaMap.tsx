"use client";

import { osmEditUrl } from "@/lib/place";
import { endingSoon } from "@/lib/deals";
import { useEffect, useRef, useState } from "react";
import type { Map as MlMap, GeoJSONSource, Popup } from "maplibre-gl";
import type { TerraDraw } from "terra-draw";
import "maplibre-gl/dist/maplibre-gl.css";
import { api } from "@/lib/api";
import { areaStats, navigateUrl } from "@/lib/place";
import type { SearchStore } from "@/lib/search-types";

export type DrawMode = "point" | "polygon" | "freehand" | "select" | "browse";
export type AreaGeometry =
  | { type: "Point"; coordinates: [number, number] }
  | { type: "Polygon"; coordinates: [number, number][][] };

// Freehand smoothing makes coordinates with more decimals than terra-draw accepts back ("excessive
// precision"), so loaded shapes are rounded to 6 places (about 10 cm).
const roundPos = ([x, y]: [number, number]): [number, number] => [Math.round(x * 1e6) / 1e6, Math.round(y * 1e6) / 1e6];
const roundShape = (g: AreaGeometry): AreaGeometry =>
  g.type === "Point" ? { type: "Point", coordinates: roundPos(g.coordinates) }
    : { type: "Polygon", coordinates: g.coordinates.map((ring) => ring.map(roundPos)) };

export interface MapStore {
  id: number;
  name: string;
  lat: number;
  lon: number;
  /** Pin color (green = cheapest, red = most expensive). */
  color?: string;
  /** Short text next to the pin, e.g. "$4.20/g". */
  label?: string;
  details?: SearchStore;
}

export interface RouteStop { lat: number; lon: number; label: string }

export type StoreAction = "only" | "hide" | "items";

interface Props {
  mode: DrawMode;
  /** Keep earlier shapes when a new one is drawn (several areas in one search). */
  multi: boolean;
  clearSignal: number;
  undoSignal: number;
  redoSignal: number;
  onShapes: (shapes: AreaGeometry[]) => void;
  onHistory?: (canUndo: boolean, canRedo: boolean) => void;
  /** Size of the shape being drawn or edited. */
  onDrawing?: (stats: { sqMi: number; radiusMi: number } | null) => void;
  onInvalid?: (reason: string) => void;
  /** A pin or shape was just finished. */
  onFinished?: () => void;
  /** Replace the drawn shapes (restoring a link or a saved search). `n` changes to apply it. */
  loadShapes?: { shapes: AreaGeometry[]; n: number } | null;
  previewArea?: GeoJSON.Geometry | null;
  /** Areas loading now or waiting to ("Load stores and menus here"); `running` on the one refreshing. */
  loadingAreas?: GeoJSON.FeatureCollection | null;
  searchArea: GeoJSON.Geometry | null;
  stores: MapStore[];
  route?: GeoJSON.LineString | null;
  routeStops?: RouteStop[];
  start?: { lat: number; lon: number } | null;
  myLocation?: { lat: number; lon: number } | null;
  /** While true, the next map click sets the trip start instead of drawing. */
  pickingStart?: boolean;
  onPickStart?: (p: { lat: number; lon: number }) => void;
  flyTo?: { lat: number; lon: number; zoom?: number; bbox?: [number, number, number, number]; n: number } | null;
  onStoreAction?: (action: StoreAction, storeId: number) => void;
  onBounds?: (b: [number, number, number, number]) => void;
  /** The "stay inside state" lock (USPS code, "" for none): outlined, and everything outside it dimmed. */
  lockedState?: string;
  /** The camera layer: license plate readers and other street cameras from OpenStreetMap, in view. */
  showCameras?: boolean;
  /** What the camera layer shows ("12 cameras in view"), or why it shows none. */
  onCameraNote?: (note: string | null) => void;
  /** Cameras along the planned trip's route (camera option on), drawn at any zoom. */
  routeCameras?: { cameras: Camera[]; suspected: Suspected[] } | null;
}

export interface Camera { id: number; lat: number; lon: number; kind: "ALPR" | "camera"; manufacturer: string | null;
  operator: string | null; directions: number[] }
/** A suspected Flock camera from Flock Finder (WiFi sightings in WiGLE; src/server/cameras.ts). */
export interface Suspected { id: string; lat: number; lon: number; confidence: string; ssid: string | null; lastSeen: string | null }


/** A narrow cone, about 90 m long, for the way a camera faces. */
function cone(c: Camera, deg: number): GeoJSON.Feature {
  const pt = (a: number, m: number): [number, number] => {
    const r = (a * Math.PI) / 180;
    return [c.lon + (m * Math.sin(r)) / (111320 * Math.cos((c.lat * Math.PI) / 180)), c.lat + (m * Math.cos(r)) / 111320];
  };
  const edge = Array.from({ length: 7 }, (_, i) => pt(deg - 25 + (50 * i) / 6, 90));
  return { type: "Feature", properties: { kind: c.kind },
    geometry: { type: "Polygon", coordinates: [[[c.lon, c.lat], ...edge, [c.lon, c.lat]]] } };
}

/** Loads the cameras in view into the camera layer, or clears it (off, or zoomed out too far). */
async function loadCameras(map: MlMap, live: { current: Props }, seq: { current: number }) {
  const points = map.getSource("cameras") as GeoJSONSource | undefined;
  const cones = map.getSource("camera-cones") as GeoJSONSource | undefined;
  if (!points || !cones) return;
  const suspect = map.getSource("suspected-cameras") as GeoJSONSource | undefined;
  const clear = (note: string | null) => {
    points.setData(EMPTY); cones.setData(EMPTY); suspect?.setData(EMPTY); live.current.onCameraNote?.(note);
  };
  if (!live.current.showCameras) return clear(null);
  if (map.getZoom() < 10) return clear("Zoom in to see cameras.");
  const b = map.getBounds();
  const n = ++seq.current;
  // A part of the map that hasn't been looked at this week takes OpenStreetMap a while.
  live.current.onCameraNote?.("Loading cameras…");
  try {
    const r = await api<{ cameras: Camera[]; suspected?: Suspected[]; missing: number }>(
      `/api/cameras?bbox=${[b.getWest(), b.getSouth(), b.getEast(), b.getNorth()].map((v) => v.toFixed(4)).join(",")}`);
    if (n !== seq.current || !live.current.showCameras) return;
    points.setData({ type: "FeatureCollection", features: r.cameras.map((c) => ({
      type: "Feature", properties: { kind: c.kind, camera: JSON.stringify(c) },
      geometry: { type: "Point", coordinates: [c.lon, c.lat] } })) });
    cones.setData({ type: "FeatureCollection", features: r.cameras.flatMap((c) => c.directions.map((d) => cone(c, d))) });
    const sus = r.suspected ?? [];
    suspect?.setData({ type: "FeatureCollection", features: sus.map((c) => ({
      type: "Feature", properties: { suspected: JSON.stringify(c) }, geometry: { type: "Point", coordinates: [c.lon, c.lat] } })) });
    const plates = r.cameras.filter((c) => c.kind === "ALPR").length;
    live.current.onCameraNote?.(`${r.cameras.length} camera${r.cameras.length === 1 ? "" : "s"} in view, ${plates} plate reader${plates === 1 ? "" : "s"}` +
      ` (OpenStreetMap; not every camera is mapped)${sus.length ? `, and ${sus.length} suspected Flock spot${sus.length === 1 ? "" : "s"} (orange rings; WiFi sightings, unverified)` : ""}` +
      `${r.missing ? ". Some of the area didn't load; move the map to try again." : "."}`);
  } catch (e) {
    if (n === seq.current) clear((e as Error).message);
  }
}

function cameraHtml(c: Camera): string {
  const what = c.kind === "ALPR" ? "License plate reader" : "Surveillance camera";
  return [`<strong>${esc(what)}</strong>`,
    c.manufacturer ? `<div>${esc(c.manufacturer)}</div>` : "",
    c.operator ? `<div class="pp-sub">Run by ${esc(c.operator)}</div>` : "",
    `<div class="pp-sub">From OpenStreetMap (© OpenStreetMap contributors)</div>`,
    `<div><a href="${osmEditUrl(c.lat, c.lon)}" target="_blank" rel="noreferrer">Fix it on OpenStreetMap</a></div>`].join("");
}

function suspectedHtml(c: Suspected): string {
  const how = c.confidence === "ssid_correlated" ? "its WiFi network is named like Flock's" : "only its hardware prefix matches Flock's";
  return [`<strong>Suspected Flock camera</strong>`,
    `<div class="pp-sub">Unverified: a WiFi sighting where ${esc(how)}${c.lastSeen ? `, last seen ${esc(c.lastSeen.slice(0, 10))}` : ""}.</div>`,
    `<div><a href="${osmEditUrl(c.lat, c.lon)}" target="_blank" rel="noreferrer">Seen it? Add it on OpenStreetMap</a></div>`,
    `<div class="pp-sub">Flock Finder (simeononsecurity). Data source: WiGLE (wigle.net), accessed through the WiGLE API. WiGLE does not endorse Flock Finder or potHole.</div>`].join("");
}

const STYLE = "https://tiles.openfreemap.org/styles/liberty";
const EMPTY: GeoJSON.FeatureCollection = { type: "FeatureCollection", features: [] };
// A filter no state matches (MapLibre wants a property comparison, not a constant one).
const NO_STATE: ["==", ["get", string], string] = ["==", ["get", "stusps"], ""];

/** [[west, south], [east, north]] of a geometry, or null when it has no coordinates. */
function bounds(g: GeoJSON.Geometry): [[number, number], [number, number]] | null {
  let w = Infinity, s = Infinity, e = -Infinity, n = -Infinity;
  const walk = (c: unknown): void => {
    if (Array.isArray(c) && typeof c[0] === "number") {
      const [x, y] = c as number[];
      w = Math.min(w, x); e = Math.max(e, x); s = Math.min(s, y); n = Math.max(n, y);
    } else if (Array.isArray(c)) c.forEach(walk);
  };
  if (g.type === "GeometryCollection") g.geometries.forEach((x) => walk("coordinates" in x ? x.coordinates : []));
  else walk(g.coordinates);
  return Number.isFinite(w) ? [[w, s], [e, n]] : null;
}

const esc = (s: unknown) =>
  String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);


function popupHtml(s: MapStore): string {
  const d = s.details;
  const lines: string[] = [`<strong>${esc(s.name)}</strong>`];
  if (d) {
    lines.push(`<div class="pp-sub">${esc([d.address, d.city].filter(Boolean).join(", "))}</div>`);
    lines.push(`<div class="${d.openNow ? "pp-open" : "pp-sub"}">${esc(d.status)}${d.licenseType ? ` · ${esc(d.licenseType)}` : ""}</div>`);
    const dist = [`${d.miles} mi`, d.driveMin !== null ? `${Math.round(d.driveMin)} min drive` : null].filter(Boolean).join(" · ");
    lines.push(`<div class="pp-sub">${esc(dist)}${d.matches ? ` · ${d.matches} matching prices` : ""}</div>`);
    if (s.label) lines.push(`<div>Best: <b>${esc(s.label)}</b></div>`);
    if (d.services?.length) lines.push(`<div class="pp-sub">${esc(d.services.join(", "))}</div>`);
    if (d.paidPlacement) lines.push(`<div class="pp-paid">Paid listing (${esc(d.paidPlacement)}) — not ranked higher</div>`);
    for (const deal of d.deals.slice(0, 3)) {
      const soon = endingSoon(deal);
      lines.push(`<div class="pp-deal">${esc(deal.title)}${soon ? ` <b>(${esc(soon)})</b>` : ""}</div>`);
    }
    if (d.licenseNumber) lines.push(`<div class="pp-sub">License ${esc(d.licenseNumber)}</div>`);
  }
  lines.push(`<div class="pp-actions">
    <a href="${navigateUrl(s.lat, s.lon)}" target="_blank" rel="noreferrer">Navigate</a>
    <button data-action="items" data-id="${s.id}">Its prices</button>
    <button data-action="only" data-id="${s.id}">Only this store</button>
    <button data-action="hide" data-id="${s.id}">Hide store</button></div>`);
  return lines.join("");
}

export default function AreaMap(p: Props) {
  const box = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MlMap | null>(null);
  const drawRef = useRef<TerraDraw | null>(null);
  const popupRef = useRef<Popup | null>(null);
  const cameraSeq = useRef(0);
  const resizeRef = useRef<ResizeObserver | null>(null);
  const [loaded, setLoaded] = useState(false);
  // Latest props for the handlers registered once at start-up.
  const live = useRef(p);
  useEffect(() => {
    live.current = p;
  });

  // Create the map and the drawing tools once.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      // maplibre-gl 6 has no default export; the module itself holds Map, Popup and the rest. Its background worker
      // (vector tiles, GeoJSON, the drawing tools' shapes) is its own file, which the bundle doesn't place next to
      // maplibre's code, so the page tells it where the built copy is.
      const maplibregl = await import("maplibre-gl");
      maplibregl.setWorkerUrl((await import("maplibre-gl/dist/maplibre-gl-worker.mjs?url")).default);
      const td = await import("terra-draw");
      const { TerraDrawMapLibreGLAdapter } = await import("terra-draw-maplibre-gl-adapter");
      if (cancelled || !box.current) return;

      const map = new maplibregl.Map({
        container: box.current, style: STYLE, center: [-96, 38], zoom: 3.6, hash: true,
        attributionControl: { compact: true },
      });
      map.addControl(new maplibregl.NavigationControl(), "top-right");
      map.addControl(new maplibregl.ScaleControl({ unit: "imperial" }), "bottom-left");
      mapRef.current = map;
      // Labels in Latin letters only. The style adds a second line in a place's own script, and the font server has
      // no letters for some (the Osage Nation's, near Miami, OK), so those lines were blank and their font files 404s.
      map.on("style.load", () => {
        for (const layer of map.getStyle().layers ?? []) {
          if (layer.type !== "symbol" || !JSON.stringify(layer.layout?.["text-field"] ?? "").includes("name:nonlatin")) continue;
          map.setLayoutProperty(layer.id, "text-field", ["coalesce", ["get", "name:latin"], ["get", "name_en"], ["get", "name"]]);
        }
      });
      // Redraw when the map's box changes size (switching back to the Search screen, phone rotation).
      resizeRef.current = new ResizeObserver(() => map.resize());
      resizeRef.current.observe(box.current);

      map.on("load", () => {
        // State borders (bold), the locked state outlined in green, everything outside it dimmed. Under the
        // map's labels, so place names stay readable.
        const labels = map.getStyle().layers?.find((l) => l.type === "symbol")?.id;
        map.addSource("states", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "states-dim", type: "fill", source: "states", filter: NO_STATE,
          paint: { "fill-color": "#1b1f24", "fill-opacity": 0.22 } }, labels);
        map.addLayer({ id: "states-line", type: "line", source: "states",
          paint: { "line-color": "#3a3f45", "line-width": ["interpolate", ["linear"], ["zoom"], 3, 1.2, 8, 2.5] } }, labels);
        map.addLayer({ id: "states-locked", type: "line", source: "states", filter: NO_STATE,
          paint: { "line-color": "#1f4d33", "line-width": ["interpolate", ["linear"], ["zoom"], 3, 2.5, 8, 4.5] } }, labels);
        map.addSource("search-area", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "search-area-fill", type: "fill", source: "search-area",
          paint: { "fill-color": "#2f7d4f", "fill-opacity": 0.1 } });
        map.addLayer({ id: "search-area-line", type: "line", source: "search-area",
          paint: { "line-color": "#2f7d4f", "line-width": 2 } });
        map.addSource("preview-area", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "preview-area-line", type: "line", source: "preview-area",
          paint: { "line-color": "#7c3aed", "line-width": 2, "line-dasharray": [2, 2] } });

        // Areas loading (PLAN-SCALE.md step 5): orange, dashed while waiting, solid while refreshing.
        map.addSource("loading-areas", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "loading-areas-fill", type: "fill", source: "loading-areas",
          paint: { "fill-color": "#ea580c", "fill-opacity": ["case", ["get", "running"], 0.12, 0.05] } });
        map.addLayer({ id: "loading-areas-line", type: "line", source: "loading-areas",
          paint: { "line-color": "#ea580c", "line-width": 2, "line-dasharray": [3, 2] } });

        // Store pins, grouped into counted circles when zoomed out.
        map.addSource("stores", { type: "geojson", data: EMPTY, cluster: true, clusterRadius: 38, clusterMaxZoom: 11 });
        map.addLayer({ id: "store-clusters", type: "circle", source: "stores", filter: ["has", "point_count"],
          paint: {
            "circle-color": "#475569", "circle-opacity": 0.85, "circle-stroke-color": "#fff", "circle-stroke-width": 2,
            "circle-radius": ["step", ["get", "point_count"], 13, 10, 17, 30, 22],
          } });
        map.addLayer({ id: "store-cluster-count", type: "symbol", source: "stores", filter: ["has", "point_count"],
          layout: { "text-field": ["get", "point_count_abbreviated"], "text-size": 12, "text-font": ["Noto Sans Bold"] },
          paint: { "text-color": "#fff" } });
        map.addLayer({ id: "stores", type: "circle", source: "stores", filter: ["!", ["has", "point_count"]],
          paint: {
            "circle-radius": 7, "circle-color": ["coalesce", ["get", "color"], "#c2410c"],
            "circle-stroke-color": "#fff", "circle-stroke-width": 1.5,
          } });
        map.addLayer({ id: "store-labels", type: "symbol", source: "stores", minzoom: 10,
          filter: ["all", ["!", ["has", "point_count"]], ["has", "label"]],
          layout: {
            "text-field": ["get", "label"], "text-size": 11, "text-font": ["Noto Sans Bold"],
            "text-offset": [0, 1.3], "text-anchor": "top",
          },
          paint: { "text-color": "#1f2937", "text-halo-color": "#fff", "text-halo-width": 1.5 } });

        // Trip route, numbered stops, the starting point and your location.
        map.addSource("route", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "route", type: "line", source: "route",
          layout: { "line-cap": "round", "line-join": "round" },
          paint: { "line-color": "#1d4ed8", "line-width": 4, "line-opacity": 0.8 } });
        map.addSource("route-stops", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "route-stops", type: "circle", source: "route-stops",
          paint: { "circle-radius": 10, "circle-color": "#1d4ed8", "circle-stroke-color": "#fff", "circle-stroke-width": 2 } });
        map.addLayer({ id: "route-stop-labels", type: "symbol", source: "route-stops",
          layout: { "text-field": ["get", "label"], "text-size": 12, "text-font": ["Noto Sans Bold"], "text-allow-overlap": true },
          paint: { "text-color": "#fff" } });
        map.addSource("trip-start", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "trip-start", type: "circle", source: "trip-start",
          paint: { "circle-radius": 8, "circle-color": "#15803d", "circle-stroke-color": "#fff", "circle-stroke-width": 2 } });
        map.addSource("my-location", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "my-location", type: "circle", source: "my-location",
          paint: { "circle-radius": 7, "circle-color": "#2563eb", "circle-stroke-color": "#fff", "circle-stroke-width": 3 } });

        // Street cameras (off by default): the way they face as cones, under the points.
        map.addSource("camera-cones", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "camera-cones", type: "fill", source: "camera-cones",
          paint: { "fill-color": ["match", ["get", "kind"], "ALPR", "#c62828", "#555b63"], "fill-opacity": 0.25 } });
        map.addSource("cameras", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "cameras", type: "circle", source: "cameras",
          paint: { "circle-radius": ["interpolate", ["linear"], ["zoom"], 10, 3, 15, 6],
            "circle-color": ["match", ["get", "kind"], "ALPR", "#c62828", "#555b63"],
            "circle-stroke-color": "#fff", "circle-stroke-width": 1.5 } });
        // Suspected Flock spots (Flock Finder): orange rings, so they read as unconfirmed.
        map.addSource("suspected-cameras", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "suspected-cameras", type: "circle", source: "suspected-cameras",
          paint: { "circle-radius": ["interpolate", ["linear"], ["zoom"], 10, 3, 15, 6], "circle-color": "rgba(0,0,0,0)",
            "circle-stroke-color": "#ea580c", "circle-stroke-width": 2 } });
        // Cameras along the planned route, at any zoom.
        map.addSource("route-cameras", { type: "geojson", data: EMPTY });
        map.addLayer({ id: "route-cameras", type: "circle", source: "route-cameras",
          paint: { "circle-radius": 6,
            "circle-color": ["match", ["get", "kind"], "ALPR", "#c62828", "suspected", "rgba(0,0,0,0)", "#555b63"],
            "circle-stroke-color": ["match", ["get", "kind"], "suspected", "#ea580c", "#fff"],
            "circle-stroke-width": ["match", ["get", "kind"], "suspected", 2.5, 1.5] } });
        const showPopup = (lat: number, lon: number, html: string) => {
          popupRef.current?.remove();
          popupRef.current = new maplibregl.Popup({ maxWidth: "260px" }).setLngLat([lon, lat]).setHTML(html).addTo(map);
        };
        for (const layer of ["cameras", "route-cameras", "suspected-cameras"]) {
          map.on("click", layer, (e) => {
            const f = e.features?.[0];
            if (!f) return;
            if (f.properties.suspected) {
              const c = JSON.parse(f.properties.suspected as string) as Suspected;
              showPopup(c.lat, c.lon, suspectedHtml(c));
            } else {
              const c = JSON.parse(f.properties.camera as string) as Camera;
              showPopup(c.lat, c.lon, cameraHtml(c));
            }
          });
        }

        map.on("click", (e) => {
          const { pickingStart, onPickStart } = live.current;
          if (pickingStart && onPickStart) onPickStart({ lat: e.lngLat.lat, lon: e.lngLat.lng });
        });
        map.on("click", "store-clusters", async (e) => {
          const f = e.features?.[0];
          if (!f) return;
          const src = map.getSource("stores") as GeoJSONSource;
          const zoom = await src.getClusterExpansionZoom(f.properties.cluster_id as number);
          map.easeTo({ center: (f.geometry as GeoJSON.Point).coordinates as [number, number], zoom });
        });
        // Store details only while looking (not while drawing), so a click doesn't do two things.
        map.on("click", "stores", (e) => {
          if (live.current.mode !== "browse" && live.current.mode !== "select") return;
          const f = e.features?.[0];
          if (!f) return;
          const s = live.current.stores.find((x) => x.id === f.properties.id);
          if (!s) return;
          popupRef.current?.remove();
          popupRef.current = new maplibregl.Popup({ maxWidth: "300px" })
            .setLngLat([s.lon, s.lat]).setHTML(popupHtml(s)).addTo(map);
          popupRef.current.getElement().addEventListener("click", (ev) => {
            const btn = (ev.target as HTMLElement).closest("button[data-action]") as HTMLButtonElement | null;
            if (!btn) return;
            live.current.onStoreAction?.(btn.dataset.action as StoreAction, Number(btn.dataset.id));
            popupRef.current?.remove();
          });
        });
        for (const layer of ["stores", "store-clusters"]) {
          map.on("mouseenter", layer, () => { if (live.current.mode === "browse") map.getCanvas().style.cursor = "pointer"; });
          map.on("mouseleave", layer, () => { if (live.current.mode === "browse") map.getCanvas().style.cursor = ""; });
        }
        map.on("moveend", () => {
          const b = map.getBounds();
          live.current.onBounds?.([b.getWest(), b.getSouth(), b.getEast(), b.getNorth()]);
          void loadCameras(map, live, cameraSeq);
        });

        // Shapes may not cross themselves. Any size is fine (Joseph, 2026-10-20: "dont limit the search range ... we
        // should be able to search everywhere that has a saved menu"; it was 20,000 square miles).
        const validate = (feature: Parameters<typeof td.ValidateNotSelfIntersecting>[0], updateType: string) => {
          if (updateType !== "finish" && updateType !== "commit") return { valid: true };
          const crossing = td.ValidateNotSelfIntersecting(feature);
          if (!crossing.valid && updateType === "finish") {
            live.current.onInvalid?.("That shape crosses itself. Draw it again without crossing lines.");
          }
          return crossing;
        };
        const draw = new td.TerraDraw({
          adapter: new TerraDrawMapLibreGLAdapter({ map }),
          modes: [
            new td.TerraDrawPointMode(),
            new td.TerraDrawPolygonMode({ validation: (f, { updateType }) => validate(f, updateType) }),
            new td.TerraDrawFreehandMode({
              autoClose: true, smoothing: 0.6, minDistance: 12, drawInteraction: "click-move-or-drag",
              validation: (f, { updateType }) => validate(f, updateType),
            }),
            new td.TerraDrawSelectMode({
              flags: {
                polygon: { feature: { draggable: true, coordinates: {
                  midpoints: { draggable: true }, draggable: true, deletable: true, resizable: "center",
                } } },
                freehand: { feature: { draggable: true, coordinates: { draggable: true, deletable: true, resizable: "center" } } },
                point: { feature: { draggable: true } },
              },
            }),
          ],
          undoRedo: {
            modeLevel: new td.TerraDrawModeUndoRedo(),
            sessionLevel: new td.TerraDrawSessionUndoRedo(),
            keyboardShortcuts: new td.TerraDrawUndoRedoKeyboardShortcuts(),
          },
        });
        draw.start();
        draw.setMode(live.current.mode === "browse" ? "static" : live.current.mode);

        const emitShapes = () => {
          // Not the shape being drawn, nor Freehand's and Shape's "close here" dot (it counted as a pin).
          const shapes = draw.getSnapshot()
            .filter((f) => !f.properties.currentlyDrawing && !f.properties.closingPoint)
            .map((f) => f.geometry)
            .filter((g) => g.type === "Point" || g.type === "Polygon") as AreaGeometry[];
          live.current.onShapes(shapes);
        };
        draw.on("finish", (id) => {
          // One area at a time unless "several areas" is on.
          if (!live.current.multi) {
            const others = draw.getSnapshot().map((f) => f.id!).filter((x) => x !== id);
            if (others.length) draw.removeFeatures(others);
          }
          emitShapes();
          live.current.onDrawing?.(areaStats(draw.getSnapshotFeature(id)?.geometry as GeoJSON.Geometry ?? null));
          // A finished pin or shape stays put: the map goes back to moving only, so the next touch can't start a new
          // shape over it or move it (Joseph, 2026-10-20). Edit changes it.
          live.current.onFinished?.();
        });
        let changeTimer: ReturnType<typeof setTimeout> | null = null;
        draw.on("change", (ids, type) => {
          const f = ids.length ? draw.getSnapshotFeature(ids[ids.length - 1]) : undefined;
          if (f && (f.geometry.type === "Polygon")) live.current.onDrawing?.(areaStats(f.geometry as GeoJSON.Geometry));
          // Edits, deletes, undo and redo change the shapes without a "finish".
          if (type !== "styling") {
            if (changeTimer) clearTimeout(changeTimer);
            changeTimer = setTimeout(emitShapes, 250);
          }
        });
        draw.on("history", (h) => live.current.onHistory?.(h.undoSize > 0, h.redoSize > 0));
        drawRef.current = draw;
        setLoaded(true);
      });
    })();
    return () => {
      cancelled = true;
      resizeRef.current?.disconnect();
      drawRef.current?.stop();
      mapRef.current?.remove();
    };
  }, []);

  // The camera layer follows the view while it's on.
  useEffect(() => {
    if (loaded && mapRef.current) void loadCameras(mapRef.current, live, cameraSeq);
  }, [p.showCameras, loaded]);

  // State outlines, once (they're only reloaded with the page).
  useEffect(() => {
    if (!loaded) return;
    api<GeoJSON.FeatureCollection>("/api/states")
      .then((fc) => (mapRef.current?.getSource("states") as GeoJSONSource | undefined)?.setData(fc))
      .catch(() => undefined); // no outlines loaded yet: the map works without them
  }, [loaded]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    const st = (p.lockedState ?? "").toUpperCase();
    map.setFilter("states-dim", st ? ["!=", ["get", "stusps"], st] : NO_STATE);
    map.setFilter("states-locked", st ? ["==", ["get", "stusps"], st] : NO_STATE);
  }, [p.lockedState, loaded]);

  // Drawing pauses while the next click is choosing the trip start, and in "browse".
  useEffect(() => {
    const draw = drawRef.current;
    if (!draw || !loaded) return;
    draw.setMode(p.pickingStart || p.mode === "browse" ? "static" : p.mode);
    if (mapRef.current) mapRef.current.getCanvas().style.cursor = p.pickingStart ? "crosshair" : "";
  }, [p.mode, p.pickingStart, loaded]);

  useEffect(() => {
    if (p.clearSignal === 0) return;
    drawRef.current?.clear();
    p.onShapes([]);
    p.onDrawing?.(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.clearSignal]);

  useEffect(() => {
    if (p.undoSignal) drawRef.current?.undo();
  }, [p.undoSignal]);
  useEffect(() => {
    if (p.redoSignal) drawRef.current?.redo();
  }, [p.redoSignal]);

  // Put shapes back (from a shared link or a saved search).
  useEffect(() => {
    const draw = drawRef.current;
    if (!draw || !loaded || !p.loadShapes) return;
    draw.clear();
    const results = draw.addFeatures(p.loadShapes.shapes.map((g) => ({
      id: crypto.randomUUID(),
      type: "Feature" as const,
      geometry: roundShape(g),
      properties: { mode: g.type === "Point" ? "point" : "polygon" },
    })));
    const bad = results.filter((r) => !r.valid);
    if (bad.length) p.onInvalid?.(`${bad.length} saved shape(s) could not be shown: ${bad[0].reason ?? "invalid"}`);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.loadShapes?.n, loaded]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    (map.getSource("route") as GeoJSONSource | undefined)?.setData(
      p.route ? { type: "Feature", properties: {}, geometry: p.route } : EMPTY);
    (map.getSource("route-stops") as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: (p.routeStops ?? []).map((s) => ({
        type: "Feature", properties: { label: s.label }, geometry: { type: "Point", coordinates: [s.lon, s.lat] },
      })),
    });
    const b = p.route ? bounds(p.route) : null;
    if (b) map.fitBounds(b, { padding: 60, maxZoom: 13 });
  }, [p.route, p.routeStops, loaded]);

  // Cameras along the planned route.
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    const r = p.routeCameras;
    (map.getSource("route-cameras") as GeoJSONSource | undefined)?.setData(!r ? EMPTY : {
      type: "FeatureCollection", features: [
        ...r.cameras.map((c) => ({ type: "Feature" as const, properties: { kind: c.kind, camera: JSON.stringify(c) },
          geometry: { type: "Point" as const, coordinates: [c.lon, c.lat] } })),
        ...r.suspected.map((c) => ({ type: "Feature" as const, properties: { kind: "suspected", suspected: JSON.stringify(c) },
          geometry: { type: "Point" as const, coordinates: [c.lon, c.lat] } })),
      ] });
  }, [p.routeCameras, loaded]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    const pt = (x: { lat: number; lon: number } | null | undefined): GeoJSON.Feature | GeoJSON.FeatureCollection =>
      x ? { type: "Feature", properties: {}, geometry: { type: "Point", coordinates: [x.lon, x.lat] } } : EMPTY;
    (map.getSource("trip-start") as GeoJSONSource | undefined)?.setData(pt(p.start));
    (map.getSource("my-location") as GeoJSONSource | undefined)?.setData(pt(p.myLocation));
  }, [p.start, p.myLocation, loaded]);

  // The search area the server actually used (shapes + travel, cut to the state).
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    (map.getSource("search-area") as GeoJSONSource | undefined)?.setData(
      p.searchArea ? { type: "Feature", properties: {}, geometry: p.searchArea } : EMPTY);
    const b = p.searchArea ? bounds(p.searchArea) : null;
    if (b) map.fitBounds(b, { padding: 40, maxZoom: 13 });
  }, [p.searchArea, loaded]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    (map.getSource("preview-area") as GeoJSONSource | undefined)?.setData(
      p.previewArea ? { type: "Feature", properties: {}, geometry: p.previewArea } : EMPTY);
  }, [p.previewArea, loaded]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    (map.getSource("loading-areas") as GeoJSONSource | undefined)?.setData(p.loadingAreas ?? EMPTY);
  }, [p.loadingAreas, loaded]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded) return;
    (map.getSource("stores") as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: p.stores.map((s) => ({
        type: "Feature",
        properties: { id: s.id, name: s.name, ...(s.color ? { color: s.color } : {}), ...(s.label ? { label: s.label } : {}) },
        geometry: { type: "Point", coordinates: [s.lon, s.lat] },
      })),
    });
  }, [p.stores, loaded]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !loaded || !p.flyTo) return;
    if (p.flyTo.bbox) map.fitBounds([[p.flyTo.bbox[0], p.flyTo.bbox[1]], [p.flyTo.bbox[2], p.flyTo.bbox[3]]], { padding: 30, maxZoom: 13 });
    else map.flyTo({ center: [p.flyTo.lon, p.flyTo.lat], zoom: p.flyTo.zoom ?? 11 });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.flyTo?.n, loaded]);

  return <div ref={box} style={{ width: "100%", height: "100%" }} />;
}
