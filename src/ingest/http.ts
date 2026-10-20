// Polite HTTP: a pause between requests to the same site, an honest User-Agent, and a few retries on rate
// limits or server errors. Each site keeps its own pace, so refreshes of different sources running side by side
// (PLAN-SCALE.md 1b) don't slow each other down, and two that reach the same site still take turns.
// Successful responses can be cached on disk for a while (see http-cache.ts).
import { OTHER_CLIENTS, outFetch } from "../lib/net";
import { cached, store } from "./http-cache";

export { pruneCache, setCacheHours } from "./http-cache";

const USER_AGENT = "potHole/0.1 (personal price comparison)";
const DEFAULT_DELAY_MS = 1000;

/** When each site's next request may go: api-g.weedmaps.com and weedmaps.com count as one site. */
const nextSlot = new Map<string, number>();
const siteOf = (url: string) => new URL(url).hostname.split(".").slice(-2).join(".");

// A site that pushes back (a bot check or a rate limit) is asked more slowly: its gap doubles with each refusal, up to 8
// times, and eases back toward normal with each answer that gets through (2026-10-19: at a fixed 4 s Dutchie paused
// itself 7 times in a day, about 7 hours without Dutchie).
const slowdown = new Map<string, number>();
const MAX_SLOWDOWN = 8;
const EASE = 0.97;

/** How many times its normal gap a site is being given now (1 is normal). */
export const slowdownOf = (site: string) => slowdown.get(site) ?? 1;

