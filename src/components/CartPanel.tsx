"use client";

// The cart (Joseph's design, 2026-10-16): the exact items added from the results or a product page, by store,
// with a total. "Plan route" makes the cart's stores fixed stops and works out the fastest order and a leave
// window that fits store hours (/api/trip/stops). Replaces the shopping-list trip form.
import { useEffect, useState, useSyncExternalStore } from "react";
import type { AreaGeometry, RouteStop } from "./AreaMap";
import { api } from "@/lib/api";
import { byStore, clearCart, getCart, getPaid, onCartChange, removeFromCart, setBought, setPaid } from "@/lib/cart";
import { billFor, type TaxRate } from "@/lib/bill";
import BillTable from "./BillTable";
import { cartWarnings } from "@/lib/limits";
import { money } from "./ui";
import styles from "./App.module.css";

const MAX_STOPS = 8;

interface Stop {
  storeId: number;
  name: string;
  city: string | null;
  lat: number;
  lon: number;
  timezone: string | null;
  driveSec: number;
  driveMiles: number;
  arriveAt: number;
  doneAt: number;
  closesAt: number | null;
  hoursKnown: boolean;
  mapsUrl: string;
}

interface Trip {
  stops: Stop[];
  line: GeoJSON.LineString | null;
  mapsUrl: string;
  driveMin: number;
  driveMiles: number;
  leaveWindow: { from: number; to: number | null } | null;
  leavesState: boolean;
  problems: string[];
}

interface Props {
  shapes: AreaGeometry[];
  travelMiles: number;
  travelMinutes?: number;
  state: string;
  start: { lat: number; lon: number } | null;
  setStart: (p: { lat: number; lon: number } | null) => void;
  pickingStart: boolean;
  setPickingStart: (v: boolean) => void;
  onRoute: (line: GeoJSON.LineString | null, stops: RouteStop[]) => void;
}

const DEFAULT_TZ = "America/Chicago";
const time = (ms: number, tz: string | null) =>
  new Date(ms).toLocaleTimeString("en-US", { timeZone: tz ?? DEFAULT_TZ, hour: "numeric", minute: "2-digit" });
const dayTime = (ms: number, tz: string | null) =>
  new Date(ms).toLocaleString("en-US", { timeZone: tz ?? DEFAULT_TZ, weekday: "short", hour: "numeric", minute: "2-digit" });

