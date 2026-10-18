# xerohour/CanaData

https://github.com/xerohour/CanaData · Python (requests, pandas) · last commit 2026-09-21

Pulls every Weedmaps storefront and delivery listing and every menu item for a city or state into CSV files, then filters them into HTML reports.

## Features in the README
- **Search by location slug** (a city like `los-angeles` or a state like `colorado`), all 50 states, or a list of slugs from a file.
- **Command-line flags.** Quick start with a slug, troubleshooting mode, fetch all Weedmaps brands, fetch all strains (marked unreliable).
- **Desktop GUI.** Guided setup, live logs and progress, safe cancel, and a button to open the output folder.
- **Speed and politeness.** Several locations at once (`MAX_WORKERS`), a rate limit setting, memory and disk caching, and faster flattening with pandas.
- **Output.** A dated folder with one CSV of every menu item (price, THC % and so on, flattened) and one CSV of every location.
- **Parser (`CanaParse.py`).** Turns the CSV into HTML and email-friendly reports using filter rules in JSON.
  - Example rule "Premium Concentrates": price per gram at or under $50, category Concentrate, THC at least 80%, and excluding names with "vape" or "cartridge".
- **Published reports** on GitHub Pages (Colorado, June 2026).
- **Security.** The cache uses JSON instead of pickle, and report HTML is sanitized against script injection.

## Features found only in the code
- **Weedmaps endpoints used.**
  - `api-g.weedmaps.com/discovery/v1/listings` with filters for storefront or delivery and region slug, paged by offset.
  - Discovery `menu_items` per listing, falling back to the older `weedmaps.com/api/web/v1/listings/{slug}/menu?type=…`.
  - `/discovery/v1/brands` and `/discovery/v1/strains`.
- **406 fallback.** When Weedmaps answers 406 (its bot check), the request is retried through `curl` with browser-like headers (Origin and Referer weedmaps.com). potHole's plain requests to Weedmaps work without it.
- **Leafly through Apify.** Runs a paid Apify scraper actor (50 stores per run, with products, using Apify proxies). Needs `APIFY_TOKEN`.
- **CannMenus client.** A paid menu-data API (`api.cannmenus.com/v1`, `X-Token` header).
  - Endpoints: retailers by state, a retailer's normalized menu, and product search grouped by SKU.
  - The research doc describes it as combining menus from many POS and menu systems into one format.
- **`WEEDMAPS_API_RESEARCH.md`.** Notes on Weedmaps' public and partner APIs, product ids that can cross-reference platforms, the 406 error, and other sources (Leafly, CannMenus, Green Check, state data portals such as Pennsylvania's dispensary list on data.gov).
- **Reports.** Store avatar images and a Content-Security-Policy header. A per-run list of slugs that returned zero listings.
- **Settings in `.env`.** Page size, retries, retry delay, timeout, cache TTLs and size, chunk size, and a streaming threshold for big states.
- **Benchmarks and stress tests** for the scraper.

## What matters for potHole
- **Saved filter rules in JSON,** for example "concentrates ≤ $X/g, THC ≥ 80%, exclude vape/cart". That fits potHole's saved searches.
- **Storefront vs delivery as a filter.** Weedmaps listings carry both. potHole currently pulls dispensaries only.
- **CannMenus is the one "data API" in these repos that sells combined menus to outside apps.** It's the closest match to the "our own API keys" plan, but it is paid. I have not checked its price or terms.
- **A cache with TTL** for Weedmaps responses.
