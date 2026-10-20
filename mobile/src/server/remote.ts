// Calls to potHole on minime from the phone app, and the switch to the phone's own data when minime is down
// (PLAN-NO-NODE.md, "Phone backup", items 1 and 8). A call that fails is answered by the phone itself; after
// two failures in a row the phone stays on its own data, checks minime every minute, and switches back when
// minime answers with menus refreshed in the last day.
import {
  getRemoteStatus, loadRemote, remoteConfigured, setRemoteRecheck, setRemoteStatus, type RemoteSettings,
} from "@/lib/remote";

const TIMEOUT_MS = 15000;
// Searches and trips over a big area take minime longer (a whole state about 25 s, 2026-10-20): they get 3 minutes,
// and running out of time on one isn't minime being down.
const LONG_TIMEOUT_MS = 180000;
const LONG = /^\/api\/(search|trip|trip\/stops|v1\/search|offline\/export|stats|price-index|product\/)/;
const FAILS_TO_SWITCH = 2;
const STALE_HOURS = 24;
const CHECK_EVERY_MS = 60000;

let fails = 0;

function call(r: RemoteSettings, path: string, init: RequestInit): Promise<Response> {
  const headers = new Headers(init.headers);
  if (r.key.trim()) headers.set("x-pothole-key", r.key.trim());
  const timeout = AbortSignal.timeout(LONG.test(path) ? LONG_TIMEOUT_MS : TIMEOUT_MS);
  const signal = init.signal ? AbortSignal.any([init.signal, timeout]) : timeout;
  return fetch(`${r.url.trim().replace(/\/+$/, "")}${path}`, { ...init, headers, signal });
}

function failed(reason: string) {
  fails++;
  if (fails >= FAILS_TO_SWITCH) setRemoteStatus({ state: "offline", reason });
}

/** Asks minime whether it's up and how old its menus are. */
async function health() {
  const r = loadRemote();
  if (!remoteConfigured(r)) return setRemoteStatus({ state: "off", reason: null });
  if (r.pretendDown) return setRemoteStatus({ state: "offline", reason: "Pretending minime is down (Settings)" });
  try {
    const res = await call(r, "/api/health", { method: "GET" });
    if (res.status === 401) return setRemoteStatus({ state: "wrong-key", reason: "minime refused the access key" });
    if (!res.ok) throw new Error(`it answered ${res.status}`);
    const h = await res.json() as { lastRefresh: string | null };
    const ageH = h.lastRefresh ? (Date.now() - Date.parse(h.lastRefresh)) / 3600000 : null;
    if (ageH === null || ageH > STALE_HOURS) {
      fails = FAILS_TO_SWITCH;
      return setRemoteStatus({
        state: "offline", lastRefresh: h.lastRefresh,
        reason: ageH === null ? "minime has no menus yet" : `minime's menus are ${Math.round(ageH)} hours old`,
      });
    }
    fails = 0;
    setRemoteStatus({ state: "online", reason: null, lastRefresh: h.lastRefresh });
  } catch (e) {
    failed(`minime can't be reached (${(e as Error).message})`);
  }
}

/** Starts the checks. Until the first one answers, calls go to minime. */
export function startRemoteChecks() {
  const r = loadRemote();
  if (remoteConfigured(r)) setRemoteStatus({ state: r.pretendDown ? "offline" : "online" });
  setRemoteRecheck(() => { fails = 0; void health(); });
  void health();
  setInterval(() => void health(), CHECK_EVERY_MS);
}

/** Whether the phone should be using its own data (and running its own refreshes) right now. */
export function usingOwnData(): boolean {
  const r = loadRemote();
  const st = getRemoteStatus().state;
  return !remoteConfigured(r) || r.pretendDown || st === "offline" || st === "wrong-key";
}

/** Answers a call from minime, or returns null when the phone should answer it itself. */
export async function viaRemote(path: string, init: RequestInit): Promise<Response | null> {
  if (usingOwnData()) return null;
  try {
    const res = await call(loadRemote(), path, init);
    // minime refuses only the owner's changes without the key; the screen shows its answer.
    if (res.status === 401) return res;
    if (res.status >= 502 && res.status <= 504) throw new Error(`it answered ${res.status}`);
    fails = 0;
    if (getRemoteStatus().state !== "online") setRemoteStatus({ state: "online", reason: null });
    return res;
  } catch (e) {
    if (init.signal?.aborted) throw e;
    if (LONG.test(path) && (e as Error).name === "TimeoutError") {
      return Response.json({ error: "minime took over 3 minutes on that. Pick a smaller area, or a product type or size." },
        { status: 504 });
    }
    failed(`minime can't be reached (${(e as Error).message})`);
    return null;
  }
}
