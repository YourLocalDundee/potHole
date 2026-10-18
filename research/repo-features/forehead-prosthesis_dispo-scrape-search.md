# forehead-prosthesis/dispo-scrape-search

https://github.com/forehead-prosthesis/dispo-scrape-search · static HTML + Alpine.js · last commit 2026-07-01

A static search page over a published snapshot of every Pennsylvania medical dispensary menu. The scraper itself is not in this repo, only its output (`stores.json`, `products/PA.json`).

## Features in the README
- PA dispensary product search with live menus, prices, potency and terpenes

## Features found only in the code and data
- **Statewide snapshot.** 196 stores and 138,655 products in one JSON file.
- **Several menu platforms merged.** Store IDs are prefixed by source: Jane (64 stores), custom sites (48), Sweed POS (42), Dutchie (32), Hytiva (9), Weedmaps (1).
- **Compact product record.** Store, name, brand, category, product type, strain type, price, THC, CBD, size, terpene breakdown and price per gram.
- **Price per gram** is precomputed for every product.
- **Terpene data.** Nine terpenes per product (Myrcene, Limonene, Caryophyllene, Pinene, Linalool, Terpinolene, Humulene, Ocimene, Bisabolol), with an optional terpene column view.
- **Ranking modes.** "Smart value", THC, cheapest ($/g), terpene-rich, and trusted brand.
- **Smart value score.** It is flower-only. It rewards total terpene content (as a percentile) and brand consistency, and divides by price per gram. A slider moves it between price-first and quality-first.
- **Brand consistency score per brand.** It measures how chemically consistent a brand's same-named flower is. It is shipped as a lookup table in the data.
- **Inflated-THC flag.** Natural flower above 35% THC is marked impossible. Flower that bunches just above 20, 25 or 30% is marked suspicious. Flagged items are de-ranked. Infused flower, moonrocks and kief are excluded from the check.
- **Same product at many stores collapsed into one row.** It keeps the cheapest store, or the nearest one when location is on, and shows "+N more stores" with the lowest $/g.
- **Location filter.** Use the browser's location, or enter a ZIP that is geocoded with the free zippopotam.us API. Results are limited to a radius in miles using haversine distance. The ZIP stays in the browser.
- **Cascading filters.** Category narrows product type, which narrows strain, then brand, then store. A city text filter, min THC and max $/g are separate.
- **Display.** Sortable columns with accessible `aria-sort`, results capped at 400 rows with a "refine to narrow" note, and a reset button.
- **Experimental "rank by goal."** It matches a product's terpene profile to a target profile by cosine similarity, with "avoid" terpenes and a CBD bonus. It is gated behind a one-time disclaimer saved in localStorage and only appears in staging builds.
