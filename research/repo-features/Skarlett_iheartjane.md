# Skarlett/iheartjane

https://github.com/Skarlett/iheartjane · Python · archived, last commit 2022-09-29

Small analysis tools for one Jane store's menu.

## Features in the README
- **`scrape.py`.** Pulls fresh menu data for a store ID.
- **`ppu_flower.py`.** Prints each flower's price and price per unit for every size it comes in (3.5, 7, 14, 28 g), sorted.

## Features found only in the code
- **How the menu is fetched.** It queries Jane's Algolia `menu-products-production` index directly with the official `algoliasearch` client and filters like `store_id:2877`, up to 1,000 hits.
- **Credentials.** It uses the search-only Algolia app ID and key that Jane's own website sends from the browser, and copies the browser's Algolia User-Agent string.
- **Command line.** Every parameter (filter, hits, index, keys, user agent) can be set from the command line with Python Fire.
- **Sale prices first.** The price-per-unit script uses `discounted_<size>` prices when present and falls back to the regular price.
- **Tax.** It adds a flat 30% tax before computing price per gram.
- **Jane's size fields.** price_half_gram, price_gram, price_two_gram, price_eighth_ounce, price_quarter_ounce, price_half_ounce, price_ounce.
- **Flower filter.** It keeps only items whose `root_types` include flower.
- **`hits-variants.py`.** A schema explorer that finds which fields appear only in some of the search results.
- **Nix environment** (`default.nix`).
