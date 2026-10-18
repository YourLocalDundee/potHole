# MunasingheMGP/cannabis-price-finder-burlington

https://github.com/MunasingheMGP/cannabis-price-finder-burlington · Python (FastAPI, pandas, BeautifulSoup) + Next.js 14 · last commit 2026-05-09

Price comparison and store finder for licensed stores within 35 km of Burlington, Ontario.

## Features in the README
- **Three-step pipeline.**
  1. Licensed store list from the Ontario regulator's (AGCO) ArcGIS service, filtered to 35 km.
  2. Phone and hours scraped from each store's website.
  3. Products and prices scraped from BestBangForYourBud.ca.
- **Runs on a schedule.** Default every 168 hours, configurable.
  - Manual trigger: `POST /api/pipeline/run`.
  - Live status and run history with step-level detail, saved to a `pipeline_run_log` table.
- **API.**
  - Stores: filter by city, with pagination.
  - Store detail with all its products.
  - Products: filter by brand, city and min/max price.
  - Product detail with every store that carries it and its price there.
  - Deals (on sale or promo), keyword search across products, brands and stores, and summary stats.
- **Pages.** Home (stats, featured deals, nearby stores), product grid with filters, product detail, store list (address, phone, hours), store detail, deals and search.
- **Swagger and ReDoc API docs.**
- **Known limitations listed in the README.** Hardcoded database credentials, no JavaScript rendering, and no auth on the pipeline trigger.

## Features found only in the code
- **Regulator layer auto-detection.** Picks the newest "Authorized_to_open" layer from AGCO's ArcGIS server, with a fixed fallback.
- **Distance.** Haversine distance in km from Burlington is saved on each store, and store lists are sorted by it.
- **Category filter by keyword** (`CATEGORY_KEYWORDS`). Searches product names with ILIKE because the source has no category field.
- **Sale detection from two prices.** When a card shows two prices, the higher is "regular" and the lower is "sale". The promo end date is pulled from the text, or "end date not listed".
- **Size/format** taken from the second line of the product name.
- **Phone and hours extraction** with regex and "hour/schedule/open" class matching.
- **Store slugs** for URLs.

## What matters for potHole
- **Official licensed-store list as a source of truth.** Oklahoma's OMMA publishes a licensed dispensary list that potHole could use the same way, to catch stores the aggregators miss and stores that closed.
- **"Every store that carries this product, with its price"** detail page.
- **Pipeline run log** with step-level status.
