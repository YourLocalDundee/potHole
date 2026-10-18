// potHole for Android. The same App as the web page. With minime set up in Settings, the phone gets
// everything from potHole on minime (src/server/remote.ts). Without it, or while minime is down, the server
// runs inside the app: its own database (src/server/db.ts) and the same API routes (src/server/router.ts),
// with menus straight from the sources over Wi-Fi or mobile data. This file starts the checks on minime,
// starts the phone's own mode when it's needed from the start, and handles the back button.
import { App as CapApp } from "@capacitor/app";
import { createRoot } from "react-dom/client";
import App from "@/components/App";
import { setLocalServer } from "@/lib/api";
import { loadRemote, remoteConfigured } from "@/lib/remote";
import RemoteBanner from "./RemoteBanner";
import { startLocal } from "./server/local";
import { startRemoteChecks } from "./server/remote";
import { handle } from "./server/router";
import "@/app/globals.css";

setLocalServer(handle);
startRemoteChecks();
// For testing the API from the browser's devtools while developing (npx vite).
if (import.meta.env.DEV) Object.assign(window, { potholeApi: handle });

// Back closes an open dialog first, then goes back, then leaves the app.
CapApp.addListener("backButton", ({ canGoBack }) => {
  const close = document.querySelector<HTMLButtonElement>('[role="dialog"] button[aria-label="Close"]');
  if (close) close.click();
  else if (canGoBack) window.history.back();
  else CapApp.exitApp();
});

function Starting({ text, error }: { text: string; error?: string }) {
  return (
    <div style={{ padding: 24, fontFamily: "system-ui, sans-serif" }}>
      <h1 style={{ color: "#1f4d33", margin: "0 0 12px" }}>potHole</h1>
      <p>{text}</p>
      {error && <p style={{ color: "#b00020", overflowWrap: "anywhere" }}>{error}</p>}
    </div>
  );
}

const root = createRoot(document.getElementById("root")!);
const app = <><RemoteBanner /><App /></>;
const remote = loadRemote();
if (remoteConfigured(remote) && !remote.pretendDown) {
  // minime answers; the phone's own database opens only if minime goes down.
  root.render(app);
} else {
  root.render(<Starting text="Starting…" />);
  startLocal((line) => root.render(<Starting text={line} />))
    .then(() => root.render(app))
    .catch((e: Error) => root.render(<Starting text="The database didn't start." error={e.message} />));
}
