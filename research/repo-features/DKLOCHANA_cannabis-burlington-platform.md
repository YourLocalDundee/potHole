# DKLOCHANA/cannabis-burlington-platform

https://github.com/DKLOCHANA/cannabis-burlington-platform · Python (FastAPI, SQLAlchemy, Playwright, rapidfuzz) + Next.js 15 (Tailwind, shadcn/ui, TanStack Query) · last commit 2026-05-24

Price comparison and store discovery for 26 licensed stores around Burlington, Ontario. It was built as a technical exercise for the same brief as the MunasingheMGP repo.

## Features in the README
- **Three sources.**
  - HiBuddy.ca: store list, daily menus and prices, coordinates from JSON-LD, phone, address.
  - Ontario Cannabis Store's Shopify API: a master catalog of about 7,500 products with THC/CBD, images, descriptions, and new arrivals from `published_at`.
  - The regulator's (AGCO) table: license number, "Authorized to Open" status and official address, checked monthly.
- **Database.** Store and product tables, a latest-price table (regular price, sale price, discount %, "typical nearby" price, in stock), an append-only price history, a new-launches table, and a `pipeline_runs` table.
- **Promo duration.** First seen and last seen dates per sale, with a computed column for how many days it's been running.
- **Freshness.** Every job writes a run row. A `/api/pipeline/freshness` endpoint feeds a "Last refreshed N hours ago" footer.
- **Schedule.** OCS catalog daily, promo durations daily, HiBuddy store details weekly, license status monthly (systemd timers).
- **"Available locally only" filter,** on by default. About 5,800 catalog products aren't stocked by any local store.
- **Language filter.** The catalog lists each product in English and French. The language is detected and English is shown by default.
- **Deploy.** Docker, GitHub Actions CI, images on GHCR, AWS EC2 + RDS, nginx. A live demo and API docs are linked.
- **Known limitations.** Store hours and owner names are not filled in yet. Leafly and Weedmaps are planned for hours.

## Features found only in the code
- **Product matching between store menus and the master catalog.**
  - First pass: rapidfuzz `token_sort_ratio` at 75–85%.
  - Second pass: exact image-URL match, French-to-English word mapping ("Pré-roulé" to "Pre-Roll"), brand case cleanup, and a 72% threshold for products not yet matched.
  - Matches are split into high and low confidence.
- **"Typical nearby" price** scraped per product per store, to compare a store's price with the area.
- **Product list API.**
  - Filters: category, brand, min/max price, on sale and text.
  - Sort by any key, with "-" for descending.
  - Toggles for "available locally only", description language and "hide products with no image".
- **"Which stores carry this product"** endpoint.
- **New arrivals** in a chosen window (1–365 days).
- **Homepage "featured" endpoint.** Top deals with at least 20% off, plus new arrivals from the last 14 days.
- **Unified search** across products and stores.
- **Store hours helper.** Weekly hours stored as JSON (`mon: "10:00-21:00"`), today's hours and an "open now" check.
- **Light/dark theme toggle,** skeleton loaders, empty states and pagination controls.
- **Health endpoint** that checks the database.

## What matters for potHole
- **"Open now" from stored weekly hours.**
- **How long a sale has been running** (first and last seen).
- **"Typical price nearby"** next to each price.
- **Freshness footer** fed by a run log.
- **Fuzzy product matching** with an image-URL shortcut, if potHole ever matches products across Weedmaps, Leafly and Dutchie.
