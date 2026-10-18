// State license registries: every dispensary a state licenses, including stores no menu app lists (PLAN-REGISTRIES.md;
// Joseph, 2026-10-17: "find the full US state registry of every single dispensary ... to help complement the list of
// all the dispensaries"). One reader per state. Each returns the state's open storefronts, one per address (a store with
// an adult-use and a medical license is one store), with a map position when the state gives one.
import { politeFetch } from "./http";
import { OmmaVerify } from "./omma";
import { normalizeAddress } from "../lib/normalize";

export interface RegistryStore {
  /** Stable per storefront: the state and the normalized street address. */
  id: string;
  name: string;
  address: string | null;
  city: string | null;
  state: string;
  zip: string | null;
  phone: string | null;
  website: string | null;
  licenses: { number: string; type: string | null; status: string | null; expires: string | null }[];
  lat: number | null;
  lon: number | null;
}

export const REGISTRY_STATES = ["MO", "MI", "OK"] as const;
export type RegistryState = (typeof REGISTRY_STATES)[number];

const DELAY_MS = 2000;

/** "14470 Livernois AVE Suite D, Detroit MI 48238" -> street, city, state, zip. */
export function splitAddress(full: string): { street: string; city: string | null; state: string | null; zip: string | null } {
  const m = full.trim().match(/^(.*?),\s*([^,]+?),?\s+([A-Z]{2})\s+(\d{5})(?:-\d{4})?$/i);
  if (!m) return { street: full.trim(), city: null, state: null, zip: null };
  return { street: m[1].trim(), city: m[2].trim(), state: m[3].toUpperCase(), zip: m[4] };
}

/** Folds licenses at one address into one storefront; the first record's name wins (callers list retail first). */
function byAddress(state: string, rows: (Omit<RegistryStore, "id" | "licenses"> & { license: RegistryStore["licenses"][0] })[]) {
  const out = new Map<string, RegistryStore>();
  for (const { license, ...r } of rows) {
    const key = `${state}:${normalizeAddress(`${r.address ?? ""} ${r.city ?? ""}`) || r.name.toLowerCase()}`;
    const have = out.get(key);
    if (have) {
      have.licenses.push(license);
      have.phone ??= r.phone;
      have.website ??= r.website;
      have.lat ??= r.lat;
      have.lon ??= r.lon;
    } else out.set(key, { ...r, id: key, licenses: [license] });
  }
  return [...out.values()];
}

// ---- Missouri: DCR's "Verified Dispensary" map (an ArcGIS layer; the state's own map reads it) ----

const MO_LAYER = "https://services6.arcgis.com/Bd4MACzvEukoZ9mR/arcgis/rest/services/DCR_Verified_Dispensary_Map_layer/FeatureServer/0";

async function missouri(): Promise<RegistryStore[]> {
  const rows: Parameters<typeof byAddress>[1] = [];
  for (let offset = 0; ; offset += 1000) {
    const url = `${MO_LAYER}/query?where=1%3D1&outFields=*&outSR=4326&resultOffset=${offset}&resultRecordCount=1000&f=json`;
    const res = await politeFetch(url, {}, DELAY_MS);
    if (!res.ok) throw new Error(`${res.status} from Missouri's dispensary map`);
    /* eslint-disable-next-line @typescript-eslint/no-explicit-any */
    const j = (await res.json()) as { features?: { attributes: Record<string, any> }[]; error?: { message: string }; exceededTransferLimit?: boolean };
    if (j.error) throw new Error(`Missouri's dispensary map: ${j.error.message}`);
    for (const { attributes: a } of j.features ?? []) {
      if (!a.Dispensary || !a.License) continue;
      rows.push({
        // "High Profile Cannabis Shop; High Profile", "C Cannabis Dispensary, Codes Cannabis": the names it trades under.
        name: String(a.Dispensary).split(/[;,]/)[0].trim(), address: a.Address?.trim() || null, city: a.City?.trim() || null, state: "MO",
        zip: a.Zip_code ? String(a.Zip_code).slice(0, 5) : null, phone: a.Phone_Number || null, website: a.Website || null,
        lat: typeof a.latitude === "number" ? a.latitude : null, lon: typeof a.longitude === "number" ? a.longitude : null,
        license: { number: String(a.License).trim().toUpperCase(), type: "Dispensary", status: "Verified", expires: null },
      });
    }
    if (!j.exceededTransferLimit) break;
  }
  return byAddress("MO", rows);
}

// ---- Michigan: CRA's "Verify a License" (Accela). A blank search, then its "Download results" CSV ----

const MI_ACA = "https://aca-prod.accela.com/MIMM/Cap/CapHome.aspx";

/** An ASP.NET page session: keeps its cookies and posts its form back the way a browser would. */
class FormSession {
  private cookies = new Map<string, string>();
  constructor(private origin: string) {}

