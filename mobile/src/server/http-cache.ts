// The phone app keeps no response cache (stands in for src/ingest/http-cache.ts).
export function setCacheHours() {}
export async function cached(): Promise<string | null> {
  return null;
}
export async function store() {}
export async function pruneCache(): Promise<number> {
  return 0;
}
