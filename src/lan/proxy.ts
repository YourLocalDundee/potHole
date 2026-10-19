// LAN gateway for the phone app: listens on the network, checks the access key, and forwards
// to the potHole server on this machine. The server itself only listens on 127.0.0.1, so
// nothing on the Wi-Fi can reach it without the key.
//
// The key can come as the x-pothole-key header (the phone app), or once as ?key= in a browser
// address, which sets a cookie so a phone browser can use the full web page too.
//
// Open mode (minime, POTHOLE_OPEN=1): anyone with the app or the address can use potHole with no key
// (Joseph, 2026-10-17). Only the changes in OWNER_ONLY, which affect everyone, still need the key.
import http from "node:http";
import { networkInterfaces } from "node:os";
import { randomBytes, timingSafeEqual } from "node:crypto";

export interface LanProxyOptions {
  /** Port to listen on, on every network interface. */
  port: number;
  /** Where the potHole server is (normally 127.0.0.1 and its port). */
  targetHost: string;
  targetPort: number;
  key: string;
  /** Let everyone in without the key, except for OWNER_ONLY. */
  open?: boolean;
  log?: (line: string) => void;
}

// Changes that affect everyone using the server: removing or pausing refresh areas, the server-wide settings
// (refresh schedule, tax rates), merging products, and accepting or rejecting price reports. Sending a price report too,
// for now (Joseph, 2026-10-18: "no stranger price reports yet"). The app has no screens for any of these (Joseph,
// 2026-10-19: "no owner tools ... i have the source code here that i can mod if needed for my tools"), so only scripts
// with the key reach them.
const OWNER_ONLY: [string, RegExp][] = [
  ["DELETE", /^\/api\/refresh\/?$/], ["PATCH", /^\/api\/refresh\/?$/], ["PUT", /^\/api\/settings\/?$/],
  ["POST", /^\/api\/products\/?$/], ["DELETE", /^\/api\/products\/?$/],
  ["PATCH", /^\/api\/reports\/\d+\/?$/], ["DELETE", /^\/api\/reports\/\d+\/?$/],
  ["POST", /^\/api\/reports\/?$/],
];
const ownerOnly = (method: string | undefined, path: string) =>
  OWNER_ONLY.some(([m, re]) => m === method && re.test(path));

// Request limits (PLAN-SCALE.md 1e; Joseph, 2026-10-17: "I could do tons of searches really quick"), per profile
// (x-pothole-profile) and per IP, counted over a sliding minute or hour. Calls with the owner key aren't limited.
const LIMITS: { name: string; match: (method: string, path: string) => boolean; perProfile: number; perIp: number; ms: number;
  message: string }[] = [
  {
    name: "search", match: (m, p) => (m === "POST" && /^\/api\/search\/?$/.test(p)) || (m === "GET" && /^\/api\/v1\/search\/?$/.test(p)),
    perProfile: 120, perIp: 300, ms: 60000, message: "Too many searches. Try again in a minute.",
  },
  {
    // "Load stores and menus here" makes 3 of these (Dutchie and Weedmaps areas, then the load).
    name: "refresh", match: (m, p) => m === "POST" && /^\/api\/refresh\/?$/.test(p),
    perProfile: 20, perIp: 40, ms: 3600000, message: "Too many areas loaded this hour. Try again later.",
  },
  { name: "all", match: () => true, perProfile: Infinity, perIp: 300, ms: 60000, message: "Too many requests. Try again in a minute." },
];
const hits = new Map<string, number[]>();

/** Counts the call against each limit it falls under; the first one that's full, with seconds until it frees up. */
function overLimit(method: string, path: string, profile: string | null, ip: string): { message: string; retry: number } | null {
  const now = Date.now();
  for (const l of LIMITS) {
    if (!l.match(method, path)) continue;
    const keys: [string, number][] = [[`${l.name}|ip|${ip}`, l.perIp]];
    if (profile && Number.isFinite(l.perProfile)) keys.push([`${l.name}|p|${profile}`, l.perProfile]);
    for (const [k, max] of keys) {
      const list = (hits.get(k) ?? []).filter((t) => now - t < l.ms);
      if (list.length >= max) {
        hits.set(k, list);
        return { message: l.message, retry: Math.ceil((list[0] + l.ms - now) / 1000) };
      }
    }
    for (const [k] of keys) hits.set(k, [...(hits.get(k) ?? []).filter((t) => now - t < l.ms), now]);
  }
  if (hits.size > 50000) for (const [k, list] of hits) if (!list.length || now - list[list.length - 1] > 3600000) hits.delete(k);
  return null;
}

/** The caller's IP: Caddy's X-Forwarded-For (the last address, the one Caddy added) when the call came through it. */
function clientIp(req: http.IncomingMessage): string {
  const peer = (req.socket.remoteAddress ?? "").replace(/^::ffff:/, "");
  const fwd = req.headers["x-forwarded-for"];
  const local = /^(127\.|10\.|172\.(1[6-9]|2\d|3[01])\.|192\.168\.|::1$)/.test(peer);
  if (local && typeof fwd === "string" && fwd.trim()) return fwd.split(",").pop()!.trim();
  return peer;
}

