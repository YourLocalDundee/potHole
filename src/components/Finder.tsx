"use client";

import dynamic from "next/dynamic";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { AreaGeometry, Camera, DrawMode, MapStore, RouteStop, StoreAction, Suspected } from "./AreaMap";
import { osmEditUrl } from "@/lib/place";
import CartPanel from "./CartPanel";
import ResultsTable from "./ResultsTable";
import { DealsList } from "./DealsList";
import { keepAreaOffline } from "./OfflineAreas";
import { limitFor, medicalOnlyNote, overLimit, type Buyer } from "@/lib/limits";
import ProductPanel from "./ProductPanel";
import { STATES } from "@/lib/states";
import { CONCENTRATE_FORM_NAMES, STRAIN_TYPES, VAPE_FORM_NAMES } from "@/lib/normalize";
import { DEAL_KIND_LABELS, type DealKind } from "@/lib/deals";
import { api, isNativeApp } from "@/lib/api";
import { findPlaces, type Place } from "@/lib/place";
import { loadPrefs, type Prefs } from "@/lib/prefs";
import { parseQuery } from "@/lib/query-text";
import {
  decodeState, encodeState, INITIAL, PRODUCT_TYPES, SIZES, toBody, type SearchState,
} from "@/lib/search-state";
import type { Facet, SearchResult } from "@/lib/search-types";
import { ago, csv, download, money, priceColor } from "./ui";
import styles from "./App.module.css";

const AreaMap = dynamic(() => import("./AreaMap"), { ssr: false });

const FORMS: Record<string, string[]> = { Concentrates: CONCENTRATE_FORM_NAMES, "Vape Pens": VAPE_FORM_NAMES };
const SORTS: [string, string][] = [
  ["price_per_g", "Price per gram"], ["price", "Price"], ["after_tax", "Price after tax"],
  ["price_per_100mg_thc", "Price per 100 mg THC"], ["deal_score", "Most under the typical price"], ["distance", "Distance"],
  ["drive", "Drive time"], ["price_then_distance", "Price, then distance"], ["distance_then_price", "Distance, then price"],
  ["store", "Store"], ["product", "Product name"], ["size", "Size"], ["thc", "THC"], ["source", "Source"],
];

const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);

/** A search request to load from the Saved screen. */
export interface LoadRequest { state: SearchState; run: boolean; n: number }

// The phone app's last search. Android restarts the app's page when it was closed in the background
// (say while Maps was navigating) or the text size changes, and the page address is lost then.
const LAST_SEARCH = "pothole.lastSearch";

/** The search in the page address (?s=...), when the page was opened from a shared link; in the phone app, the last search. */
function fromAddress(): SearchState | null {
  let text = new URLSearchParams(window.location.search).get("s");
  if (!text && isNativeApp()) {
    try {
      text = localStorage.getItem(LAST_SEARCH);
    } catch {
      // storage unavailable
    }
  }
  return text ? decodeState(text) : null;
}

/** A fold inside Products (Joseph: keep the side panel neat): closed by default, and the closed header says how
 * many of its filters are set. */
function Fold({ title, count, children }: { title: string; count: number; children: React.ReactNode }) {
  return (
    <details className={styles.fold}>
      <summary>{title}{count > 0 ? ` (${count})` : ""}</summary>
      {children}
    </details>
  );
}

/** The middle of the drawn shapes (the box around their points), for "closest store" on a product page. */
function shapesCenter(shapes: AreaGeometry[]): { lat: number; lon: number } | null {
  const pts: number[][] = [];
  const walk = (c: unknown) => {
    if (Array.isArray(c) && typeof c[0] === "number") pts.push(c as number[]);
    else if (Array.isArray(c)) c.forEach(walk);
  };
  for (const g of shapes) walk("coordinates" in g ? g.coordinates : []);
  if (!pts.length) return null;
  const lons = pts.map((p) => p[0]), lats = pts.map((p) => p[1]);
  return { lat: (Math.min(...lats) + Math.max(...lats)) / 2, lon: (Math.min(...lons) + Math.max(...lons)) / 2 };
}

