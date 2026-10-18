# hezi-q/iheartjane-products-crawler

https://github.com/hezi-q/iheartjane-products-crawler · Python · last commit 2025-08-17

Two scrapers that use Jane's own search and REST endpoints around a latitude/longitude.

## Features in the README
- **Location set in `config.ini`.** Latitude and longitude, e.g. Denver.
- **Brand scraper.** Finds every brand near the point and writes `iheartjane_brands.jsonl`.
- **Dispensary scraper.** Finds every dispensary near the point and writes `iheartjane_dispensary.jsonl`.
- **Proxies.** Requests go through the Zyte proxy API, with an API key in the config.
- **Error notes.** A wrong API key shows up as a store-ID fetch failure or a proxy error.

## Features found only in the code
- **Jane runs on Algolia search indexes.** The scrapers query `search.iheartjane.com/1/indexes/{stores-production, menu-products-production, products-production}/query` with Algolia filters.
- **Store search by distance.** `aroundLatLng` and `aroundRadius` (about 315 miles), `marketplace_visible:true`, up to 10,000 hits.
- **Brands in a store.** Read from the `brand` facet on the menu-products index.
- **Store IDs near a point.** `iheartjane.com/api/v1/stores/ids_by_shopping_preferences?lat&long&distance=100&fulfillment_type=pickup`.
- **Prices for one product at every nearby store.** `iheartjane.com/api/v1/products/<id>/stores?lat&long&max_search_radius=200`.
- **Every size as its own price.** Jane price fields are mapped to grams: half gram 0.5, gram 1, two gram 2, eighth 3.5, quarter 7, half ounce 14, ounce 28.
- **Product fields.** Category, subtype, description, rating and review count, license types (rec/med), image IDs and brand info (logo, banners, description).
- **Store fields.** Address, city, state, ZIP (parsed from the full address), phone, rating, review count, license type (medical, recreational or both), logo and description.
- **Speed and output.** Thread pools of 10 to 15 workers, a lock around JSONL writes, and logging to file and console.
- **Retries.** It retries a Zyte fetch when the response body comes back empty.