export default function CartPanel(props: Props) {
  const { shapes, travelMiles, travelMinutes, state, start, setStart, pickingStart, setPickingStart, onRoute } = props;
  const cart = useSyncExternalStore(onCartChange, getCart, getCart);
  const groups = byStore(cart);
  const [minutesPerStop, setMinutesPerStop] = useState(15);
  const [leaveAfter, setLeaveAfter] = useState(""); // blank means now
  const [trip, setTrip] = useState<Trip | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  function useMyLocation() {
    setError(null);
    if (!navigator.geolocation) {
      setError("This browser can't share its location.");
      return;
    }
    navigator.geolocation.getCurrentPosition(
      (pos) => setStart({ lat: pos.coords.latitude, lon: pos.coords.longitude }),
      (e) => setError(`Location not available: ${e.message}`),
      { enableHighAccuracy: true, timeout: 15000 },
    );
  }

  /** Plans the stores still to visit; `from` replaces the start (re-planning from where you are). */
  async function plan(from = start, onlyStoreIds?: number[]) {
    if (!from && !shapes.length) {
      setError("Pick a start, or drop a pin or draw an area on the map first.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const t = await api<Trip>("/api/trip/stops", {
        body: {
          storeIds: onlyStoreIds ?? groups.map((g) => g.storeId), start: from,
          area: from ? undefined : shapes[0], areas: !from && shapes.length > 1 ? shapes.slice(1) : undefined,
          travelMiles, travelMinutes, state: state || null, minutesPerStop,
          leaveAfter: (leaveAfter ? new Date(leaveAfter) : new Date()).toISOString(),
        },
      });
      setTrip(t);
      onRoute(t.line, t.stops.map((s, k) => ({ lat: s.lat, lon: s.lon, label: String(k + 1) })));
    } catch (e) {
      setError((e as Error).message);
      setTrip(null);
      onRoute(null, []);
    } finally {
      setBusy(false);
    }
  }

  // A stop is done when everything to buy there is ticked.
  const doneStore = (id: number) => cart.some((it) => it.storeId === id) && cart.filter((it) => it.storeId === id).every((it) => it.bought);
  const nextStop = trip?.stops.find((s) => !doneStore(s.storeId)) ?? null;

  function replanFromHere() {
    const left = groups.map((g) => g.storeId).filter((id) => !doneStore(id));
    if (!left.length) return setError("Every stop is done.");
    setError(null);
    if (!navigator.geolocation) return setError("This device can't share its location.");
    navigator.geolocation.getCurrentPosition(
      (pos) => {
        const here = { lat: pos.coords.latitude, lon: pos.coords.longitude };
        setStart(here);
        setLeaveAfter("");
        void plan(here, left);
      },
      (e) => setError(`Location not available: ${e.message}`),
      { enableHighAccuracy: true, timeout: 15000 },
    );
  }

  function clearAll() {
    clearCart();
    setTrip(null);
    onRoute(null, []);
  }

  // The trip's bill (PLAN-BILLS.md): each store's tax comes from the server, so items added any way get it.
  const paidMap = useSyncExternalStore(onCartChange, getPaid, getPaid);
  const [rates, setRates] = useState<Map<number, TaxRate>>(new Map());
  const storeKey = groups.map((g) => g.storeId).join(",");
  useEffect(() => {
    if (!storeKey) return;
    let stop = false;
    api<{ rates: Record<string, TaxRate> }>(`/api/trips?rates=${storeKey}`)
      .then((r) => { if (!stop) setRates(new Map(Object.entries(r.rates).map(([k, v]) => [Number(k), v]))); })
      .catch(() => undefined);
    return () => { stop = true; };
  }, [storeKey]);
  const bill = billFor(cart, rates, paidMap);
  const [finished, setFinished] = useState<string | null>(null);

  /** Saves the trip's bill to the profile's history (the Trips screen) and empties the cart. */
  async function finishTrip() {
    setError(null);
    try {
      await api("/api/trips", { body: { bill, items: cart } });
      clearAll();
      setFinished(`Saved to Trips: ${money(bill.paid ?? bill.total)} at ${bill.stores.length} store${bill.stores.length === 1 ? "" : "s"}.`);
    } catch (e) {
      setError((e as Error).message);
    }
  }

  const tz = trip?.stops[0]?.timezone ?? DEFAULT_TZ;
  return (
    <fieldset className={styles.group}>
      <legend>Trip cart{cart.length ? ` (${cart.length})` : ""}</legend>
      {!cart.length ? (
        <p className={styles.hint}>
          Press <b>Add to trip</b> on a result, or on a store&apos;s price on a product&apos;s page, to put that item in the cart.
          Then plan the route through those stores.
        </p>
      ) : (
        <>
          {groups.map((g) => (
            <div key={g.storeId} className={styles.cartStore}>
              <strong>{g.storeName}</strong>{g.city ? <span className={styles.sub}>, {g.city}</span> : null}
              <ul className={styles.plainList}>
                {g.items.map((it) => (
                  <li key={it.key} className={styles.cartItem}>
                    <span>
                      {it.itemUrl ? <a href={it.itemUrl} target="_blank" rel="noreferrer">{it.name}</a> : it.name}
                      <span className={styles.sub}>{[it.brand, it.size].filter(Boolean).join(" · ")}</span>
                    </span>
                    <b>{money(it.price)}</b>
                    <button type="button" className={styles.tripRemove} aria-label={`Remove ${it.name}`}
                      onClick={() => { removeFromCart(it.key); setTrip(null); }}>×</button>
                  </li>
                ))}
              </ul>
            </div>
          ))}
          <p>
            {cart.length} item{cart.length === 1 ? "" : "s"} at {groups.length} store{groups.length === 1 ? "" : "s"}:
            {" "}<b>{money(bill.total)}</b> with estimated tax{" "}
            <button type="button" onClick={clearAll}>Empty the cart</button>
          </p>
          <BillTable bill={bill} onPaid={(id, amount) => setPaid(id, amount)} />
          <div className={styles.row}>
            <button type="button" onClick={() => void finishTrip()}>Finish trip and save the bill</button>
          </div>
          {cartWarnings(cart).map((w) => <p key={w} className={styles.error}>{w}</p>)}
          {groups.length > MAX_STOPS && (
            <p className={styles.error}>A route can visit up to {MAX_STOPS} stores; remove some to plan it.</p>
          )}

          <div className={styles.tripLabel}>Start</div>
          <p className={styles.hint}>
            {start ? `${start.lat.toFixed(4)}, ${start.lon.toFixed(4)}` : "Center of the search area"}
          </p>
          <div className={styles.row}>
            <button type="button" onClick={useMyLocation}>Use my location</button>
            <button type="button" className={pickingStart ? styles.on : ""} onClick={() => setPickingStart(!pickingStart)}>
              {pickingStart ? "Click the map…" : "Pick on map"}
            </button>
            {start && <button type="button" onClick={() => setStart(null)}>Reset</button>}
          </div>
          <label>
            Minutes inside each store
            <input type="number" min={1} max={120} value={minutesPerStop}
              onChange={(e) => setMinutesPerStop(Number(e.target.value))} />
          </label>
          <label className={styles.tripWhen}>
            Leaving no earlier than (blank means now)
            <input type="datetime-local" value={leaveAfter} onChange={(e) => setLeaveAfter(e.target.value)} />
          </label>
          <button type="button" className={styles.search} onClick={() => void plan()} disabled={busy || groups.length > MAX_STOPS}>
            {busy ? "Planning…" : "Plan route"}
          </button>
        </>
      )}
      {error && <p className={styles.error}>{error}</p>}
      {finished && !cart.length && <p className={styles.notice}>{finished}</p>}

      {trip && (
        <div className={`${styles.trip} ${styles.tripOn}`}>
          <div className={styles.tripHead}>
            <span className={styles.tripTitle}>{money(bill.total)} · {trip.stops.length} stop{trip.stops.length === 1 ? "" : "s"}</span>
            <span className={styles.sub}>{trip.driveMin} min, {trip.driveMiles} mi driving</span>
          </div>
          {trip.leavesState && <div className={styles.flags}>This route leaves {state}.</div>}
          <div className={trip.leaveWindow ? styles.leave : styles.error}>
            {!trip.leaveWindow
              ? "Can't fit this trip into store hours today or tomorrow"
              : trip.leaveWindow.to === null
                ? `Leave any time from ${dayTime(trip.leaveWindow.from, tz)} (store hours unknown)`
                : `Leave between ${dayTime(trip.leaveWindow.from, tz)} and ${time(trip.leaveWindow.to, tz)}`}
          </div>
          <ol className={styles.stops}>
            {trip.stops.map((s) => (
              <li key={s.storeId} className={doneStore(s.storeId) ? styles.stopDone : ""}>
                <strong>{s.name}</strong>{s.city ? `, ${s.city}` : ""}{doneStore(s.storeId) ? " ✓" : ""}{" "}
                <a className={styles.sub} href={s.mapsUrl} target="_blank" rel="noreferrer">navigate</a>
                <div className={styles.sub}>
                  {Math.round(s.driveSec / 60)} min, {s.driveMiles.toFixed(1)} mi · arrive {time(s.arriveAt, s.timezone)}
                  {" "}· done {time(s.doneAt, s.timezone)}
                  {s.closesAt ? ` · closes ${time(s.closesAt, s.timezone)}` : s.hoursKnown ? "" : " · hours unknown"}
                </div>
                <ul className={styles.checklist}>
                  {cart.filter((it) => it.storeId === s.storeId).map((it) => (
                    <li key={it.key}>
                      <label className={styles.check}>
                        <input type="checkbox" checked={!!it.bought} onChange={(e) => setBought(it.key, e.target.checked)} />
                        {it.name}{it.size ? ` · ${it.size}` : ""} {money(it.price)}
                      </label>
                    </li>
                  ))}
                </ul>
              </li>
            ))}
          </ol>
          <div className={styles.row}>
            {nextStop
              ? <a className={styles.navBtn} href={nextStop.mapsUrl} target="_blank" rel="noreferrer">Navigate to next stop: {nextStop.name}</a>
              : <span className={styles.open}>Every stop is done.</span>}
          </div>
          <div className={styles.row}>
            <button type="button" onClick={replanFromHere} disabled={busy || !nextStop}>Re-plan from here</button>
            <a className={styles.sub} href={trip.mapsUrl} target="_blank" rel="noreferrer">Open the whole trip in Maps</a>
          </div>
          {trip.problems.filter((p) => !p.startsWith("No time")).map((p) => <p key={p} className={styles.flags}>{p}</p>)}
        </div>
      )}
    </fieldset>
  );
}
