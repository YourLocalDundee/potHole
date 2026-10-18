// node:fs for the phone app. Only the command-line ingest reads files (an area from a .geojson).
export function readFileSync(path: string): never {
  throw new Error(`The phone app can't read files (${path})`);
}
