# darwin403/weedmaps-listings-scraper

https://github.com/darwin403/weedmaps-listings-scraper · Python · last commit 2020-05-31

A freelance job: download every Weedmaps listing in a region with its contact and license details into Excel.

## Features in the README
- **Two ways to choose an area.** A region slug (e.g. `california`, or `earth` for everything) or a pin (lat/lng) plus a radius in miles.
- **Output.** An Excel file, `dumps/data.xlsx`.
- **Speed.** 20 parallel requests through a rotating proxy service.
- **Notes on Weedmaps' limits.** Search is Elasticsearch, so one search returns at most 10,000 listings. Rate limits are per IP, and only the User-Agent needs to be set. One test got 2,104 listings within 70 miles of Los Angeles.
- The README and code contain someone's proxy username and password in plain text. Don't reuse them.

## Features found only in the code
- **Getting past the 10,000-result cap.** In region mode it walks Weedmaps' region tree (`/wm/v1/regions/<slug>/subregions`) recursively. It collects every subregion's center point, then runs a radius search around each one.
- **Listing search.** `discovery/v1/listings` with `filter[bounding_radius]`, `filter[bounding_latlng]` and `sort_by=position_distance`, paged 100 at a time.
- **Integrity check.** The count of listings received is compared with `total_listings`.
- **Response checks.** Every response is validated against a JSON schema, with a default fallback on failure. Each URL is retried up to 20 times.
- **Detail record per listing** (`discovery/v1/listings/<type>/<slug>`). URL, name, avatar, rating, review count, type, phone, Monday hours, address, city, state, ZIP, email, website, Instagram/Twitter/Facebook IDs, and **every license with its type and number**.
- **Listing types handled.** Dispensaries, deliveries, doctors and stores, de-duplicated by URL.
- **Colored logging.**
- **Older `.freelancer/client.py`.** It walks US states, then subregions, for storefront, doctor and delivery listings. It reads the hidden `__NEXT_DATA__` on each store's About page for medical/rec, online ordering (pickup or delivery), member-since date and license numbers split into Adult-Use Retail, Medical Retail, Distributor and Microbusiness. It also extracts social handles.
