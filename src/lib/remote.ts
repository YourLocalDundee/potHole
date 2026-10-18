// The phone app's link to a potHole server (minime). Out of the box it uses potHole on minime, which anyone
// can use with no key (Joseph, 2026-10-17); the key is only for the owner's changes. The phone gets
// everything from the server and uses its own database only while the server can't be reached or its menus
// are old (PLAN-NO-NODE.md, "Phone backup"). The settings live on the phone. Not used on the web or in the
// Windows app, which talk to their own server.

export interface RemoteSettings {
  url: string;
  key: string;
  /** Act as if the server were down, to try the phone's own mode before a trip. */
  pretendDown: boolean;
}

export const DEFAULT_REMOTE_URL = "https://pothole.minijoe.dev";
const STORE = "pothole.remote";

export function loadRemote(): RemoteSettings {
  try {
    const r = JSON.parse(localStorage.getItem(STORE) ?? "null");
    if (r && typeof r.url === "string") return { url: r.url, key: String(r.key ?? ""), pretendDown: !!r.pretendDown };
  } catch {
    // no storage (private mode) or a damaged entry: use the defaults
  }
  return { url: DEFAULT_REMOTE_URL, key: "", pretendDown: false };
}

export function saveRemote(r: RemoteSettings) {
  try {
    localStorage.setItem(STORE, JSON.stringify(r));
  } catch {
    // storage refused; the settings last until the app closes
  }
  recheck?.();
}

/** Whether the phone should try the server at all. The key is optional. */
export const remoteConfigured = (r: RemoteSettings) => !!r.url.trim();

export type RemoteState = "off" | "online" | "offline" | "wrong-key";

export interface RemoteStatus {
  state: RemoteState;
  /** Why it's offline or refused, for the banner and Settings. */
  reason: string | null;
  /** When the server's last refresh finished. */
  lastRefresh: string | null;
}

let status: RemoteStatus = { state: "off", reason: null, lastRefresh: null };
const listeners = new Set<() => void>();

export const getRemoteStatus = () => status;

export function setRemoteStatus(patch: Partial<RemoteStatus>) {
  const next = { ...status, ...patch };
  if (next.state === status.state && next.reason === status.reason && next.lastRefresh === status.lastRefresh) return;
  status = next;
  listeners.forEach((f) => f());
}

/** For useSyncExternalStore: call `f` whenever the status changes. */
export function onRemoteStatus(f: () => void) {
  listeners.add(f);
  return () => { listeners.delete(f); };
}

let recheck: (() => void) | null = null;

/** The phone app hands in its health check, which runs again whenever the settings change. */
export function setRemoteRecheck(fn: () => void) {
  recheck = fn;
}
