// The response cache for http.ts: successful responses kept on disk with an expiry time
// (CACHE_DIR, default .cache/http), so re-running an ingest soon after doesn't fetch everything
// again. The phone app has none (mobile/src/server/http-cache.ts).
import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile, readdir, stat, unlink } from "node:fs/promises";
import { join } from "node:path";
import { gunzipSync, gzipSync } from "node:zlib";

/** Hours a cached response stays good. 0 turns the cache off. Set per run by the ingest. */
let cacheHours = Number(process.env.HTTP_CACHE_HOURS ?? 0);
export function setCacheHours(h: number) {
  cacheHours = h;
}

const cacheDir = () => process.env.CACHE_DIR || join(/*turbopackIgnore: true*/ process.cwd(), ".cache", "http");
const cachePath = (url: string) => join(/*turbopackIgnore: true*/ cacheDir(), `${createHash("sha1").update(url).digest("hex")}.gz`);

export async function cached(url: string): Promise<string | null> {
  if (cacheHours <= 0) return null;
  try {
    const file = cachePath(url);
    const s = await stat(/*turbopackIgnore: true*/ file);
    if (Date.now() - s.mtimeMs > cacheHours * 3600000) return null;
    return gunzipSync(await readFile(/*turbopackIgnore: true*/ file)).toString("utf8");
  } catch {
    return null;
  }
}

export async function store(url: string, body: string) {
  if (cacheHours <= 0) return;
  try {
    await mkdir(/*turbopackIgnore: true*/ cacheDir(), { recursive: true });
    await writeFile(/*turbopackIgnore: true*/ cachePath(url), gzipSync(body));
  } catch {
    // A cache that can't be written just means fetching again next time.
  }
}

/** Deletes cached responses older than `hours`. Returns how many were removed. */
export async function pruneCache(hours: number): Promise<number> {
  let removed = 0;
  try {
    for (const f of await readdir(/*turbopackIgnore: true*/ cacheDir())) {
      const p = join(/*turbopackIgnore: true*/ cacheDir(), f);
      if (Date.now() - (await stat(/*turbopackIgnore: true*/ p)).mtimeMs > hours * 3600000) {
        await unlink(/*turbopackIgnore: true*/ p);
        removed++;
      }
    }
  } catch {
    // no cache folder yet
  }
  return removed;
}
