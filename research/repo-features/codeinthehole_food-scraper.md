# codeinthehole/food-scraper

https://github.com/codeinthehole/food-scraper · Python 3.13 (click, BeautifulSoup, matplotlib) · last commit 2026-10-14

A "git scraper" that checks Ocado prices for a fixed product list every day, records changes in a JSON file in the repo, and draws price charts.

## Features in the README
- **Daily price check** for products listed in `data/products.json`, run by GitHub Actions.
- **Change-only history.** A price is added to `data/archive.json` only when it changed.
- **Generated documents.** A page per product, a timeline of all changes, and an overview page with every chart.
- **Price charts** (PNG per product), generated an hour after the price check.
- **Every change is a git commit,** so the commit log is a browsable price history.
- **CLI (`chow`).** Fetch one price, update the archive, generate product pages, timeline, charts and overview.
- **Smoke test** that writes only to /tmp.
- **Unit, integration (live API, skipped by default) and functional tests,** plus ruff and mypy.

## Features found only in the code
- **Price read from the product page** (`data-test="price-container"`) and stored in pence to avoid rounding.
- **"No longer available" tracking.** Products that can't be fetched are marked `removed`, and the timeline lists them.
- **New products** start a fresh history on first sight.
- **Change summary** printed after each run, which becomes the commit message.

## What matters for potHole
- **Store a price row only when it changes,** and mark items that drop off a menu as "removed" instead of deleting them. This matches the rung repo's approach.
- **Timeline of price changes** across all watched items.
- **Money stored as integer cents.**