const COOKIE = "pothole_key";
// The phone app's page is served from one of these (Capacitor on Android and iOS).
const APP_ORIGINS = new Set(["http://localhost", "https://localhost", "capacitor://localhost"]);

export function newKey(): string {
  return randomBytes(12).toString("base64url");
}

function sameKey(a: string | null | undefined, b: string): boolean {
  if (!a) return false;
  const x = Buffer.from(a), y = Buffer.from(b);
  return x.length === y.length && timingSafeEqual(x, y);
}

function cookieKey(header: string | undefined): string | null {
  for (const part of (header ?? "").split(";")) {
    const [k, ...v] = part.trim().split("=");
    if (k === COOKIE) return decodeURIComponent(v.join("="));
  }
  return null;
}

/** IPv4 addresses of this machine on the local network, best guess first. */
export function lanAddresses(): string[] {
  const out: string[] = [];
  for (const [name, list] of Object.entries(networkInterfaces())) {
    for (const a of list ?? []) {
      if (a.family !== "IPv4" || a.internal) continue;
      // Virtual adapters (Docker, WSL, VPNs) last.
      const virtual = /vethernet|docker|wsl|virtual|vmware|vbox|hyper-v|tailscale|zerotier/i.test(name);
      if (virtual) out.push(a.address);
      else out.unshift(a.address);
    }
  }
  return out;
}

export function startLanProxy(o: LanProxyOptions): http.Server {
  const server = http.createServer((req, res) => {
    const origin = req.headers.origin;
    const cors: Record<string, string> = origin && APP_ORIGINS.has(origin)
      ? {
          "access-control-allow-origin": origin,
          "access-control-allow-headers": "content-type, x-pothole-key, x-pothole-profile",
          "access-control-allow-methods": "GET, POST, PUT, PATCH, DELETE, OPTIONS",
          "access-control-max-age": "600",
          vary: "Origin",
        }
      : {};
    if (req.method === "OPTIONS") {
      res.writeHead(204, cors);
      res.end();
      return;
    }
    const url = new URL(req.url ?? "/", "http://lan");
    const queryKey = url.searchParams.get("key");
    const given = (req.headers["x-pothole-key"] as string | undefined) ?? queryKey ?? cookieKey(req.headers.cookie);
    const needsKey = !o.open || ownerOnly(req.method, url.pathname);
    const isOwner = sameKey(given, o.key);
    if (needsKey && !isOwner) {
      res.writeHead(401, { ...cors, "content-type": "application/json" });
      res.end(JSON.stringify({
        error: o.open ? "Only the server's owner can change this." : "Wrong or missing access key. Scan the code in the potHole desktop app.",
      }));
      return;
    }
    if (!isOwner) {
      const profile = req.headers["x-pothole-profile"];
      const over = overLimit(req.method ?? "GET", url.pathname, typeof profile === "string" ? profile.slice(0, 64) : null, clientIp(req));
      if (over) {
        res.writeHead(429, { ...cors, "content-type": "application/json", "retry-after": String(over.retry) });
        res.end(JSON.stringify({ error: over.message }));
        return;
      }
    }
    // A browser that came with ?key=: remember it and drop it from the address.
    if (queryKey && sameKey(queryKey, o.key) && req.method === "GET" && !url.pathname.startsWith("/api/")) {
      url.searchParams.delete("key");
      res.writeHead(302, {
        location: url.pathname + url.search,
        // Secure when it came over HTTPS (minime's public name, through Caddy), so it's never sent in the clear.
        "set-cookie": `${COOKIE}=${encodeURIComponent(o.key)}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000${
          req.headers["x-forwarded-proto"] === "https" ? "; Secure" : ""}`,
      });
      res.end();
      return;
    }
    const headers = { ...req.headers };
    delete headers.origin; // calls arrive as this machine's own (the key has been checked)
    delete headers["x-pothole-key"];
    delete headers.referer;
    headers.host = `${o.targetHost}:${o.targetPort}`;
    const up = http.request(
      { host: o.targetHost, port: o.targetPort, method: req.method, path: req.url, headers },
      (r) => {
        res.writeHead(r.statusCode ?? 502, { ...r.headers, ...cors });
        r.pipe(res);
      },
    );
    up.on("error", (e) => {
      if (!res.headersSent) res.writeHead(502, { ...cors, "content-type": "application/json" });
      res.end(JSON.stringify({ error: `potHole server not reachable: ${e.message}` }));
    });
    req.pipe(up);
  });
  server.listen(o.port, "0.0.0.0", () => o.log?.(`LAN gateway on port ${o.port} -> ${o.targetHost}:${o.targetPort}`));
  return server;
}
