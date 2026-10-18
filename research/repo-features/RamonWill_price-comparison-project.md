# RamonWill/price-comparison-project (SuperMarkIt)

https://github.com/RamonWill/price-comparison-project · Python (Django 2.2, BeautifulSoup) · last commit 2023-04-02

A small Django site that compares the same grocery items across three UK supermarkets and totals a basket at each.

## Features in the README
- **Scrapes prices** from supermarket product URLs stored in the database and updates them.
- **User accounts** (register and log in).
- **Basket** to save items. There is no checkout.
- **Video demo and screenshots** of categories, products and basket pages.

## Features found only in the code
- **One product row per item with a URL and price for each store** (Tesco, Sainsbury's, Morrisons). The same item is linked across stores by hand.
- **Basket total per store.** The basket keeps a separate total for Tesco, Sainsbury's and Morrisons, so you can see which store is cheapest for the whole list.
- **Store-specific scrapers.**
  - Sainsbury's: price per unit.
  - Morrisons: "now" price, falling back to the "typical" price.
  - Tesco: price value.
- **Categories with thumbnails** and a per-category product page.
- **Price load script** (`load_prices.py`) that refreshes all prices.
- **Committed secrets.** A Django secret key and a `login details.txt` file are in the repo. Not reused here.

## What matters for potHole
- **"Shopping list total per store."** Add several items (for example a 7 g concentrate and a 3.5 g flower) and see which single store is cheapest for the whole list, plus the drive. This is the one idea here that potHole doesn't have yet.
