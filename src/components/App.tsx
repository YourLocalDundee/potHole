"use client";

import "@/lib/install"; // catches the browser's install offer early (Settings > Get the app)
import { useCallback, useEffect, useRef, useState } from "react";
import Finder, { type LoadRequest } from "./Finder";
import SavedView from "./views/SavedView";
import TripsView from "./views/TripsView";
import AlertsView from "./views/AlertsView";
import StatsView from "./views/StatsView";
import ReviewView from "./views/ReviewView";
import ProductsView from "./views/ProductsView";
import DataView from "./views/DataView";
import SettingsView from "./views/SettingsView";
import { api, isNativeApp } from "@/lib/api";
import { fromBody } from "@/lib/search-state";
import styles from "./App.module.css";

const VIEWS = [
  ["search", "Search"], ["saved", "Saved"], ["trips", "Trips"], ["alerts", "Alerts"], ["reports", "Reports"],
  ["review", "Review"], ["products", "Products"], ["data", "Data"], ["settings", "Settings"],
] as const;
type View = (typeof VIEWS)[number][0];

export default function App() {
  const [view, setView] = useState<View>(() => {
    const v = new URLSearchParams(window.location.search).get("view") as View | null;
    return v && VIEWS.some(([k]) => k === v) ? v : "search";
  });
  const [load, setLoad] = useState<LoadRequest | null>(null);
  const [unread, setUnread] = useState(0);
  const [savedTick, setSavedTick] = useState(0);
  const lastUnread = useRef<number | null>(null);
  const [noData, setNoData] = useState(false);

  const go = (v: View) => {
    setView(v);
    const url = new URL(window.location.href);
    if (v === "search") url.searchParams.delete("view");
    else url.searchParams.set("view", v);
    window.history.replaceState(null, "", url);
  };

  // Unread alerts, checked every two minutes; a desktop notification when new ones arrive.
  const checkAlerts = useCallback(async () => {
    try {
      const r = await api<{ unread: number; alerts: { title: string; read_at: string | null }[] }>("/api/alerts");
      setUnread(r.unread);
      if (lastUnread.current !== null && r.unread > lastUnread.current && typeof Notification !== "undefined"
          && Notification.permission === "granted") {
        const newest = r.alerts.find((a) => !a.read_at);
        new Notification("potHole", { body: newest?.title ?? `${r.unread} new alerts` });
      }
      lastUnread.current = r.unread;
    } catch {
      // server not reachable right now
    }
  }, []);
  useEffect(() => {
    const first = setTimeout(checkAlerts, 0);
    const t = setInterval(checkAlerts, 120000);
    if (typeof Notification !== "undefined" && Notification.permission === "default" && !isNativeApp()) {
      Notification.requestPermission().catch(() => undefined);
    }
    return () => { clearTimeout(first); clearInterval(t); };
  }, [checkAlerts]);

  // A new install has no menus yet: point to the Data screen's setup steps until there are some.
  useEffect(() => {
    if (view === "data") return;
    api<{ status: { stores: number; items: number } }>("/api/setup")
      .then((r) => setNoData(r.status.items === 0)).catch(() => undefined);
  }, [view]);

  return (
    <div className={styles.app}>
      <nav className={styles.nav}>
        <span className={styles.brand}>potHole</span>
        {VIEWS.map(([k, label]) => (
          <button key={k} type="button" className={view === k ? styles.navOn : ""} onClick={() => go(k)}>
            {label}{k === "alerts" && unread > 0 && <span className={styles.navBadge}>{unread}</span>}
          </button>
        ))}
      </nav>
      {noData && view !== "data" && (
        <div className={styles.setupBanner}>
          No menus are loaded yet. <button type="button" onClick={() => go("data")}>Set up data</button>
        </div>
      )}
      <main className={styles.main}>
        {/* The search stays mounted so the map and results are still there when you come back. */}
        <div className={view === "search" ? styles.shown : styles.hidden}>
          <Finder load={load} onSaved={() => setSavedTick((n) => n + 1)} />
        </div>
        {view === "saved" && (
          <SavedView refresh={savedTick} onRun={(q) => { setLoad({ state: fromBody(q), run: true, n: Date.now() }); go("search"); }} />
        )}
        {view === "alerts" && <AlertsView onChange={checkAlerts} />}
        {view === "reports" && <StatsView />}
        {view === "review" && <ReviewView />}
        {view === "products" && <ProductsView />}
        {view === "data" && <DataView />}
        {view === "trips" && <TripsView />}
        {view === "settings" && <SettingsView />}
      </main>
    </div>
  );
}