  async fetch(url: string, init: RequestInit = {}): Promise<Response> {
    for (let hops = 0; ; hops++) {
      const res = await politeFetch(url, {
        ...init, redirect: "manual",
        headers: { ...(init.headers ?? {}), cookie: [...this.cookies].map(([k, v]) => `${k}=${v}`).join("; ") },
      }, DELAY_MS);
      for (const c of res.headers.getSetCookie?.() ?? []) {
        const [kv] = c.split(";");
        const i = kv.indexOf("=");
        if (i > 0) this.cookies.set(kv.slice(0, i).trim(), kv.slice(i + 1).trim());
      }
      const loc = res.headers.get("location");
      if (res.status >= 300 && res.status < 400 && loc && hops < 5) {
        url = new URL(loc, url).toString();
        init = {};
        continue;
      }
      return res;
    }
  }

  /** The page's form fields (inputs and selected options), as a browser would send them. */
  static fields(page: string): URLSearchParams {
    const f = new URLSearchParams();
    const un = (s: string) => s.replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&#39;/g, "'");
    for (const m of page.matchAll(/<input([^>]*)>/g)) {
      const a = m[1];
      const name = a.match(/name="([^"]+)"/)?.[1];
      const type = (a.match(/type="([^"]+)"/)?.[1] ?? "text").toLowerCase();
      if (!name || ["submit", "button", "image", "checkbox", "radio"].includes(type)) continue;
      f.set(un(name), un(a.match(/value="([^"]*)"/)?.[1] ?? ""));
    }
    for (const m of page.matchAll(/<select[^>]*name="([^"]+)"[^>]*>([\s\S]*?)<\/select>/g)) {
      const sel = m[2].match(/<option[^>]*selected="selected"[^>]*value="([^"]*)"/) ?? m[2].match(/<option[^>]*value="([^"]*)"[^>]*selected/);
      f.set(un(m[1]), un(sel?.[1] ?? ""));
    }
    return f;
  }

  async postBack(url: string, page: string, target: string): Promise<string> {
    const f = FormSession.fields(page);
    f.set("__EVENTTARGET", target);
    f.set("__EVENTARGUMENT", "");
    const res = await this.fetch(url, {
      method: "POST", body: f.toString(),
      // Accela refuses a post without these ("Potential cross-site request forgery attacks").
      headers: { "content-type": "application/x-www-form-urlencoded", referer: url, origin: this.origin },
    });
    if (!res.ok) throw new Error(`${res.status} from Michigan's license search`);
    return res.text();
  }
}

/** A small CSV reader: quoted fields, doubled quotes, commas and newlines inside quotes. */
export function parseCsv(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [], field = "", quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { field += '"'; i++; }
      else if (c === '"') quoted = false;
      else field += c;
    } else if (c === '"') quoted = true;
    else if (c === ",") { row.push(field); field = ""; }
    else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(field); field = "";
      if (row.some((x) => x !== "")) rows.push(row);
      row = [];
    } else field += c;
  }
  row.push(field);
  if (row.some((x) => x !== "")) rows.push(row);
  return rows;
}

async function michiganList(module: "Adult_Use" | "Licenses"): Promise<Record<string, string>[]> {
  const url = `${MI_ACA}?module=${module}&TabName=${module}`;
  const s = new FormSession("https://aca-prod.accela.com");
  const first = await s.fetch(url);
  if (!first.ok) throw new Error(`${first.status} from Michigan's license search`);
  const results = await s.postBack(url, await first.text(), "ctl00$PlaceHolderMain$btnNewSearch");
  const target = results.match(/(ctl00\$PlaceHolderMain\$dgvPermitList\$gdvPermitList\$gdvPermitListtop4btnExport)/)?.[1];
  if (!target) throw new Error("Michigan's license search changed: no Download results link");
  // The export button stores the whole result on the server; the page's script then fetches it from Export2CSV.ashx.
  await s.postBack(url, results, target);
  const csv = await s.fetch(`https://aca-prod.accela.com/MIMM/Export2CSV.ashx?flag=${Date.now() % 10000}`);
  if (!csv.ok || !/csv/i.test(csv.headers.get("content-type") ?? "")) throw new Error(`${csv.status} from Michigan's license download`);
  const [head, ...rows] = parseCsv((await csv.text()).replace(/^﻿/, ""));
  return rows.map((r) => Object.fromEntries(head.map((h, i) => [h.trim(), (r[i] ?? "").trim()])));
}

const usDate = (d: string) => {
  const m = d.match(/^(\d{1,2})\/(\d{1,2})\/(\d{4})$/);
  return m ? `${m[3]}-${m[1].padStart(2, "0")}-${m[2].padStart(2, "0")}` : null;
};

