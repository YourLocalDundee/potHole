# CodingCara/Rosin_Hunter

https://github.com/CodingCara/Rosin_Hunter · Ruby (Watir, HTTParty, SQLite) + SQL · last commit 2021-08-12

Personal scripts that pull Dutchie menus from a list of Portland and Bend, Oregon dispensaries into SQLite to find rosin and other concentrates in stock.

## Features in the README
- There is no README.

## Features found only in the code
- **Store list.** About 20+ Portland-area Dutchie stores, each with its Dutchie id, name and URL. A separate script fills a store table with city and a delivery flag.
- **Finding the Dutchie API call.** Opens each category page in headless Chrome and reads the browser's performance log to find the `FilteredProducts` request URL with its query hash. It then fetches that URL directly with a 10-second pause.
- **Clicks the age gate** ("yes" button) when it appears.
- **Paging.** Walks `?page=N` until the page says no more products.
- **Categories.** Seeds, flower, concentrates and clones. Accessories, apparel, topicals, edibles and pre-rolls are skipped.
- **Data saved.**
  - Brand, name, type, subcategory, image, status and a "special" flag.
  - Up to 8 size options, each with a price.
  - Medical regular, medical sale, recreational regular and recreational sale prices in separate tables.
- **Quantity in stock.** Read from POS data, with the store's manual inventory override as a fallback.
- **THC and CBD** with unit and range, defaulting to "N/A" and 0 when missing.
- **Saved queries.**
  - In-stock rosin in Portland today, regular and sale prices together, sorted by type then price.
  - In-stock concentrates with THC/CBD.
  - Menus sorted by category.
  - A "high desired concentrates" list.
- **Dated CSV exports** of the results.
- **A data problem visible in the CSV.** One rosin-infused pre-roll shows 305.2% THC, which shows a store entering mg as a percent.

## What matters for potHole
- **"In stock" filter** using quantity available, if a source provides it.
- **Concentrate subtype search** (rosin, live resin), which matches the concentrate types in the rung repo.
- **Delivery flag on stores.**
- **Flag THC over 100%** as a data problem.