/** Waits for the site's turn. The slot is taken before waiting, so callers running at once queue up. */
async function waitTurn(url: string, delayMs: number) {
  const site = siteOf(url);
  const now = Date.now();
  const at = Math.max(now, (nextSlot.get(site) ?? 0));
  nextSlot.set(site, at + delayMs * slowdownOf(site));
  if (at > now) await sleep(at - now);
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ---- Backing off (PLAN-SCALE.md 2e) ----
// Everything comes from one IP (minime's), so a source that starts refusing is left alone for an hour rather than asked
// again and again: a block would cost Joseph his own areas too. Only the menu sources' own sites count; one store's
// website refusing says nothing about the others.

/** The sites each refresh source reads. */
export const SOURCE_SITES: Record<string, string[]> = {
  weedmaps: ["weedmaps.com"], dutchie: ["dutchie.com"], jane: ["iheartjane.com"], leafly: ["leafly.com"],
};
const WATCHED = new Set(Object.values(SOURCE_SITES).flat());
const REFUSALS_TO_PAUSE = 3;
const REFUSAL_WINDOW_MS = 10 * 60000;
export const PAUSE_MS = 60 * 60000;
const refusals = new Map<string, number[]>();
const pausedUntil = new Map<string, { until: number; reason: string }>();

export class SitePausedError extends Error {
  constructor(public site: string, public until: number, public reason: string) {
    super(`${site} is paused until ${new Date(until).toISOString()}: ${reason}`);
  }
}

function noteRefusal(url: string, why: string) {
  const site = siteOf(url);
  if (!WATCHED.has(site)) return;
  const now = Date.now();
  const recent = [...(refusals.get(site) ?? []), now].filter((t) => now - t < REFUSAL_WINDOW_MS);
  refusals.set(site, recent);
  slowdown.set(site, Math.min(MAX_SLOWDOWN, slowdownOf(site) * 2));
  if (recent.length >= REFUSALS_TO_PAUSE) {
    pausedUntil.set(site, { until: now + PAUSE_MS, reason: `${recent.length} refusals (${why}) in 10 minutes` });
    refusals.delete(site);
  }
}

/** Throws SitePausedError when one of the source's sites is resting after refusals. */
export function assertSourceOpen(source: string) {
  for (const site of SOURCE_SITES[source] ?? []) {
    const p = pausedUntil.get(site);
    if (p && p.until > Date.now()) throw new SitePausedError(site, p.until, p.reason);
  }
}

/**
 * "other" for sites that refuse Node's fetch: the request goes through curl, then Perl, until one isn't
 * met with a bot-check page (OTHER_CLIENTS in src/lib/net.ts; the phone uses its own client).
 */
export type Client = "fetch" | "other";

/** Which program last got an answer from each site, for the run report. */
export const answeredBy = new Map<string, string>();

const isChallenge = async (res: Response) =>
  (res.status === 403 || res.status === 503 || res.status === 429) &&
  (res.headers.get("cf-mitigated") === "challenge" ||
    /Just a moment|Attention Required|cf-chl|challenge-platform/i.test(await res.clone().text()));

async function otherFetch(url: string, init: RequestInit): Promise<Response> {
  let last: Response | null = null;
  let error: Error | null = null;
  for (const [name, f] of OTHER_CLIENTS) {
    try {
      const res = await f(url, init);
      if (OTHER_CLIENTS.length > 1 && await isChallenge(res)) { last = res; continue; }
      answeredBy.set(new URL(url).host, name);
      return res;
    } catch (e) {
      error = e as Error;
    }
  }
  if (last) return last;
  throw error ?? new Error(`no client could reach ${url}`);
}

export async function politeFetch(
  url: string,
  init: RequestInit = {},
  delayMs = DEFAULT_DELAY_MS,
  client: Client = "fetch",
): Promise<Response> {
  const site = siteOf(url);
  const paused = pausedUntil.get(site);
  if (paused && paused.until > Date.now()) throw new SitePausedError(site, paused.until, paused.reason);
  for (let attempt = 1; ; attempt++) {
    await waitTurn(url, delayMs);
    try {
      const res = await (client === "other" ? otherFetch : outFetch)(url, {
        ...init,
        headers: { "user-agent": USER_AGENT, ...(init.headers ?? {}) },
      });
      if ((res.status === 429 || res.status >= 500) && attempt < 4) {
        await sleep(delayMs * 2 ** attempt);
        continue;
      }
      if (res.status === 429) noteRefusal(url, "rate limited");
      else if (WATCHED.has(site) && await isChallenge(res)) noteRefusal(url, "bot check");
      else if (res.ok && slowdown.has(site)) {
        const eased = slowdownOf(site) * EASE;
        if (eased <= 1) slowdown.delete(site); else slowdown.set(site, eased);
      }
      return res;
    } catch (err) {
      if (attempt >= 4) throw err;
      await sleep(delayMs * 2 ** attempt);
    }
  }
}

export async function getJson<T>(url: string, delayMs = DEFAULT_DELAY_MS): Promise<T> {
  const hit = await cached(url);
  if (hit !== null) return JSON.parse(hit) as T;
  const res = await politeFetch(url, { headers: { accept: "application/json" } }, delayMs);
  const text = await res.text();
  if (!res.ok) throw new Error(`${res.status} from ${url}: ${text.slice(0, 200)}`);
  let parsed: T;
  try {
    parsed = JSON.parse(text) as T;
  } catch {
    throw new Error(`Not JSON from ${url} (likely a bot check page): ${text.slice(0, 120)}`);
  }
  await store(url, text);
  return parsed;
}

export async function getText(url: string, delayMs = DEFAULT_DELAY_MS, client: Client = "fetch"): Promise<string> {
  const hit = await cached(url);
  if (hit !== null) return hit;
  const res = await politeFetch(url, {}, delayMs, client);
  const text = await res.text();
  if (!res.ok) throw new Error(`${res.status} from ${url}`);
  await store(url, text);
  return text;
}

/** POSTs a JSON body and reads a JSON answer (not cached). */
export async function postJson<T>(
  url: string, body: unknown, delayMs = DEFAULT_DELAY_MS, client: Client = "fetch", headers: Record<string, string> = {},
): Promise<T> {
  const res = await politeFetch(url, {
    method: "POST", headers: { accept: "application/json", "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  }, delayMs, client);
  const text = await res.text();
  if (!res.ok) throw new Error(`${res.status} from ${url}: ${text.slice(0, 200)}`);
  try {
    return JSON.parse(text) as T;
  } catch {
    throw new Error(`Not JSON from ${url}: ${text.slice(0, 120)}`);
  }
}