export default function Finder({ load, onSaved }: { load: LoadRequest | null; onSaved: () => void }) {
  const [initial] = useState(fromAddress);
  const [s, setS] = useState<SearchState>(initial ?? INITIAL);
  const set = (patch: Partial<SearchState>) => setS((x) => ({ ...x, ...patch }));
  const [prefs, setPrefs] = useState<Prefs>(() => loadPrefs());
  // With an area already there (a link or the last search), the map starts out only moving: nothing changes the area
  // until Pin, Shape, Freehand or Edit is pressed (Joseph, 2026-10-20).
  const [mode, setMode] = useState<DrawMode>(() => (initial?.shapes.length ? "browse" : "point"));
  const [multi, setMulti] = useState(false);
  const [signals, setSignals] = useState({ clear: 0, undo: 0, redo: 0 });
  const [history, setHistory] = useState({ undo: false, redo: false });
  const [drawing, setDrawing] = useState<{ sqMi: number; radiusMi: number } | null>(null);
  const [loadShapes, setLoadShapes] = useState<{ shapes: AreaGeometry[]; n: number } | null>(
    initial?.shapes.length ? { shapes: initial.shapes, n: 1 } : null);
  const [prevLoad, setPrevLoad] = useState<LoadRequest | null>(null);
  const [preview, setPreview] = useState<{ area: GeoJSON.Geometry | null; sqMi: number; stores: number } | null>(null);
  const [flyTo, setFlyTo] = useState<{ lat: number; lon: number; zoom?: number; bbox?: [number, number, number, number]; n: number } | null>(null);
  const [myLocation, setMyLocation] = useState<{ lat: number; lon: number } | null>(null);
  const [placeText, setPlaceText] = useState("");
  const [places, setPlaces] = useState<Place[]>([]);
  // The place text after picking a place: shown in the box, not searched again.
  const [pickedPlace, setPickedPlace] = useState<string | null>(null);
  const [quick, setQuick] = useState("");
  // The free text last put into the filters: Search applies the box again only when it changed.
  const [appliedQuick, setAppliedQuick] = useState("");
  const [suggestions, setSuggestions] = useState<{ kind: string; value: string }[]>([]);
  const [tripStart, setTripStart] = useState<{ lat: number; lon: number } | null>(null);
  const [pickingStart, setPickingStart] = useState(false);
  // The map's camera layer, remembered on this device (off by default).
  const [showCameras, setShowCameras] = useState(() => {
    try { return typeof window !== "undefined" && localStorage.getItem("pothole.cameras") === "1"; } catch { return false; }
  });
  const [cameraNote, setCameraNote] = useState<string | null>(null);
  const toggleCameras = (on: boolean) => {
    setShowCameras(on);
    try { localStorage.setItem("pothole.cameras", on ? "1" : "0"); } catch { /* not remembered */ }
  };
  const [route, setRoute] = useState<{ line: GeoJSON.LineString | null; stops: RouteStop[] }>({ line: null, stops: [] });
  // Cameras along the planned route, while the camera option is on (Joseph, 2026-10-18).
  const [routeCameras, setRouteCameras] = useState<{ cameras: Camera[]; suspected: Suspected[] } | null>(null);
  const [routeCameraNote, setRouteCameraNote] = useState<string | null>(null);
  useEffect(() => {
    if (!showCameras || !route.line) return;
    let stop = false;
    api<{ cameras: Camera[]; suspected: Suspected[]; missing: number }>("/api/cameras", { body: { line: route.line.coordinates } })
      .then((r) => {
        if (stop) return;
        setRouteCameras(r);
        const plates = r.cameras.filter((c) => c.kind === "ALPR").length;
        setRouteCameraNote(`Along this route: ${plates} plate reader${plates === 1 ? "" : "s"}, ${r.cameras.length - plates} other camera${
          r.cameras.length - plates === 1 ? "" : "s"} and ${r.suspected.length} suspected Flock spot${r.suspected.length === 1 ? "" : "s"}, within 150 m (marked on the map at any zoom)${
          r.missing ? "; part of the route didn't load, try again in a minute" : ""}.`);
      })
      .catch((e) => { if (!stop) setRouteCameraNote(`Cameras along the route: ${(e as Error).message}`); });
    return () => { stop = true; };
  }, [showCameras, route.line]);
  const [result, setResult] = useState<SearchResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [loadingArea, setLoadingArea] = useState(false);
  // "Keep this area offline" on the phone (PLAN-NO-NODE.md "Phone backup").
  const [keeping, setKeeping] = useState(false);
  async function keepOffline() {
    if (!result) return;
    setKeeping(true);
    setError(null);
    try {
      const where = result.stores.find((x) => x.city)?.city ?? "Area";
      setNotice(await keepAreaOffline(`${where}, ${new Date().toLocaleDateString()}`, result.area));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setKeeping(false);
    }
  }
  // Areas asked for with "Load stores and menus here", followed until they've all run.
  const [watching, setWatching] = useState<number[]>([]);
  const [loadProgress, setLoadProgress] = useState<string | null>(null);
  // The watched areas' boxes, drawn on the map while they load; and a count of finished loads, to search again.
  const [loadingAreas, setLoadingAreas] = useState<GeoJSON.FeatureCollection | null>(null);
  // Searches again when a load the person asked for finishes (set once runSearch exists, below).
  const searchAgain = useRef<() => void>(() => {});
  useEffect(() => {
    if (!watching.length) return;
    let stop = false;
    const poll = async () => {
      try {
        const st = await api<{ areas: { id: number; source: string; args: unknown; last_run_at: string | null; requested_at?: string | null }[];
          runs: { source: string; args: unknown; status: string; stores_ok: number; stores_kept: number; stores_failed: number; stores_total: number }[] }>("/api/refresh");
        if (stop) return;
        const left = st.areas.filter((a) => watching.includes(a.id) && (a.requested_at || !a.last_run_at));
        // Several refreshes can run at once; this area's own first.
        const same = (x: unknown, y: unknown) => JSON.stringify(x) === JSON.stringify(y);
        const running = st.runs.filter((r) => r.status === "running");
        const run = running.find((r) => left.some((a) => a.source === r.source && same(a.args, r.args))) ?? running[0];
        // An area stays marked (requested_at) until its refresh has finished.
        if (!left.length) {
          setLoadProgress("Done loading this area. Its prices are in the results below.");
          setLoadingAreas(null);
          setWatching([]);
          searchAgain.current();
          return;
        }
        const boxes = left.flatMap((a) => {
          const b = String((a.args as { bbox?: string }).bbox ?? "").split(",").map(Number);
          if (b.length !== 4 || b.some((n) => !Number.isFinite(n))) return [];
          const [s1, w, n1, e] = b;
          return [{
            type: "Feature" as const,
            properties: { running: !!run && run.source === a.source && same(a.args, run.args) },
            geometry: { type: "Polygon" as const, coordinates: [[[w, s1], [e, s1], [e, n1], [w, n1], [w, s1]]] },
          }];
        });
        setLoadingAreas({ type: "FeatureCollection", features: boxes });
        const name = (src: string) => ({ dutchie: "Dutchie", weedmaps: "Weedmaps", jane: "Jane", leafly: "Leafly" } as Record<string, string>)[src] ?? src;
        const now = run ? `${name(run.source)}, ${run.stores_ok + run.stores_kept + run.stores_failed} of ${run.stores_total || "?"} stores` : "starting";
        setLoadProgress(`Loading: ${now}${left.length ? ` · ${left.length} of your area${left.length === 1 ? "" : "s"} still to load` : ""}. Big areas take hours; you can keep using potHole.`);
      } catch {
        // try again next time
      }
    };
    void poll();
    const t = setInterval(poll, 10000);
    return () => { stop = true; clearInterval(t); };
  }, [watching]);
  const [busy, setBusy] = useState(false);
  const [product, setProduct] = useState<{ id: number; tier: number } | null>(null);
  // The state's purchase limits under Size (PLAN-SCALE.md step 3): the chosen state, else the states of the stores found.
  const limitStates = s.state ? [s.state]
    : [...new Set((result?.stores ?? []).map((x) => x.state).filter((x): x is string => !!x))].slice(0, 3);
  const buyers: Buyer[] = s.license === "medical" ? ["medical"] : s.license === "recreational" ? ["recreational"] : ["recreational", "medical"];
  const limitLines = limitStates.flatMap((st) => buyers.map((b) => {
    const l = limitFor(st, b);
    if (l) return `${st} ${b === "medical" ? "medical card" : "recreational"}: ${l.text}${l.also ? `; also ${l.also}` : ""}.`;
    return b === "recreational" ? medicalOnlyNote(st) : null;
  })).filter((x): x is string => !!x);
  // One state and one buyer: sizes over its limit for every ticked type get marked.
  const sizeLimit = limitStates.length === 1
    ? limitFor(limitStates[0], buyers.length === 1 ? buyers[0] : limitFor(limitStates[0], "recreational") ? "recreational" : "medical")
    : null;
  // The results area shows the matching products, or every deal the area's stores offer.
  const [showDeals, setShowDeals] = useState(false);
  const [saving, setSaving] = useState<string | null>(null);
  const bounds = useRef<[number, number, number, number] | null>(null);
  const stateRef = useRef(s);
  useEffect(() => {
    stateRef.current = s;
  });

  useEffect(() => {
    const onPrefs = () => setPrefs(loadPrefs());
    window.addEventListener("pothole-prefs", onPrefs);
    return () => window.removeEventListener("pothole-prefs", onPrefs);
  }, []);

  const runSearch = useCallback(async (next?: SearchState): Promise<SearchResult | null> => {
    const st = next ?? stateRef.current;
    if (next) setS(next);
    if (!st.shapes.length) {
      setError("Drop a pin or draw an area on the map first.");
      return null;
    }
    setBusy(true);
    setError(null);
    try {
      const data = await api<SearchResult>("/api/search", { body: toBody(st, loadPrefs()) });
      setResult(data);
      setPreview(null);
      // Remember the search in the address so it can be shared or bookmarked.
      const url = new URL(window.location.href);
      url.searchParams.set("s", encodeState(st));
      window.history.replaceState(null, "", url);
      if (isNativeApp()) {
        try {
          localStorage.setItem(LAST_SEARCH, encodeState(st));
        } catch {
          // storage unavailable: the search isn't brought back after a restart
        }
      }
      // After a search the area stays put while the map is moved; Edit changes it.
      setMode("browse");
      return data;
    } catch (e) {
      setError((e as Error).message);
      return null;
    } finally {
      setBusy(false);
    }
  }, []);
  // A load the person asked for has finished: search again so its prices show (PLAN-SCALE.md step 5).
  useEffect(() => {
    searchAgain.current = () => void runSearch();
  }, [runSearch]);

  // A saved search from the Saved screen: put it on the screen now, run it right after.
  if (load && load !== prevLoad) {
    setPrevLoad(load);
    setS(load.state);
    setLoadShapes({ shapes: load.state.shapes, n: load.n });
  }
  // A shared link or a saved search runs as soon as the screen is up.
  useEffect(() => {
    const st = load?.run ? load.state : initial?.shapes.length ? initial : null;
    if (!st) return;
    const t = setTimeout(() => runSearch(st), 0);
    return () => clearTimeout(t);
  }, [load, initial, runSearch]);

  // Live preview of the area (travel distance and state cut) while the travel controls change.
  useEffect(() => {
    if (!s.shapes.length || s.travelMode === "nearest") return;
    const ctl = new AbortController();
    const t = setTimeout(() => {
      const b = toBody(s, prefs);
      api<{ area: GeoJSON.Geometry | null; areaSqMi: number; stores: number }>("/api/area", {
        body: { area: b.area, areas: b.areas, travelMiles: b.travelMiles, travelMinutes: b.travelMinutes, state: b.state },
        signal: ctl.signal,
      }).then((r) => setPreview({ area: r.area, sqMi: r.areaSqMi, stores: r.stores })).catch(() => undefined);
    }, s.travelMode === "minutes" ? 700 : 300);
    return () => { clearTimeout(t); ctl.abort(); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [s.shapes, s.travelMode, s.travelMiles, s.travelMinutes, s.state]);

  // Place search (city, address, ZIP).
  useEffect(() => {
    if (placeText.trim().length < 2 || placeText === pickedPlace) return;
    const ctl = new AbortController();
    const t = setTimeout(() => {
      const c = bounds.current;
      const near = c ? { lat: (c[1] + c[3]) / 2, lon: (c[0] + c[2]) / 2 } : undefined;
      findPlaces(placeText, near, ctl.signal).then(setPlaces).catch(() => undefined);
    }, 400);
    return () => { clearTimeout(t); ctl.abort(); };
  }, [placeText, pickedPlace]);

  // Type-ahead for the product box.
  useEffect(() => {
    const q = quick.trim();
    if (q.length < 2) return;
    const ctl = new AbortController();
    const t = setTimeout(() => {
      api<{ suggestions: { kind: string; value: string }[] }>(`/api/suggest?q=${encodeURIComponent(q)}`, { signal: ctl.signal })
        .then((r) => setSuggestions(r.suggestions)).catch(() => undefined);
    }, 250);
    return () => { clearTimeout(t); ctl.abort(); };
  }, [quick]);

  function goToPlace(p: Place, asPin: boolean) {
    setPlaces([]);
    setPickedPlace(p.label);
    setPlaceText(p.label);
    setFlyTo({ lat: p.lat, lon: p.lon, bbox: p.bbox, zoom: 11, n: Date.now() });
    if (asPin) {
      const shapes: AreaGeometry[] = [...(multi ? s.shapes : []), { type: "Point", coordinates: [p.lon, p.lat] }];
      set({ shapes });
      setLoadShapes({ shapes, n: Date.now() });
    }
  }

  function useMyLocation() {
    setError(null);
    if (!navigator.geolocation) {
      setError("This device can't share its location.");
      return;
    }
    navigator.geolocation.getCurrentPosition(
      (pos) => {
        const p = { lat: pos.coords.latitude, lon: pos.coords.longitude };
        setMyLocation(p);
        goToPlace({ label: "My location", ...p }, true);
      },
      (e) => setError(`Location not available: ${e.message}`),
      { enableHighAccuracy: true, timeout: 15000 },
    );
  }

  /**
   * Free text like "concentrate under $10/g" filled into the filters. Only what the text says changes; the picks it
   * doesn't mention stay, so Go with an empty box searches with the filters as they are.
   */
  async function applyQuick(text = quick) {
    setAppliedQuick(text);
    const p = parseQuery(text);
    const next: SearchState = {
      ...s,
      types: p.productTypes ?? s.types, forms: p.forms ?? s.forms, strains: p.strainTypes ?? s.strains,
      sizes: p.sizesG ?? s.sizes,
      maxPrice: p.maxPrice?.toString() ?? s.maxPrice, maxPricePerG: p.maxPricePerG?.toString() ?? s.maxPricePerG,
      minThc: p.minThcPct?.toString() ?? s.minThc, onSaleOnly: p.onSaleOnly || s.onSaleOnly, openNow: p.openNow || s.openNow,
      infused: p.infused ?? s.infused, services: p.services ?? s.services, text: p.text ?? "",
      flowerKinds: p.flowerKinds ?? s.flowerKinds, hideFlowerKinds: p.excludeFlowerKinds ?? s.hideFlowerKinds,
      tiers: p.tiers ?? s.tiers,
      sort: p.sort ?? s.sort,
    };
    setSuggestions([]);
    if (next.shapes.length) {
      const data = await runSearch(next);
      // Read as filters it found nothing: try the words as a product name instead ("infused sugar cones" took "sugar"
      // as a concentrate type, though "Sugar Cone" is a strain; 2026-10-20).
      const guessed = p.productTypes || p.forms || p.strainTypes || p.infused || p.flowerKinds || p.tiers;
      if (data && data.total.offers === 0 && guessed) {
        // As a name: package words like "infused" and "THC" are dropped, since listings often leave them out.
        const loose: SearchState = { ...s, text: text.replace(/\b(?:infused|thc|cbd)\b/gi, " ").replace(/\s+/g, " ").trim() };
        const probe = await api<SearchResult>("/api/search", { body: toBody(loose, loadPrefs(), 1) }).catch(() => null);
        if (probe && probe.total.offers > 0) {
          await runSearch(loose);
          setNotice(`Nothing matched "${text.trim()}" as filters, so these are products named like it.`);
        }
      }
    } else {
      setS(next);
      setError("Pick where first: search a city, use your location, or drop a pin on the map.");
    }
  }

  function storeAction(action: StoreAction, id: number) {
    const next = action === "hide"
      ? { ...s, excludeStoreIds: [...new Set([...s.excludeStoreIds, id])], storeIds: s.storeIds.filter((x) => x !== id) }
      : { ...s, storeIds: [id], excludeStoreIds: s.excludeStoreIds.filter((x) => x !== id) };
    runSearch(next);
  }

  async function saveSearch() {
    if (!saving?.trim()) return;
    try {
      await api("/api/saved", { body: { name: saving.trim(), query: toBody(s, prefs, 200) } });
      setSaving(null);
      setNotice("Saved. Set up alerts and digests for it on the Saved screen.");
      onSaved();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  // An area with no stores yet: pull its stores and menus from Weedmaps (the box around the search
  // area), and keep it refreshed like the areas on the Data screen.
  async function loadArea() {
    if (!result) return;
    const pts: number[][] = [];
    const walk = (c: unknown) => {
      if (Array.isArray(c) && typeof c[0] === "number") pts.push(c as number[]);
      else if (Array.isArray(c)) c.forEach(walk);
    };
    walk("coordinates" in result.area ? result.area.coordinates : []);
    if (!pts.length) return;
    const lons = pts.map((c) => c[0]), lats = pts.map((c) => c[1]);
    const bbox = [Math.min(...lats), Math.min(...lons), Math.max(...lats), Math.max(...lons)].map((n) => n.toFixed(4)).join(",");
    setLoadingArea(true);
    setError(null);
    try {
      // All four sources (Joseph: "four of them ... Dutchie, Weedmaps, Jane and Leafly"), in menu order: Dutchie's menus
      // are used first, then Weedmaps', Jane's and Leafly's for stores the others don't have.
      const ids: number[] = [];
      for (const source of ["dutchie", "weedmaps", "jane", "leafly"]) {
        ids.push((await api<{ id: number }>("/api/refresh", { body: { source, args: { bbox }, everyHours: 12 } })).id);
      }
      const r = await api<{ queued?: boolean }>("/api/refresh", { body: { areaIds: ids } });
      setNotice(r.queued
        ? "potHole is refreshing another area right now, so this one is queued and loads right after it (Dutchie, Weedmaps, Jane and Leafly). Progress shows below and on the Data screen."
        : "Loading this area's stores and menus from Dutchie, Weedmaps, Jane and Leafly (a few minutes for every 10 stores). Progress shows below and on the Data screen; the results update when it's done.");
      setWatching(ids);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoadingArea(false);
    }
  }

  async function share() {
    const url = window.location.href;
    try {
      if (navigator.share) await navigator.share({ title: "potHole search", url });
      else {
        await navigator.clipboard.writeText(url);
        setNotice("Link copied.");
      }
    } catch {
      setNotice(url);
    }
  }

  function exportCsv() {
    if (!result) return;
    download(`pothole-${new Date().toISOString().slice(0, 10)}.csv`, csv([
      ["store", "city", "miles", "drive_min", "product", "brand", "type", "form", "strain", "size_g", "label", "price",
        "menu_price", "was", "per_g", "per_100mg_thc", "after_tax", "thc", "thc_unit", "deal_score", "trust", "source",
        "fetched_at", "url", "notes"],
      ...result.items.map((i) => [
        i.storeName, i.city, i.miles, i.driveMin, i.name, i.brand, i.productType, i.form, i.strainType, i.weightG, i.label,
        i.effPrice, i.price, i.originalPrice, i.effPricePerG, i.effPricePer100mgThc, i.afterTax, i.thc, i.thcUnit,
        i.dealScore, i.confidence, i.source, i.fetchedAt, i.itemUrl, [...i.flags, ...i.autoFlags].join("; "),
      ]),
    ]));
  }

  // Pins colored by each store's cheapest matching price per gram.
  const mapStores: MapStore[] = useMemo(() => {
    if (!result) return [];
    const vals = result.stores.map((x) => x.bestPricePerG).filter((v): v is number => v !== null);
    const lo = Math.min(...vals), hi = Math.max(...vals);
    return result.stores.map((x) => ({
      id: x.id, name: x.name, lat: x.lat, lon: x.lon,
      color: x.matches ? priceColor(x.bestPricePerG, lo, hi) : "#9ca3af",
      label: x.bestPricePerG !== null ? `${money(x.bestPricePerG)}/g` : undefined,
      details: x,
    }));
  }, [result]);

  const showPreview = !!preview && s.shapes.length > 0 && s.travelMode !== "nearest";
  const facetCount = (list: Facet[] | undefined, v: string) => list?.find((f) => f.value === v)?.count;
  const f = result?.facets;
  const storeName = (id: number) => result?.stores.find((x) => x.id === id)?.name ?? `store ${id}`;
  const formTypes = Object.keys(FORMS).filter((t) => !s.types.length || s.types.includes(t));
  const shapesSummary = s.shapes.length
    ? `${s.shapes.filter((g) => g.type === "Point").length} pin(s), ${s.shapes.filter((g) => g.type === "Polygon").length} shape(s)`
    : "nothing yet";

  return (
    <div className={styles.page}>
      <aside className={styles.panel}>
        <div className={styles.searchBox}>
          <input aria-label="What are you looking for" placeholder='e.g. "live rosin 1g under 30" or a brand'
            value={quick} onChange={(e) => setQuick(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter") applyQuick(); }} />
          <button type="button" onClick={() => applyQuick()}>Go</button>
          {quick.trim().length >= 2 && suggestions.length > 0 && (
            <ul className={styles.dropdown}>
              {suggestions.map((x) => (
                <li key={`${x.kind}:${x.value}`}>
                  <button type="button" onClick={() => {
                    if (x.kind === "store") {
                      const st = result?.stores.find((r) => r.name === x.value);
                      setQuick("");
                      setSuggestions([]);
                      if (st) storeAction("only", st.id);
                      return;
                    }
                    if (x.kind === "brand") {
                      setQuick("");
                      setSuggestions([]);
                      const next = { ...s, brands: [x.value] };
                      if (next.shapes.length) runSearch(next); else setS(next);
                      return;
                    }
                    setQuick(x.value);
                    applyQuick(x.value);
                  }}>
                    <span className={styles.kind}>{x.kind}</span> {x.value}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <details className={styles.group} open>
          <summary>Where</summary>
          <div className={styles.searchBox}>
            <input aria-label="City, address or ZIP" placeholder="City, address or ZIP" value={placeText}
              onChange={(e) => setPlaceText(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter" && places[0]) goToPlace(places[0], true); }} />
            {placeText.trim().length >= 2 && placeText !== pickedPlace && places.length > 0 && (
              <ul className={styles.dropdown}>
                {places.map((p, i) => (
                  <li key={`${i}:${p.label}`}>
                    <button type="button" onClick={() => goToPlace(p, true)}>{p.label}</button>
                  </li>
                ))}
              </ul>
            )}
          </div>
          <div className={styles.row}>
            <button type="button" onClick={useMyLocation}>Use my location</button>
          </div>
          <div className={styles.row}>
            {/* No button lit means looking: store pins open their details. Clicking the lit button again goes back to it. */}
            {(["point", "polygon", "freehand", "select"] as DrawMode[]).map((m) => (
              <button key={m} type="button" className={mode === m ? styles.on : ""}
                onClick={() => setMode(mode === m ? "browse" : m)}>
                {{ point: "Pin", polygon: "Shape", freehand: "Freehand", select: "Edit" }[m as Exclude<DrawMode, "browse">]}
              </button>
            ))}
          </div>
          <div className={styles.row}>
            <button type="button" disabled={!history.undo} onClick={() => setSignals((x) => ({ ...x, undo: x.undo + 1 }))}>Undo</button>
            <button type="button" disabled={!history.redo} onClick={() => setSignals((x) => ({ ...x, redo: x.redo + 1 }))}>Redo</button>
            <button type="button" onClick={() => setSignals((x) => ({ ...x, clear: x.clear + 1 }))}>Clear</button>
            <label className={styles.inline}>
              <input type="checkbox" checked={multi} onChange={(e) => setMulti(e.target.checked)} /> Several areas
            </label>
          </div>
          <p className={styles.hint}>
            {mode === "point" && "Click the map to drop a pin."}
            {mode === "polygon" && "Click points, then click the first point to close the shape."}
            {mode === "freehand" && "Click (or press) and move to draw; it closes itself when you come back to the start."}
            {mode === "select" && "Click a shape to drag it, move its corners, or resize it. Delete removes a corner."}
            {mode === "browse" && s.shapes.length > 0 && "Your area stays put while you move the map. Press Edit to change it."}
            {mode === "browse" && "Click a store pin for its details. Pick Pin, Shape or Freehand to draw an area."}
            {" "}Area: {shapesSummary}.
            {drawing && ` Drawn shape: ${drawing.sqMi < 10 ? drawing.sqMi.toFixed(1) : Math.round(drawing.sqMi).toLocaleString()} sq mi (about ${drawing.radiusMi.toFixed(1)} mi across from the middle).`}
          </p>

          <div className={styles.segmented} role="group" aria-label="How far">
            {(["miles", "minutes", "nearest"] as const).map((m) => (
              <button key={m} type="button" className={s.travelMode === m ? styles.on : ""} onClick={() => set({ travelMode: m })}>
                {{ miles: "Miles", minutes: "Drive minutes", nearest: "Nearest stores" }[m]}
              </button>
            ))}
          </div>
          {s.travelMode === "miles" && (
            <label>Willing to travel: {s.travelMiles} mi
              <input type="range" min={0} max={100} step={1} value={s.travelMiles} onChange={(e) => set({ travelMiles: Number(e.target.value) })} />
            </label>
          )}
          {s.travelMode === "minutes" && (
            <label>Willing to drive: {s.travelMinutes} min
              <input type="range" min={5} max={120} step={5} value={s.travelMinutes} onChange={(e) => set({ travelMinutes: Number(e.target.value) })} />
            </label>
          )}
          {s.travelMode === "nearest" && (
            <label>Closest stores to the pin: {s.nearest}
              <input type="range" min={1} max={50} step={1} value={s.nearest} onChange={(e) => set({ nearest: Number(e.target.value) })} />
            </label>
          )}
          {showPreview && preview && <p className={styles.hint}>Area: {preview.sqMi.toLocaleString()} sq mi, {preview.stores} stores (dashed outline)</p>}
          <label>Stay inside state
            <select value={s.state} onChange={(e) => set({ state: e.target.value })}>
              <option value="">Any state</option>
              {STATES.map((x) => <option key={x.code} value={x.code}>{x.name}</option>)}
            </select>
          </label>
          <label className={styles.check}>
            <input type="checkbox" checked={showCameras} onChange={(e) => toggleCameras(e.target.checked)} />
            Show street cameras and plate readers on the map
          </label>
          {showCameras && cameraNote && <p className={styles.hint}>{cameraNote}</p>}
          {showCameras && route.line && routeCameraNote && <p className={styles.hint}>{routeCameraNote}</p>}
          {showCameras && (
            <p className={styles.hint}>
              Missing a camera, or one that&apos;s wrong?{" "}
              {/* Each person adds it under their own OpenStreetMap account; DeFlock's map and potHole's both read OpenStreetMap. */}
              <a href="https://www.openstreetmap.org/" target="_blank" rel="noreferrer" onClick={(e) => {
                // Opens the editor where the map is now.
                const b = bounds.current;
                if (!b) return;
                e.preventDefault();
                window.open(osmEditUrl((b[1] + b[3]) / 2, (b[0] + b[2]) / 2), "_blank", "noreferrer");
              }}>Add or fix it on OpenStreetMap</a> (free account). DeFlock and potHole both pick it up from there.
            </p>
          )}
          <label>Buying as
            <select value={s.license} onChange={(e) => set({ license: e.target.value })}>
              <option value="">Medical or recreational</option>
              <option value="medical">Medical card holder (recreational items too, marked R)</option>
              <option value="recreational">Recreational (no card)</option>
            </select>
          </label>
        </details>

        <details className={styles.group} open>
          <summary>Products</summary>
          <Fold title="Product type" count={s.types.length}>
            <div className={styles.chips}>
              {PRODUCT_TYPES.map((t) => (
                <label key={t} className={styles.chip}>
                  <input type="checkbox" checked={s.types.includes(t)} onChange={() => set({ types: toggle(s.types, t) })} />
                  {t}{facetCount(f?.productTypes, t) !== undefined && <span className={styles.count}>{facetCount(f?.productTypes, t)}</span>}
                </label>
              ))}
            </div>
          </Fold>
          <Fold title="Size" count={s.sizes.length}>
            <div className={styles.chips}>
              {SIZES.map((g) => (
                <label key={g} className={styles.chip}>
                  <input type="checkbox" checked={s.sizes.includes(g)} onChange={() => set({ sizes: toggle(s.sizes, g) })} />
                  {g} g{sizeLimit && s.types.length > 0 && s.types.every((t) => overLimit(sizeLimit, t, g, null)) && (
                    <span className={styles.sale} title={overLimit(sizeLimit, s.types[0], g, null) ?? ""}> over limit</span>
                  )}
                </label>
              ))}
            </div>
            {limitLines.map((l) => <p key={l} className={styles.hint}>{l}</p>)}
          </Fold>
          {(s.types.length === 0 || s.types.includes("Flower")) && (
            <Fold title="Flower kind" count={s.flowerKinds.length + s.hideFlowerKinds.length}>
              {/* The stores' own labels (Buds, Smalls, Ground, Infused) and shake or trim in the name. */}
              <div className={styles.chips}>
                {["Buds", "Smalls", "Flower", "Ground", "Shake", "Infused"].map((k) => {
                  const n = facetCount(f?.flowerKinds, k);
                  if (f && n === undefined && !s.flowerKinds.includes(k)) return null;
                  return (
                    <label key={k} className={styles.chip}>
                      <input type="checkbox" checked={s.flowerKinds.includes(k)}
                        onChange={() => set({ flowerKinds: toggle(s.flowerKinds, k) })} />
                      {k === "Flower" ? "Flower (no kind given)" : k === "Shake" ? "Shake / trim" : k}
                      {n !== undefined && <span className={styles.count}>{n}</span>}
                    </label>
                  );
                })}
              </div>
              <label className={styles.check}>
                <input type="checkbox" checked={s.hideFlowerKinds.includes("Shake") && s.hideFlowerKinds.includes("Ground")}
                  onChange={(e) => set({ hideFlowerKinds: e.target.checked ? ["Shake", "Ground"] : [] })} />
                Hide shake, trim and ground flower
              </label>
            </Fold>
          )}
          {((f?.tiers?.length ?? 0) > 0 || s.tiers.length > 0) && (
            <Fold title="Shelf" count={s.tiers.length}>
              {/* Only the words stores put in their own item names; items that don't say one aren't given one. */}
              <div className={styles.chips}>
                {[...new Set([...(f?.tiers ?? []).map((x) => x.value), ...s.tiers])].map((t) => (
                  <label key={t} className={styles.chip}>
                    <input type="checkbox" checked={s.tiers.includes(t)} onChange={() => set({ tiers: toggle(s.tiers, t) })} />
                    {t}{facetCount(f?.tiers, t) !== undefined && <span className={styles.count}>{facetCount(f?.tiers, t)}</span>}
                  </label>
                ))}
              </div>
            </Fold>
          )}
          {((f?.terpenes?.length ?? 0) > 0 || s.terpenes.length > 0) && (
            <Fold title="Terpenes" count={s.terpenes.length}>
              <div className={styles.chips}>
                {[...new Set([...(f?.terpenes ?? []).map((x) => x.value), ...s.terpenes])].map((t) => (
                  <label key={t} className={styles.chip}>
                    <input type="checkbox" checked={s.terpenes.includes(t)} onChange={() => set({ terpenes: toggle(s.terpenes, t) })} />
                    {t}{facetCount(f?.terpenes, t) !== undefined && <span className={styles.count}>{facetCount(f?.terpenes, t)}</span>}
                  </label>
                ))}
              </div>
            </Fold>
          )}
          {formTypes.map((type) => (
            <Fold key={type} title={type === "Concentrates" ? "Concentrate type" : "Vape type"}
              count={FORMS[type].filter((fm) => s.forms.includes(fm)).length}>
              <div className={styles.chips}>
                {FORMS[type].map((fm) => {
                  const n = facetCount(f?.forms, fm);
                  if (f && n === undefined && !s.forms.includes(fm)) return null; // nothing of this kind in the results
                  return (
                    <label key={fm} className={styles.chip}>
                      <input type="checkbox" checked={s.forms.includes(fm)} onChange={() => set({ forms: toggle(s.forms, fm) })} />
                      {fm}{n !== undefined && <span className={styles.count}>{n}</span>}
                    </label>
                  );
                })}
              </div>
            </Fold>
          ))}
          <Fold title="Strain type" count={s.strains.length}>
            <div className={styles.chips}>
              {STRAIN_TYPES.map((t) => (
                <label key={t} className={styles.chip}>
                  <input type="checkbox" checked={s.strains.includes(t)} onChange={() => set({ strains: toggle(s.strains, t) })} />
                  {t}{facetCount(f?.strainTypes, t) !== undefined && <span className={styles.count}>{facetCount(f?.strainTypes, t)}</span>}
                </label>
              ))}
            </div>
          </Fold>
          <Fold title="Infused" count={s.infused ? 1 : 0}>
            <label>Infused flower and pre-rolls
              <select value={s.infused} onChange={(e) => set({ infused: e.target.value })}>
                <option value="">Show all</option>
                <option value="only">Infused only</option>
                <option value="exclude">Hide infused</option>
              </select>
            </label>
          </Fold>
          <Fold title="Name, strain or brand" count={s.text.trim() ? 1 : 0}>
            <label>Name, strain or brand
              <input value={s.text} onChange={(e) => set({ text: e.target.value })} />
            </label>
          </Fold>
          <Fold title="Price and THC" count={[s.maxPrice, s.maxPricePerG, s.minThc].filter((v) => String(v).trim()).length}>
            <div className={styles.two}>
              <label>Max price
                <input type="number" min={0} step="0.01" inputMode="decimal" value={s.maxPrice} onChange={(e) => set({ maxPrice: e.target.value })} />
              </label>
              <label>Max $/gram
                <input type="number" min={0} step="0.01" inputMode="decimal" value={s.maxPricePerG} onChange={(e) => set({ maxPricePerG: e.target.value })} />
              </label>
            </div>
            <label>Min THC %
              <input type="number" min={0} max={100} inputMode="decimal" value={s.minThc} onChange={(e) => set({ minThc: e.target.value })} />
            </label>
          </Fold>
          <label className={styles.check}><input type="checkbox" checked={s.onSaleOnly} onChange={(e) => set({ onSaleOnly: e.target.checked })} /> On sale only</label>
          <label className={styles.check}><input type="checkbox" checked={s.openNow} onChange={(e) => set({ openNow: e.target.checked })} /> Open now</label>
          <label className={styles.check}><input type="checkbox" checked={s.hideFlagged} onChange={(e) => set({ hideFlagged: e.target.checked })} /> Hide prices with data problems</label>
        </details>

        <details className={styles.group}>
          <summary>Brands, stores and deals</summary>
          {f && f.brands.length > 0 && (
            <>
              <div className={styles.hint}>Brands (click to show only these)</div>
              <div className={styles.facetList}>
                {f.brands.slice(0, 40).map((b) => (
                  <span key={b.value} className={`${styles.facet} ${s.brands.includes(b.value) ? styles.on : ""}`}>
                    <button type="button" onClick={() => set({ brands: toggle(s.brands, b.value) })}>{b.value} <span className={styles.count}>{b.count}</span></button>
                    <button type="button" title="Hide this brand" onClick={() => set({ excludeBrands: [...new Set([...s.excludeBrands, b.value])] })}>×</button>
                  </span>
                ))}
              </div>
            </>
          )}
          {(s.brands.length > 0 || s.excludeBrands.length > 0) && (
            <p className={styles.hint}>
              {s.brands.length > 0 && <>Only: {s.brands.join(", ")} <button type="button" onClick={() => set({ brands: [] })}>clear</button> </>}
              {s.excludeBrands.length > 0 && <>Hidden: {s.excludeBrands.join(", ")} <button type="button" onClick={() => set({ excludeBrands: [] })}>show all</button></>}
            </p>
          )}
          {f && f.stores.length > 0 && (
            <>
              <div className={styles.hint}>Stores (click to show only these)</div>
              <div className={styles.facetList}>
                {f.stores.slice(0, 40).map((x) => {
                  const id = Number(x.value);
                  return (
                    <span key={x.value} className={`${styles.facet} ${s.storeIds.includes(id) ? styles.on : ""}`}>
                      <button type="button" onClick={() => set({ storeIds: toggle(s.storeIds, id) })}>{x.label} <span className={styles.count}>{x.count}</span></button>
                      <button type="button" title="Hide this store" onClick={() => set({ excludeStoreIds: [...new Set([...s.excludeStoreIds, id])] })}>×</button>
                    </span>
                  );
                })}
              </div>
            </>
          )}
          {(s.storeIds.length > 0 || s.excludeStoreIds.length > 0) && (
            <p className={styles.hint}>
              {s.storeIds.length > 0 && <>Only: {s.storeIds.map(storeName).join(", ")} <button type="button" onClick={() => set({ storeIds: [] })}>clear</button> </>}
              {s.excludeStoreIds.length > 0 && <>Hidden: {s.excludeStoreIds.map(storeName).join(", ")} <button type="button" onClick={() => set({ excludeStoreIds: [] })}>show all</button></>}
            </p>
          )}
          <div className={styles.hint}>Store offers</div>
          <div className={styles.chips}>
            {["storefront", "pickup", "delivery"].map((x) => (
              <label key={x} className={styles.chip}>
                <input type="checkbox" checked={s.services.includes(x)} onChange={() => set({ services: toggle(s.services, x) })} /> {x}
              </label>
            ))}
          </div>
          <div className={styles.hint}>Deals</div>
          <div className={styles.chips}>
            {(Object.keys(DEAL_KIND_LABELS) as DealKind[]).map((k) => (
              <label key={k} className={styles.chip}>
                <input type="checkbox" checked={s.dealKinds.includes(k)} onChange={() => set({ dealKinds: toggle(s.dealKinds, k) })} /> {DEAL_KIND_LABELS[k]}
              </label>
            ))}
          </div>
        </details>

        <details className={styles.group}>
          <summary>Sorting and price</summary>
          <label>Sort by
            <select value={s.sort} onChange={(e) => set({ sort: e.target.value, sortDesc: false, driveTimes: e.target.value === "drive" || s.driveTimes })}>
              {SORTS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
            </select>
          </label>
          <label className={styles.check}><input type="checkbox" checked={s.group} onChange={(e) => set({ group: e.target.checked })} /> Show each product once (+ other stores)</label>
          <label className={styles.check}><input type="checkbox" checked={s.driveTimes} onChange={(e) => set({ driveTimes: e.target.checked })} /> Drive minutes to each store</label>
          <p className={styles.hint}>
            Price used: {{ best: "best (sale price, your discounts and deals you qualify for)", sale: "menu price, sales included", regular: "regular price, ignoring sales" }[prefs.priceBasis]}
            {prefs.discounts.length ? `, ${prefs.discounts.length} discount(s) of yours` : ""}. Change it in Settings.
          </p>
        </details>

        <div className={styles.row}>
          <button type="button" className={styles.primary} disabled={busy}
            onClick={() => (quick.trim() && quick !== appliedQuick ? applyQuick() : runSearch())}>
            {busy ? "Searching…" : "Search"}
          </button>
          <button type="button" onClick={() => setSaving(saving === null ? (s.text || s.types.join(", ") || "My search") : null)} disabled={!s.shapes.length}>Save</button>
          {/* Not in the phone app: its web view has no share sheet, its links only open inside the app, and it drops downloads. */}
          {!isNativeApp() && <button type="button" onClick={share} disabled={!result}>Share</button>}
          {!isNativeApp() && <button type="button" onClick={exportCsv} disabled={!result?.items.length}>CSV</button>}
        </div>
        {saving !== null && (
          <div className={styles.row}>
            <input aria-label="Name for this search" value={saving} onChange={(e) => setSaving(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter") saveSearch(); }} />
            <button type="button" className={styles.primary} onClick={saveSearch}>Save search</button>
          </div>
        )}
        {error && <p className={styles.error}>{error}</p>}
        {notice && <p className={styles.notice} onClick={() => setNotice(null)}>{notice}</p>}
        {loadProgress && <p className={styles.hint} role="status">{loadProgress}</p>}
        {result && (
          <p className={styles.hint}>
            {result.total.offers.toLocaleString()} prices at {result.total.stores} of {result.stores.length} stores in{" "}
            {result.areaSqMi.toLocaleString()} sq mi{result.items.length < result.total.offers ? `, showing ${result.items.length}` : ""}.
            {result.refreshed.newest && ` Menus refreshed ${ago(result.refreshed.newest)}${result.refreshed.oldest && result.refreshed.oldest !== result.refreshed.newest ? ` (oldest ${ago(result.refreshed.oldest)})` : ""}.`}
          </p>
        )}
        {result?.warnings.map((w) => <p key={w} className={styles.flags}>{w}</p>)}

        <CartPanel
          shapes={s.shapes}
          travelMiles={s.travelMode === "miles" ? s.travelMiles : 0}
          travelMinutes={s.travelMode === "minutes" ? s.travelMinutes : undefined}
          state={s.state}
          start={tripStart}
          setStart={setTripStart}
          pickingStart={pickingStart}
          setPickingStart={setPickingStart}
          onRoute={(line, stops) => setRoute({ line, stops })}
        />
      </aside>

      <section className={styles.map}>
        <AreaMap
          mode={mode}
          multi={multi}
          clearSignal={signals.clear}
          undoSignal={signals.undo}
          redoSignal={signals.redo}
          onShapes={(shapes) => set({ shapes })}
          onHistory={(undo, redo) => setHistory({ undo, redo })}
          onDrawing={setDrawing}
          onInvalid={setError}
          onFinished={() => setMode("browse")}
          loadShapes={loadShapes}
          previewArea={showPreview ? preview?.area ?? null : null}
          loadingAreas={loadingAreas}
          searchArea={result?.area ?? null}
          stores={mapStores}
          route={route.line}
          routeStops={route.stops}
          start={tripStart}
          myLocation={myLocation}
          pickingStart={pickingStart}
          onPickStart={(p) => {
            setTripStart(p);
            setPickingStart(false);
          }}
          flyTo={flyTo}
          onStoreAction={(a, id) => storeAction(a, id)}
          onBounds={(b) => { bounds.current = b; }}
          lockedState={s.state}
          showCameras={showCameras}
          onCameraNote={setCameraNote}
          routeCameras={showCameras && route.line ? routeCameras : null}
        />
      </section>

      <section className={styles.resultsArea}>
        {result && result.stores.length > 0 && (
          <div className={styles.segmented}>
            <button type="button" className={showDeals ? "" : styles.on} onClick={() => setShowDeals(false)}>
              Products ({result.total.offers})
            </button>
            <button type="button" className={showDeals ? styles.on : ""} onClick={() => setShowDeals(true)}>
              Store deals ({result.stores.reduce((n, x) => n + x.deals.length, 0)})
            </button>
          </div>
        )}
        {result && isNativeApp() && result.stores.length > 0 && (
          <div className={styles.row}>
            <button type="button" onClick={() => void keepOffline()} disabled={keeping || result.stores.length > 100}>
              {keeping ? "Keeping this area on the phone…" : "Keep this area offline"}
            </button>
            <span className={styles.hint}>
              {result.stores.length > 100 ? "Up to 100 stores; make the area smaller." : `${result.stores.length} stores, for when there's no internet`}
            </span>
          </div>
        )}
        {result && showDeals && result.stores.length > 0 && <DealsList stores={result.stores} />}
        {result && !showDeals && result.items.length > 0 && (
          <ResultsTable result={result} grouped={s.group} sort={s.sort} sortDesc={s.sortDesc}
            onSort={(sort, sortDesc) => runSearch({ ...s, sort, sortDesc })}
            onProduct={(it) => setProduct({ id: it.id, tier: it.tier })} buyer={s.license} />
        )}
        {result && (!showDeals || result.stores.length === 0) && result.items.length === 0 && (result.stores.length === 0 ? (
          <div className={styles.hint}>
            <p>No stores are loaded in this area yet.</p>
            <button type="button" className={styles.primary} onClick={loadArea} disabled={loadingArea || watching.length > 0}>
              {loadingArea ? "Starting…" : watching.length ? "Loading…" : "Load stores and menus here"}
            </button>
            {loadProgress && <p role="status">{loadProgress}</p>}
          </div>
        ) : (
          <p className={styles.hint}>No prices match. Try fewer filters or a bigger area.</p>
        ))}
      </section>
      {product && <ProductPanel id={product.id} tier={product.tier} from={tripStart ?? shapesCenter(s.shapes)}
        onClose={() => setProduct(null)} />}
    </div>
  );
}
