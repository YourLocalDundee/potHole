# State dispensary registries

Joseph, 2026-10-17: "find the full US state registry of every single dispensary ... to be able to pull [from] as well to
be able to help complement the list of all the dispensaries". Each state's regulator lists the stores it licenses,
including stores no menu app lists (like the 9 Miami, OK stores with no menu anywhere). Researched 2026-10-17. The
checked rows were fetched from minime with potHole's User-Agent: read-only, and nothing was saved in potHole.

## Joseph's three states (checked)

| State | Source | How to read it | What's in it |
|---|---|---|---|
| Missouri | DCR's "Verified Dispensary" map, `services6.arcgis.com/Bd4MACzvEukoZ9mR/arcgis/rest/services/DCR_Verified_Dispensary_Map_layer/FeatureServer/0` | ArcGIS query, JSON (`query?where=1=1&outFields=*&f=json`) | **238 dispensaries**: name, license, address, city, zip, county, phone, website, lat/lon, last updated. Weedmaps lists 149 in Missouri and Dutchie 157. |
| Michigan | CRA's "Verify a License", `aca-prod.accela.com/MIMM/Cap/CapHome.aspx?module=Adult_Use` (and `module=Licenses` for medical) | A blank search, the "Download results" postback, then `GET /MIMM/Export2CSV.ashx` in the same session. Needs Referer and Origin headers. | **5,508 adult-use records; 838 active retailers** (plus 14 active microbusinesses and 5 tribal retailers). Columns: record number, type, name, address, expiry, status. No lat/lon (geocode). Weedmaps lists 532 in Michigan and Dutchie 589. The medical provisioning-center list wasn't pulled yet. |
| Oklahoma | OMMA Verify (Salesforce), already in `src/ingest/omma.ts` | `getBusinessLicenses` with `searchString` `DAAA`, paged | **4,850 dispensary licenses**, all statuses (active, expired, cancelled, suspended), 20 a page: number, name, type, status, expiry, address (unless hidden), phone, hours. Weedmaps lists 540 in Oklahoma. |

## Other states

"Checked" means fetched from minime; the rest come from web searches and are still to confirm.

| State | Source | Format | Notes |
|---|---|---|---|
| New York | data.ny.gov `jskf-tt3q` "Current OCM Licenses" | Socrata API, JSON/CSV (checked) | 693 retail, 462 conditional retail, 11 RO dispensary licenses; `operational_status`, address, county. No lat/lon seen. |
| Connecticut | data.ct.gov `42yd-3x3d` | Socrata API (checked) | 76 retail locations with lat/lon, type, license, address. |
| Massachusetts | masscannabiscontrol.com `/resource/l_licenses_commence_ops.json` | JSON/CSV (checked) | Licenses that started operating: name, phone, address, license number and type. Also `l_licenses_all_details_public`. |
| Washington | lcb.wa.gov "Frequently Requested Lists": `CannabisApplicants10132026.xlsx`, `MedicallyEndorsedRetailers10132026.xls` | Excel, weekly (link found) | The applicants file includes issued licenses ("Pending (Issued)" counts as active). Public-records lists can't be used commercially (RCW 42.56.070(8)). |
| Nevada | ccb.nv.gov/list-of-licensees: `Cannabis-Establishment-List-09.01.26.xlsx` | Excel, monthly (link found) | Tribal stores aren't listed. |
| Colorado | med.colorado.gov "Licensed Facilities" | Monthly lists | The page answered minime with 403; try from a browser. |
| Maine | maine.gov/dafs/ocp/open-data/adult-use | .xlsx / .csv | The page answered minime with 403; try from a browser. |
| California | search.cannabis.ca.gov | A search site with a public JSON API behind it | No official bulk file seen. |
| Illinois | IDFPR `all-cannabis-licenses.pdf` | PDF (updated 2026-02-20) | 277 active adult-use dispensaries. |
| Montana | revenue.mt.gov `Licensed-Dispensary-List.pdf` | PDF, monthly | Name, city, phone, medical or adult-use. No street address. |
| Oregon | OLCC marijuana pages, interactive retailer map | Map; the old PDF is from 2024-01 | The map's data feed is still to find. |
| Arizona | ADHS "Licensed Marijuana Establishments" | PDF; the copy found is from 2021 | Current copy still to find. |
| New Jersey | CRC "Find a Dispensary" | Web directory and maps | |
| Maryland | MCA Public Data Dashboard | Dashboard | |
| Ohio | DCC dispensary map | Map | |
| Pennsylvania | PASDA "PA Medical Marijuana Dispensaries" layer (2025) | GIS layer | Medical only. |
| Florida | knowthefactsmmj.com/MMTC | Web pages per company | Medical only. |
| Utah | medicalcannabis.utah.gov/pharmacies | Web page | About 15 pharmacies. |
| South Dakota | doh.sd.gov establishments list | Web page | Name, DBA, town. |
| Mississippi | mmcp.ms.gov/search_business | Search page | |
| Rhode Island | ccc.ri.gov licensed compassion centers | Web page | 7 centers. |
| Minnesota | OCM | Not found yet | Retail opened 2025. |
| New Mexico | rld.nm.gov/cannabis | Not found yet | About 276 retail licenses (2024). |
| Michigan medical, Vermont, Alaska, Arkansas, Louisiana, Delaware, Virginia, West Virginia, North Dakota, New Hampshire, Hawaii, DC, Kentucky, Alabama, Texas, Georgia | | Not found yet | Small programs (a few to about 40 stores each), or not looked up yet. |

