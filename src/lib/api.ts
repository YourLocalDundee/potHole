// Calling the potHole API from the page. On the web and in the desktop app the API is on the
// same address as the page. The phone app answers the same calls itself, with its own database
// (mobile/src/server), and hands that in with setLocalServer() before the page starts.
import { getProfile } from "./profile";

type LocalServer = (path: string, init: RequestInit) => Promise<Response>;
let local: LocalServer | null = null;

export function setLocalServer(s: LocalServer) {
  local = s;
}

interface CapacitorGlobal { isNativePlatform?: () => boolean }

export function isNativeApp(): boolean {
  if (typeof window === "undefined") return false;
  const cap = (window as unknown as { Capacitor?: CapacitorGlobal }).Capacitor;
  return !!cap?.isNativePlatform?.();
}

/**
 * Address for an image the API serves (a report photo). The phone app has no web server for an <img>
 * to load from, so there it's a blob: URL; call URL.revokeObjectURL when done with it.
 */
export async function assetUrl(path: string): Promise<string> {
  if (!local) return path;
  const res = await local(path, { method: "GET" });
  if (!res.ok) throw new Error(`${res.status}`);
  return URL.createObjectURL(await res.blob());
}

/** A readable message from an API error body (a string, zod issues, or {message}). */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (Array.isArray(e)) {
    return e.map((i) => (i && typeof i === "object" && "message" in i
      ? `${(i as { path?: unknown[] }).path?.join(".") || "request"}: ${(i as { message: string }).message}`
      : String(i))).join("; ");
  }
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return "Something went wrong";
}

export async function api<T>(
  path: string,
  opts: { method?: string; body?: unknown; form?: FormData; signal?: AbortSignal } = {},
): Promise<T> {
  // Whose saved searches and alerts these are (src/lib/profile.ts).
  const headers: Record<string, string> = typeof window === "undefined" ? {} : { "x-pothole-profile": getProfile() };
  let body: BodyInit | undefined;
  if (opts.form) body = opts.form;
  else if (opts.body !== undefined) {
    headers["content-type"] = "application/json";
    body = JSON.stringify(opts.body);
  }
  const init: RequestInit = { method: opts.method ?? (body ? "POST" : "GET"), headers, body, signal: opts.signal };
  let res: Response;
  try {
    res = local ? await local(path, init) : await fetch(path, init);
  } catch (e) {
    if ((e as Error).name === "AbortError") throw e;
    throw new Error(local ? (e as Error).message : "Can't reach the potHole server.");
  }
  // The phone's own server can't stop a query halfway; a caller that gave up gets no answer.
  if (opts.signal?.aborted) throw new DOMException("The request was aborted", "AbortError");
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(errorText(data?.error ?? `${res.status} ${res.statusText}`));
  return data as T;
}
