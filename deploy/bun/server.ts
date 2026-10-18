// potHole's server on Bun, for minime (PLAN-NO-NODE.md: "no Node anywhere"). It answers /api/... with the
// same route files Next used (src/app/api/**/route.ts), serves the web page built by `npm run build:web`
// (mobile/dist-web), and runs the timed refreshes. The phone's router (mobile/src/server/router.ts) does the
// same inside the app. The routes' `next/server` import is a stand-in package (deploy/bun/next-stub).
import { join, normalize } from "node:path";

const ROOT = join(import.meta.dir, "..", "..");
const API_DIR = join(ROOT, "src", "app", "api");
const WEB_DIR = process.env.POTHOLE_WEB_DIR ?? join(ROOT, "mobile", "dist-web");

type Handler = (req: Request, ctx: { params: Promise<Record<string, string>> }) => Promise<Response> | Response;
type RouteModule = Partial<Record<string, Handler>>;

// Every route file, as a pattern for its path ([name] folders are parameters); fixed paths win.
const routes = [...new Bun.Glob("**/route.ts").scanSync({ cwd: API_DIR })].map((file) => {
  const parts = file.replaceAll("\\", "/").replace(/\/?route\.ts$/, "").split("/").filter(Boolean);
  const names: string[] = [];
  const re = new RegExp(`^/api${parts.map((p) => {
    const m = /^\[(\w+)\]$/.exec(p);
    if (!m) return `/${p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`;
    names.push(m[1]);
    return "/([^/]+)";
  }).join("")}/?$`);
  let mod: Promise<RouteModule> | null = null;
  return { re, names, load: () => (mod ??= import(join(API_DIR, file))), dynamic: names.length };
}).sort((a, b) => a.dynamic - b.dynamic);

const json = (status: number, error: string) => Response.json({ error }, { status });
const SAFE = new Set(["GET", "HEAD", "OPTIONS"]);

async function api(req: Request, url: URL): Promise<Response> {
  // Changes must come from this site's own pages (what src/proxy.ts did under Next). The gateway drops the
  // Origin of calls it has let through, so the app and other devices pass.
  const origin = req.headers.get("origin");
  if (!SAFE.has(req.method) && origin) {
    let host: string | null = null;
    try { host = new URL(origin).host; } catch { host = null; }
    if (host !== req.headers.get("host")) return json(403, "Requests from other sites are not allowed");
  }
  for (const r of routes) {
    const m = r.re.exec(url.pathname);
    if (!m) continue;
    const params = Object.fromEntries(r.names.map((n, i) => [n, decodeURIComponent(m[i + 1])]));
    try {
      const fn = (await r.load())[req.method];
      if (!fn) return json(405, `${req.method} not allowed`);
      return await fn(req, { params: Promise.resolve(params) });
    } catch (e) {
      console.error(`potHole ${req.method} ${url.pathname}`, e);
      return json(500, (e as Error).message || "Something went wrong");
    }
  }
  return json(404, `No API route for ${url.pathname}`);
}

let manifest: string | null = null;

async function page(url: URL, req: Request): Promise<Response> {
  // A browser still running the old Next.js page (cached from before 2026-10-17) asks for its own files and
  // page data. Clear its cache, so its next load gets this page.
  if (url.pathname.startsWith("/_next/") || req.headers.has("rsc") || url.searchParams.has("_rsc")) {
    return new Response("potHole was updated. Reload the page.", {
      status: 404, headers: { "clear-site-data": "\"cache\"", "cache-control": "no-store", "content-type": "text/plain" },
    });
  }
  if (url.pathname === "/manifest.webmanifest") {
    manifest ??= JSON.stringify((await import(join(ROOT, "src", "app", "manifest.ts"))).default());
    return new Response(manifest, { headers: { "content-type": "application/manifest+json" } });
  }
  // A file from the built page, or the page itself for any other address (the app reads its own address).
  const path = normalize(join(WEB_DIR, decodeURIComponent(url.pathname)));
  if (path.startsWith(WEB_DIR) && url.pathname !== "/") {
    const file = Bun.file(path);
    if (await file.exists()) {
      const hashed = url.pathname.startsWith("/assets/");
      return new Response(file, { headers: { "cache-control": hashed ? "public, max-age=31536000, immutable" : "no-cache" } });
    }
  }
  return new Response(Bun.file(join(WEB_DIR, "web.html")), {
    headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-cache" },
  });
}

export function startServer(port: number) {
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port,
    idleTimeout: 255,
    fetch(req) {
      const url = new URL(req.url);
      return url.pathname.startsWith("/api/") ? api(req, url) : page(url, req);
    },
  });
  console.log(`potHole server (Bun ${Bun.version}) on http://127.0.0.1:${server.port}, ${routes.length} API routes`);
  return server;
}
