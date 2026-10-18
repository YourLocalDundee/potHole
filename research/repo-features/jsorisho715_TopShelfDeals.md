# jsorisho715/TopShelfDeals

https://github.com/jsorisho715/TopShelfDeals · Python 3.13 (FastAPI, SQLite, APScheduler, Telegram) + React-from-CDN front end · MIT · last commit 2026-06-01

Finds top-shelf cannabis deals around Phoenix from about 46 live menus, ranks them with a score you can see the reasons for, and catches fake "sales" using price history. Has a web dashboard and a Telegram bot.

## Features in the README
- **Sources.** About 46 menus across Leafly (26), Trulieve (9), JointCommerce (6), Dutchie (4) and TruMed (1). Weedmaps, Cookies (Shopify `products.json`) and Jane adapters are written but have no active stores.
- **Scrape everything, filter by distance in the app.** Every active store is scraped no matter how far. The distance filter is a UI setting (default 20 miles).
- **Brand allowlist and per-category price/quality floor.** Only allowlisted "top-shelf" brands are kept.
- **Pipeline.** Normalize, dedup, score, price memory, serialize.
  - Normalize: canonical brand, price per unit ($/g for weight items, $/10mg for dosed items), strain type, THC/CBD.
  - Dedup: the same product at the same shop across platforms becomes one row with the lowest price and the richest details.
- **Explainable score.** Discount depth, $/unit vs the area median for that category, brand tier, distance and freshness, each shown as its own factor.
- **Price memory over about 14 days.** Prior average, prior low, "is lowest", "% below average".
  - "Fire" badge for a real record low.
  - "Markup" warning when the "original" price was raised before the sale.
- **Dashboard.** Category tabs, sort, distance and %-off filters, and a #1 hero card.
  - Location switcher that recomputes distances (saved in localStorage).
  - Saved filters, with a default applied on load.
  - Deal detail with image, strain type, THC/CBD, lineage, effects, score breakdown and a 14-day price sparkline.
- **Telegram bot.**
  - Commands for deals, each category, location, refresh (rate-limited) and digest.
  - Free-text search like "hash under $25" or "flower near old town".
  - Cards grouped by nearest shop with "Open menu" and "Directions" buttons.
  - A 9:00 alert for new fire deals matching saved filters (re-alerts only on a deeper drop), evening reminders before recurring deals, and a Sunday digest.
  - Only allowlisted chats can use it, managed from the web app.
- **Polite scraping.** One store at a time, 2–5 second jittered delay, scrape every 3–5 hours.
- **API.** Bootstrap (deals, shops, locations, distance matrix, categories in one call), deals, saved filters CRUD, users CRUD, ping, and per-store scrape health.
- **Free geocoding** through OpenStreetMap Nominatim (1 per second, cached).
- **Runs as one process.** Web + bot + scheduler, single-instance locks, and a Windows tray launcher.

## Features found only in the code
- **Promo parsing.**
  - Who a deal is for: first-time patient, veteran/military, senior, industry. Audience-limited deals can't earn the "fire" badge.
  - Deal kind: percent, dollars off, BOGO, bundle or mix-and-match.
  - Largest "NN% off" in the text, and days of the week named in the promo text.
- **Recurring deal detection.** A weekday counts as a recurring sale day if most sale sightings fall on it in at least 2 different weeks.
- **Markup-trap rule.** At least half of the prior prices sat within 5% of the sale price, the older ones all did, and a recent price jumped above that.
- **Fire rule.** Not a trap, lowest in the window, and a set percent below the item's own average.
- **Real-specials filter.** Drops "sales" where the sale price is not below the original.
- **Keep the last menu when a scrape fails.** The store's previous deals are kept and marked "retained-stale" with the time. Stale deals can't earn "fire" and aren't saved to price history.
- **Per-store scrape report.** Fresh, retained-stale or empty.
- **Store merge across platforms** by rounded lat/lng. The merged row lists every platform it came from.
- **Dutchie adapter.** Parses the `FilteredProducts` GraphQL response. If Cloudflare blocks it, a Playwright browser loads the page and reads its GraphQL.
- **Jane adapter.** Uses Jane's Algolia index, with a Playwright fallback.
- **Leafly adapter.** Reads the menu from `__NEXT_DATA__`/`menuData`.
- **JointCommerce adapter.** Uses the site's `_search` API.
- **Image fallback.** A free online image lookup for products with no photo.
- **Free-text query parser.** Category, strain type, minimum THC, a "$/unit" cap or a plain price cap, and a readable header like "Indica Flower under $10/g, 25%+ THC".
- **Google Maps directions link** to the store address.
- **"Seen 2h ago" freshness text.**

## What matters for potHole
- **Fake-sale detection** from price history (markup trap) and a "real record low" badge.
- **Promo audience tags** (veteran, senior, first-time, industry) so those prices can be shown or hidden.
- **Recurring weekday deals.**
- **Free-text search** like "concentrate under $10/g".
- **Saved filters with alerts.**
- **Score with visible reasons.**
- **Keep the last menu, marked stale,** when a refresh fails.
- **Adapter code to study** for Dutchie GraphQL, Jane Algolia, Leafly `__NEXT_DATA__` and Shopify `products.json`.
