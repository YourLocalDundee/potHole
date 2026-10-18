// Requests to other websites from the phone app (stands in for src/lib/net.ts). They go through
// Android's own HTTP client: a web page can't set its User-Agent (potHole's must be honest), and
// most of these sites don't take requests from another site's page.
import { CapacitorHttp } from "@capacitor/core";

function fromBase64(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export async function outFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const headers: Record<string, string> = {};
  new Headers(init.headers).forEach((v, k) => { headers[k] = v; });
  let data: unknown;
  if (typeof init.body === "string") {
    data = (headers["content-type"] ?? "").includes("json") ? JSON.parse(init.body) : init.body;
  } else if (init.body != null) {
    throw new Error("outFetch on the phone sends text and JSON bodies only");
  }
  const r = await CapacitorHttp.request({
    url, method: init.method ?? "GET", headers, data,
    responseType: "arraybuffer", connectTimeout: 20000, readTimeout: 90000,
  });
  // The body comes back base64-encoded; JSON may already be parsed when the site says it's JSON.
  const body = typeof r.data === "string" ? fromBase64(r.data)
    : new TextEncoder().encode(JSON.stringify(r.data ?? null));
  const h = new Headers();
  for (const [k, v] of Object.entries(r.headers ?? {})) {
    try {
      h.set(k, String(v));
    } catch {
      // a header name the browser won't take
    }
  }
  return new Response(r.status === 204 || r.status === 304 ? null : body.slice().buffer, { status: r.status, headers: h });
}

/** On the PC and minime, sites that refuse Node's fetch go through curl or Perl; the phone has its own client. */
export const OTHER_CLIENTS: [string, (url: string, init?: RequestInit) => Promise<Response>][] = [["phone", outFetch]];