## How it would work in potHole (to plan with Joseph)

- A "registry" source per state, refreshed weekly, that adds licensed stores and matches them to the stores the apps list
  (the same store scoring as today).
- Stores only the registry knows show up with "no menu online", like the stores in Miami, OK with no menu anywhere.
- An app store with no matching active license could be marked. Stores whose license has expired or been suspended
  already are for OMMA (`licenses`).
- Michigan's and New York's lists have no map position, so they'd need geocoding. The US Census geocoder is free and
  takes batches of up to 10,000.

## Built (2026-10-17, Joseph: "next")

- `src/ingest/registry.ts`: one reader per state (`REGISTRY_STATES`: MO, MI, OK) and the Census batch geocoder.
  - **Missouri:** the ArcGIS layer, 1,000 a page.
  - **Michigan:** adult-use (`module=Adult_Use`) and medical (`module=Licenses`) downloads; active retailers, microbusinesses
    and provisioning centers.
  - **Oklahoma:** `OmmaVerify.listAll("DAAA", 100)` (OMMA refuses 200 a page), active and unexpired, with an address. OMMA
    addresses read "street, town, county, zip".
  - Licenses at one address are one storefront; its id is the state plus the normalized address.
- The `registry` refresh source (`ingestRegistry` in `src/ingest/run.ts`), area args `{inState: "MO"}`:
  - matched to app stores with the usual store scoring;
  - the rest are added as stores with no menu online;
  - a storefront the geocoder can't place is only linked to an app store at the same address, never added on its own;
  - map positions are kept between runs;
  - two lists in a row without a storefront note it as closed.
- Last in `SOURCE_PRIORITY`, so app names and pins win. Not in `MENU_PRIORITY` (no menus).
- Checked from the PC (`npx tsx scripts/registry-check.ts MO|MI|OK`, nothing saved):
  - **Missouri:** 238 storefronts, 227 with the state's own map position.
  - **Michigan:** 857 adult-use and 85 medical licenses, which make 859 storefronts; the Census placed 778.
- **First live run, Missouri (2026-10-17):** 238 storefronts in 26 s: 148 matched to app stores, 79 added with no menu online,
  11 without a map position. Name check on matches whose names differ (e.g. "C Cannabis Dispensary" = Codes): all were the
  same street address. Missouri lists several trade names in one field; only the first is kept.

## More states (2026-10-18, "build the rest")

Read the same way, weekly, and checked from the PC (`npx tsx scripts/registry-check.ts ST`, nothing saved):

| State | Source | Licensed storefronts | Placed on the map |
|---|---|---|---|
| New York | data.ny.gov `jskf-tt3q`, operational dispensaries | 651 | 617 (Census) |
| Connecticut | data.ct.gov `42yd-3x3d` | 75 | 75 (the state's own) |
| Massachusetts | masscannabiscontrol.com `l_licenses_commence_ops`: active retailers, medical centers, microbusinesses | 442 | 409 (Census) |
| Washington | LCB `CannabisApplicants*.xlsx` (linked from lcb.wa.gov/node/1438): retailers "(ISSUED)" | 457 | 430 (Census) |
| California | DCC's `RetailerLocationSearch` (as-dcc-pub-cann-w-p-002.azurewebsites.net), active | 1,299 | 1,299 (the state's own) |

Left out:
- **Nevada:** its Excel list has names and counties but no addresses.
- **Colorado and Maine:** their pages refuse potHole.
- **PDF and map-only states:** Illinois, Montana, Oregon, Arizona and the others in the table above.
