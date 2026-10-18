# richard-burhans/rung

https://github.com/richard-burhans/rung · Python 3.13 (Postgres, curl_cffi, pydoll) · MIT · last commit 2026-10-14

A polite scraping framework built on one Postgres database. It ships with a dispensary reference pipeline (state license lists, operators' own sites, then store menus) and a large set of cannabis normalization rules. The per-platform menu scrapers (Dutchie, Jane, Weedmaps, Leafly recipes) are kept in a private plugin and are not in this repo.

## Features in the README
- **"Cheapest method that works" ladder.** Each target (a store list, a menu) can be reached several ways, ranked by cost: static JSON, API, headless browser, AI extraction. The winner is saved per target and reused. The ladder is walked again only when the winner breaks, a cheaper method appears, or the target goes stale.
- **Three stages.**
  - Rosters: find each state's official license list (HTML, PDF, CSV, ArcGIS, Socrata) and extract it.
  - Operators' own sites: scrape each company's store locator, dedupe by street address, and diff against the state list (stores the list still shows that are gone, open stores it's missing).
  - Listings: snapshot each store's live menu and normalize it (standard categories and types, per-unit size and price).
- **Work queue in Postgres.** `SELECT … FOR UPDATE SKIP LOCKED` lets many workers split jobs with no broker. Leases, heartbeats and a reaper put a crashed worker's job back in the pool.
- **Rate limits and proxy health stored as rows** in the same database.
- **Scale per IP.** One egress IP and one rate limiter per worker. Expensive proxies only for platforms that a test shows are filtering.
- **Staggered re-checks** (Random Early Detection) so stores scraped on the same day don't all go stale and re-scrape in one burst.
- **"A zero that could mean blocked is never recorded as empty."** A soft block once returned "nothing here" and silently dropped most of a platform's data.
- **Honest by default.** Self-identifying User-Agent, no fingerprint spoofing (browser TLS impersonation exists but is off unless turned on), respects robots.txt.
- **Plugin seam.** Platform recipes load from a separate private package through the `rung.plugins` entry point. Without it those stages are stubs.
- **Examples.** A farmers-market domain with no network, and an open-access paper fetcher (arXiv, journal hosts, Unpaywall, PubMed Central).

## Features found only in the code
- **Why a method failed, in five kinds.** Unavailable (no data by this route), Blocked (403, 429, captcha, soft block), Broken (dead URL, changed payload, missing key), Unanswered (timeout) and Unequipped (this machine can't run it, e.g. no Chromium). Counts per method and outcome feed a health check.
- **Refusal detection on every response.** Recognizes edge challenges (for example Cloudflare's `cf-mitigated: challenge` header) and raises "refused" instead of returning an empty result. A paged menu walk that fails partway raises "truncated" instead of saving a fragment.
- **Keep the last good menu.** If a re-scrape returns less than half of the stored menu and the stored one is under 48 hours old, the old one is kept (it's usually a throttled partial fetch). A store that returns no menu for 30 days loses its current menu, but its history stays.
- **Price history.** An append-only `product_observations` table gets a new row only when price, potency, terpenes or cannabinoids change.
- **Medical vs adult-use price.** `price_channel` reads the medical price in medical-only states (AR, FL, MS, OK, PA, UT, WV). The code says Dutchie fills both lists in those states and they differed on 24,151 Florida variants. `menu_type_of` reads "medical" or "adult use" from the store name or Jane URL and returns nothing when the listing doesn't say.
- **Sale price.** The effective price is the lowest price field for that channel. The original price is recovered from Dutchie `special_price_med/rec`, Jane `discounted_price`, or Weedmaps' `original_price`.
- **Size parsing.** "eighth_ounce", "1/8 oz", "1/2 g", ".5g", "100mg", "1 oz" and multipacks ("5pk 0.5g", "5x0.5g" become 2.5 g). Unknown sizes stay blank and are never guessed. Only flower, pre-roll, vape and concentrate get price per gram.
- **Standard categories** from about 200 raw platform category strings: Pre-Roll, Vape, Capsule, Concentrate, Tincture, Beverage, Edible, Topical, Flower, Accessory, Other. Order matters (a "live resin cart" is a Vape). The product name can override a wrong raw category.
- **Second-level types.**
  - Concentrate: Live Rosin, Live Resin, Rosin, Diamonds, Sauce, Sugar, Badder/Budder, Shatter, Wax, Crumble, Hash, Kief, RSO/Oil, Distillate, Isolate, Moonrock.
  - Vape: Disposable, Pod, Cartridge.
  - The other categories have their own lists.
  - A flag marks when a type was filled in by default rather than read from the name.
- **"Infused" flag** for flower and pre-rolls (infused, moonrock, dusted, coated, distillate, kief, rosin, wax). It is blank when the name says nothing, never "Natural" by default.
- **Strain type cleanup** (Indica, Sativa, Hybrid, CBD). The code notes that Weedmaps defaulted strain type to "Indica" on 98.2% of rows.
- **Potency sanity check.** Flower under 5% THC is flagged unless it has 1% or more CBD. The published number is kept as-is.
- **Terpenes.** Names merged to a standard list, mg/g converted to %, and impossible totals repaired. Each product's dominant terpene is recorded.
- **Master product ID.** A hash of brand + name + size + type, plus the mg dose for edibles, so the same product can be matched across stores and over time.
- **Brand and name cleanup.** Strips "LLC" and similar endings, generic words ("Cannabis", "Dispensary"), a store's city or street on the end of its name. Flags junk and test rows.
- **Brand to parent company and storefront to corporate parent** (YAML crosswalks with sources). Generic names like "The Dispensary" or "Top Shelf" are not treated as one company across states.
- **Store dedupe.** Two rows are the same store if they share a normalized address + ZIP, a roughly 11 m coordinate cell, or a platform store id. Also a coarse 100 m same-operator merge. The richest platform wins when merging Dutchie, Weedmaps and Leafly pools.
- **Store lifecycle events.** Opened, closed and operator changed, computed from append-only store history. Relocations are reported but never merged automatically. Capture attempts are recorded so "not seen" isn't confused with "closed".
- **Offline geocoding** from city address-point files (median 19 m error) and Canadian road range files, with a cache.
- **Currency conversion** (Bank of Canada daily CAD to USD) at the rate on the observation date.
- **Medical-only state list and license-cap list** with citations.
- **Platform detection** on operators' homepages (`recon`), and web search to find an operator's own site.
- **Dutchie checks.** A command that checks whether Dutchie's persisted-query hash still works.
- **Run the analysis from a frozen Parquet file** through DuckDB instead of Postgres.
- **Virtual display** (Xvfb) for running a real browser window on a server.

## What matters for potHole
- **Oklahoma is a medical-only state.** Dutchie lists can carry a separate medical price, so potHole should read the medical price there. This lines up with Weedmaps marking every Oklahoma item "recreational" in the test data.
- **Keep the last good menu** when a refresh comes back short or empty, and never save a partial menu.
- **Price history table** that adds a row only when a price changes.
- **Size parser and category and concentrate-type lists** that can be reused almost as-is.
- **Master product ID** so the same product at two stores can be compared side by side.
- **Store lifecycle** to mark stores as closed instead of showing stale menus.