async function michigan(log?: (l: string) => void): Promise<RegistryStore[]> {
  const rows: Parameters<typeof byAddress>[1] = [];
  // Adult-use first, so a store with both licenses keeps its adult-use name.
  for (const kind of ["Adult_Use", "Licenses"] as const) {
    const list = await michiganList(kind);
    let kept = 0;
    for (const r of list) {
      const type = r["Record Type"] ?? "";
      // Retailers, microbusinesses (they sell what they grow) and medical provisioning centers; open ones only.
      if (!/Retailer|Microbusiness|Provisioning Center/i.test(type) || !/^Active/i.test(r.Status ?? "")) continue;
      if (!r.Address) continue;
      const a = splitAddress(r.Address);
      rows.push({
        name: r["License Name"] || r["Record Number"], address: a.street, city: a.city, state: "MI", zip: a.zip,
        phone: null, website: null, lat: null, lon: null,
        license: { number: r["Record Number"], type, status: r.Status, expires: usDate(r["Expiration Date"] ?? "") },
      });
      kept++;
    }
    log?.(`registry MI: ${list.length} ${kind === "Adult_Use" ? "adult-use" : "medical"} records, ${kept} open storefront licenses`);
  }
  return byAddress("MI", rows);
}

// ---- Oklahoma: OMMA Verify, every DAAA (dispensary) license ----

async function oklahoma(log?: (l: string) => void): Promise<RegistryStore[]> {
  // OMMA's search pages no further than 2,000 results (Salesforce's limit), so it's split by the license number's next
  // characters ("DAAA-A", "DAAA-B", ...), and a piece that reaches the limit is split again. 100 a page (it refuses 200).
  const verify = new OmmaVerify();
  const byNumber = new Map<string, Awaited<ReturnType<OmmaVerify["listAll"]>>[0]>();
  const chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  const pieces = [...chars].map((c) => `DAAA-${c}`);
  while (pieces.length) {
    const prefix = pieces.shift()!;
    let got;
    try {
      got = await verify.listAll(prefix, 100);
    } catch (e) {
      if (prefix.length >= 9) throw e;
      pieces.unshift(...[...chars].map((c) => prefix + c));
      continue;
    }
    for (const r of got) if (r.licenseNumber.startsWith(prefix)) byNumber.set(r.licenseNumber, r);
  }
  const all = [...byNumber.values()];
  const today = new Date().toISOString().slice(0, 10);
  const active = all.filter((r) => /^active/i.test(r.status ?? "") && /dispensar/i.test(r.licenseType ?? "Dispensary") &&
    (!r.expiresOn || r.expiresOn >= today));
  const open = active.filter((r) => r.address);
  // OMMA lets a licensee keep its address private; those can't be placed or matched.
  log?.(`registry OK: ${all.length} dispensary licenses, ${active.length} active and unexpired, ` +
    `${active.length - open.length} of them with the address kept private`);
  return byAddress("OK", open.map((r) => {
    // "2264 Highway 412, Colcord, Delaware, 74338": street, town, county, zip.
    const parts = r.address!.split(/\s*,\s*/);
    const zip = /^\d{5}/.test(parts.at(-1) ?? "") ? parts.pop()!.slice(0, 5) : null;
    if (parts.length >= 3) parts.pop(); // the county
    const city = parts.length >= 2 ? parts.pop()! : null;
    return {
      name: r.tradeName || r.legalName || r.licenseNumber, address: parts.join(", "), city, state: "OK", zip,
      phone: r.phone, website: null, lat: null, lon: null,
      license: { number: r.licenseNumber, type: r.licenseType, status: r.status, expires: r.expiresOn },
    };
  }));
}

export async function listRegistry(state: RegistryState, log?: (l: string) => void): Promise<RegistryStore[]> {
  if (state === "MO") return missouri();
  if (state === "MI") return michigan(log);
  return oklahoma(log);
}

// ---- Map positions: the US Census Bureau's geocoder (free, batches of up to 10,000 addresses) ----

const CENSUS_BATCH = "https://geocoding.geo.census.gov/geocoder/locations/addressbatch";

/** Fills in lat/lon for stores without one. Addresses the Census can't place stay without (and aren't saved). */
export async function geocode(stores: RegistryStore[], log?: (l: string) => void): Promise<void> {
  const need = stores.filter((s) => s.lat == null && s.address && s.city);
  for (let i = 0; i < need.length; i += 1000) {
    const part = need.slice(i, i + 1000);
    const q = (v: string | null) => `"${(v ?? "").replace(/"/g, "")}"`;
    const csv = part.map((s, n) => [String(i + n), q(s.address), q(s.city), q(s.state), q(s.zip)].join(",")).join("\n");
    const form = new FormData();
    form.set("benchmark", "Public_AR_Current");
    form.set("addressFile", new Blob([csv], { type: "text/csv" }), "addresses.csv");
    const res = await politeFetch(CENSUS_BATCH, { method: "POST", body: form }, DELAY_MS);
    if (!res.ok) throw new Error(`${res.status} from the Census geocoder`);
    let placed = 0;
    for (const r of parseCsv(await res.text())) {
      const s = need[Number(r[0])];
      const m = (r[5] ?? "").match(/^(-?[\d.]+),(-?[\d.]+)$/);
      if (s && r[2] === "Match" && m) { s.lon = Number(m[1]); s.lat = Number(m[2]); placed++; }
    }
    log?.(`registry: the Census placed ${placed} of ${part.length} addresses`);
  }
}
