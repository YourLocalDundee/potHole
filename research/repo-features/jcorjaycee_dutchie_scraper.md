# jcorjaycee/dutchie_scraper

https://github.com/jcorjaycee/dutchie_scraper · Python · last commit 2022-08-19

Scrapes one store's public dutchie.com menu with Selenium and saves it to SQLite.

## Features in the README
- Scrapes product data from Dutchie
- Stores it in queryable SQLite databases
- Bug report template and a legal disclaimer (legal age, local laws, terms of use)

## Features found only in the code
- **Walks every category of one store.** The categories are flower, pre-rolls, vaporizers, concentrates, edibles, tinctures, topicals, seeds and CBD, at `dutchie.com/stores/<store>/products/<category>`.
- **Handles paging.** It reads the page count from the pager, clicks "next", and scrolls each page to trigger lazy loading.
- **Fields per product.** Brand, name, every size with its own price, strain type and THC/CBD concentration. Missing values get placeholders like "No brand specified".
- **Price per gram for each size.** It is computed by stripping "$" and "g".
- **Storage.** One SQLite file per store, with one table per category. Each table is dropped and rebuilt on every run, with columns brand, name, size, price, price_per_gram, straintype and concentration.
- **Timing.** It times each category and the whole run.
- **Brittle selectors.** It relies on hard-coded, auto-generated CSS class names, which break whenever Dutchie rebuilds its site.
