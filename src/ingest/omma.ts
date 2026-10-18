// OMMA (Oklahoma Medical Marijuana Authority) license lookups. OMMA publishes no downloadable list;
// its "OMMA Verify" page (a Salesforce site) searches one license at a time. This makes the same
// search the page makes for a visitor: one request per license number potHole already has, with
// potHole's User-Agent and a pause between requests (HANDOFF.md, "Step 3 checks").
import { politeFetch } from "./http";

const BASE = "https://medportal.omma.ok.gov";
const PAGE = "/s/verify-license-number";
const DELAY_MS = 3000;

export interface LicenseRecord {
  licenseNumber: string;
  licenseType: string | null;
  status: string | null;
  legalName: string | null;
  tradeName: string | null;
  address: string | null;
  phone: string | null;
  hours: string | null;
  expiresOn: string | null; // YYYY-MM-DD
}

interface Session { fwuid: string; app: string }

/** The framework id and app version the page's own script sends; they change with Salesforce releases. */
async function session(): Promise<Session> {
  const res = await politeFetch(`${BASE}${PAGE}`, {}, DELAY_MS);
  const html = await res.text();
  if (!res.ok) throw new Error(`${res.status} from OMMA Verify`);
  const find = (plain: RegExp, encoded: RegExp) => {
    const m = html.match(plain) ?? html.match(encoded);
    return m ? decodeURIComponent(m[1]) : null;
  };
  const fwuid = find(/"fwuid":"([^"]+)"/, /fwuid%22%3A%22([^%]+)%22/);
  const app = find(
    /"APPLICATION@markup:\/\/siteforce:communityApp":"([^"]+)"/,
    /APPLICATION%40markup%3A%2F%2Fsiteforce%3AcommunityApp%22%3A%22([^%]+)%22/,
  );
  if (!fwuid || !app) throw new Error("OMMA Verify's page changed: no fwuid in it");
  return { fwuid, app };
}

/* eslint-disable @typescript-eslint/no-explicit-any */
async function search(
  s: Session, searchString: string, offsetSize = 0, pageSize = 20,
): Promise<{ records: any[]; outOfSync: boolean }> {
  const message = {
    actions: [{
      id: "1;a", descriptor: "aura://ApexActionController/ACTION$execute", callingDescriptor: "UNKNOWN",
      params: {
        namespace: "", classname: "OMMA_VerifyLicenseNumberController", method: "getBusinessLicenses",
        params: { searchString, offsetSize, pageSize }, cacheable: false, isContinuation: false,
      },
    }],
  };
  const context = {
    mode: "PROD", fwuid: s.fwuid, app: "siteforce:communityApp",
    loaded: { "APPLICATION@markup://siteforce:communityApp": s.app }, dn: [], globals: {}, uad: true,
  };
  const body = new URLSearchParams({
    message: JSON.stringify(message), "aura.context": JSON.stringify(context), "aura.pageURI": PAGE, "aura.token": "null",
  }).toString();
  const res = await politeFetch(`${BASE}/s/sfsites/aura?r=1&aura.ApexAction.execute=1`, {
    method: "POST", headers: { "content-type": "application/x-www-form-urlencoded;charset=UTF-8" }, body,
  }, DELAY_MS);
  const text = await res.text();
  if (/clientOutOfSync/.test(text)) return { records: [], outOfSync: true };
  if (!res.ok) throw new Error(`${res.status} from OMMA Verify`);
  let j: any;
  try {
    j = JSON.parse(text.replace(/^while\(1\);/, ""));
  } catch {
    throw new Error(`Not JSON from OMMA Verify: ${text.slice(0, 120)}`);
  }
  const a = j.actions?.[0];
  if (a?.state !== "SUCCESS") throw new Error(`OMMA Verify: ${JSON.stringify(a?.error ?? a?.state).slice(0, 200)}`);
  return { records: a.returnValue?.returnValue?.records ?? [], outOfSync: false };
}

const usDate = (d: unknown) => {
  const m = String(d ?? "").match(/^(\d{2})\/(\d{2})\/(\d{4})$/);
  return m ? `${m[3]}-${m[1]}-${m[2]}` : null;
};

const toRecord = (r: any): LicenseRecord => ({
  licenseNumber: String(r.licenseNumber).toUpperCase(),
  licenseType: r.licenseType ?? null,
  status: r.licenseStatus ?? null,
  legalName: r.legalEntityName ?? null,
  tradeName: r.tradeName ?? null,
  // OMMA lets a licensee keep the address private (addressDisclosure false).
  address: r.addressDisclosure === false ? null : r.physicalAddress ?? null,
  phone: r.telephoneNumber ?? null,
  hours: r.hoursOfOperation ?? null,
  expiresOn: usDate(r.expirationDate),
});

/** OMMA Verify lookups, one license at a time, or every license a search finds. */
export class OmmaVerify {
  private s: Session | null = null;

  /**
   * Every license the search finds, page by page ("DAAA" finds every dispensary license, in every status), the way
   * the page's own Next button pages through them.
   */
  async listAll(searchString: string, pageSize: number, log?: (line: string) => void): Promise<LicenseRecord[]> {
    const out: LicenseRecord[] = [];
    for (let offset = 0; ; offset += pageSize) {
      this.s ??= await session();
      let res = await search(this.s, searchString, offset, pageSize);
      if (res.outOfSync) {
        this.s = await session();
        res = await search(this.s, searchString, offset, pageSize);
      }
      out.push(...res.records.map(toRecord));
      if (offset > 0 && offset % (pageSize * 20) === 0) log?.(`omma: ${out.length} licenses read`);
      if (res.records.length < pageSize) return out;
    }
  }

  /** The license's record, or null when OMMA Verify has no such license. */
  async lookup(licenseNumber: string): Promise<LicenseRecord | null> {
    this.s ??= await session();
    let res = await search(this.s, licenseNumber);
    if (res.outOfSync) {
      this.s = await session();
      res = await search(this.s, licenseNumber);
    }
    const r = res.records.find((x) => String(x.licenseNumber).toUpperCase() === licenseNumber.toUpperCase());
    return r ? toRecord(r) : null;
  }
}
