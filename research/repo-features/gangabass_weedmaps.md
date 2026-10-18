# gangabass/weedmaps

https://github.com/gangabass/weedmaps · Python (Scrapy) · last commit 2017-09-01

A Scrapy spider for Weedmaps' brand catalog (brands and their products, not store menus).

## Features in the README
- "Simple Scrapy spider for weedmaps.com"

## Features found only in the code
- **Crawls the brand directory.** It walks the whole list from the old `api-v2.weedmaps.com/api/v2/brands` (150 per page, sorted by name) and follows paging until the total is reached.
- **Brand details.** For each brand it requests categories and social links (`include[]=brand.categories&include[]=brand.social`).
- **One row per product.** Brand name, logo and description, category, product name, image, description and product URL. The THC and CBD fields exist but are left empty.
- **Output.** A custom pipeline exports a CSV with a fixed column order, and whitespace is trimmed on every field.
- **Obeys robots.txt** (Scrapy default left on).
