# PropylBenzene/Leafly-Extracted

https://github.com/PropylBenzene/Leafly-Extracted · Ruby + shell · last commit 2019-06-05

A Portland, Oregon price-comparison pipeline that pulled Leafly menus, sorted them and published PDFs to a website.

## Features in the README
- **Collect.** `leaf.rb` pulls every menu near Tigard and Portland into RethinkDB.
- **Report.** `leaf-read.rb <Category> <Price|Name> [max price]` prints one line per product: name, description, store, unit and price.
- **Publish.** `auto.sh` runs everything and turns the output into PDFs shown on the author's website.

## Features found only in the code
- **Old official Leafly data API.** It used `data.leafly.com/locations` with an app_id and app_key: a POST with lat/long, `take=50` and paging, then `/locations/<slug>/menu` for each store. That API has since been retired. The keys are in the code.
- **Two search centers merged.** Results from Tigard and Portland are combined, with store lat/long kept.
- **Storage.** One RethinkDB database per store, created only when missing. The store name is injected into every menu row.
- **Reports.** Filter by type with JSONPath, sort by price or name, and an optional price ceiling. Flower and concentrate lists are made both ways.
- **`auto.sh` pipeline.** Text output is converted to PDF (enscript and ps2pdf). Text files are copied into a dated backup folder, the database is dumped, then everything is uploaded by FTP. The FTP password is in plain text.
- **`leaf-new.rb` / `leaf2.rb`.** A fallback browser scraper (Watir/Selenium + Nokogiri) over a hand-made list of about 50 Portland stores. It accepts the terms-of-use pop-up, selects the concentrate tab and walks the pages. Fields: name, extractor/brand, THC, CBD, price and quantity. It appends to a CSV.
- **`edible.rb`.** The same report for edibles.
