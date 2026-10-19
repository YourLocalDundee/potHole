// Answers the page's API calls inside the phone app: from minime when it's set up and answering
// (remote.ts), else by itself. For its own answers it finds the route file for a path the way Next does
// (src/app/api/**/route.ts, with [name] folders as parameters) and calls its GET, POST, PUT, PATCH or
// DELETE with a normal Request.
import { startLocal } from "./local";
import { viaRemote } from "./remote";

type Handler = (req: Request, ctx: { params: Promise<Record<string, string>> }) => Promise<Response> | Response;
type RouteModule = Partial<Record<string, Handler>>;

const files = import.meta.glob<RouteModule>("../../../src/app/api/**/route.ts");

const routes = Object.entries(files).map(([file, load]) => {
  const parts = file.replace(/^.*\/src\/app/, "").replace(/\/route\.ts$/, "").split("/").filter(Boolean);
  const names: string[] = [];
  const re = new RegExp(`^/${parts.map((p) => {
    const m = /^\[(\w+)\]$/.exec(p);
    if (!m) return p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    names.push(m[1]);
    return "([^/]+)";
  }).join("/")}/?$`);
  return { re, names, load, dynamic: names.length };
}).sort((a, b) => a.dynamic - b.dynamic);

const json = (status: number, error: string) => Response.json({ error }, { status });

// Calls about the areas kept on the phone always run on its own database, even while minime answers.
const LOCAL_ONLY = /^\/api\/offline\/(import|areas|search)\b/;

export async function handle(path: string, init: RequestInit): Promise<Response> {
  // minime first, when it's set up and answering (src/server/remote.ts).
  const remote = LOCAL_ONLY.test(path) ? null : await viaRemote(path, init);
  if (remote) return remote;
  const url = new URL(path, "http://localhost");
  const method = (init.method ?? "GET").toUpperCase();
  for (const r of routes) {
    const m = r.re.exec(url.pathname);
    if (!m) continue;
    const params = Object.fromEntries(r.names.map((n, i) => [n, decodeURIComponent(m[i + 1])]));
    const fn = (await r.load())[method];
    if (!fn) return json(405, `${method} not allowed`);
    await startLocal();
    try {
      return await fn(new Request(url, init), { params: Promise.resolve(params) });
    } catch (e) {
      console.error(`potHole ${method} ${url.pathname}`, e);
      return json(500, (e as Error).message || "Something went wrong");
    }
  }
  return json(404, `No API route for ${url.pathname}`);
}
