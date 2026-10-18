// The bar along the bottom of the web page when minime has a newer potHole than the one this tab loaded (Joseph,
// 2026-10-17: an open page kept showing the old screens after an update). It compares the page's own script file,
// whose name changes with every build, with the one the server's page names now. Checked every 5 minutes and when
// the tab comes back into view. The phone app carries its screens inside the APK, so it doesn't use this.
import { useEffect, useState } from "react";

const SCRIPT = /\/assets\/web-[\w-]+\.js/;
const EVERY_MS = 5 * 60 * 1000;

export default function UpdateBar() {
  const [ready, setReady] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  useEffect(() => {
    const loaded = document.querySelector<HTMLScriptElement>('script[type="module"][src*="/assets/web-"]')
      ?.getAttribute("src")?.match(SCRIPT)?.[0];
    if (!loaded) return;
    let stop = false;
    const check = async () => {
      if (stop || document.visibilityState !== "visible") return;
      try {
        const page = await (await fetch("/", { cache: "no-store" })).text();
        const now = page.match(SCRIPT)?.[0];
        if (now && now !== loaded) setReady(true);
      } catch {
        // offline or minime restarting: try again next time
      }
    };
    const timer = setInterval(check, EVERY_MS);
    const onShow = () => { if (document.visibilityState === "visible") void check(); };
    document.addEventListener("visibilitychange", onShow);
    window.addEventListener("focus", onShow);
    return () => {
      stop = true;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onShow);
      window.removeEventListener("focus", onShow);
    };
  }, []);
  if (!ready || dismissed) return null;
  return (
    <div role="status" style={{
      position: "fixed", left: 0, right: 0, bottom: 0, zIndex: 1000, display: "flex", gap: 12, alignItems: "center",
      justifyContent: "center", flexWrap: "wrap", padding: "10px 16px", background: "#14532d", color: "#fff", fontSize: 15,
      boxShadow: "0 -2px 8px rgba(0,0,0,.25)",
    }}>
      A new version of potHole is ready.
      <button type="button" onClick={() => window.location.reload()} style={{
        padding: "6px 14px", fontSize: 15, fontWeight: 600, border: 0, borderRadius: 6, background: "#fff", color: "#14532d",
        cursor: "pointer",
      }}>
        Reload
      </button>
      <button type="button" onClick={() => setDismissed(true)} aria-label="Not now" style={{
        padding: "6px 10px", fontSize: 15, border: "1px solid rgba(255,255,255,.6)", borderRadius: 6, background: "transparent",
        color: "#fff", cursor: "pointer",
      }}>
        Not now
      </button>
    </div>
  );
}
