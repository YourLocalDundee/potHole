# TooMuch4U/pisspricer

https://github.com/TooMuch4U/pisspricer · Node.js Express API (MySQL) + Vue.js front end + Python Scrapy scraper + NestJS log API · last commit 2022-06-24

A New Zealand liquor price comparison site (pisspricer.co.nz) with a REST API, a web app and scheduled store scrapers.

## Features in the README
- **Three parts.** A Vue web app (live site plus a staging site), a REST API, and a Python scraper that collects, processes and uploads prices.
- **Scraper.** Built on Scrapy, with a `newworld` spider as the example.
- **"ScrAPI."** A small NestJS API (basic auth) that serves the scraper's summary logs.
- **API setup.** Email settings for account verification, MySQL, a cloud image bucket, and optional HTTPS.
- **Docker** setup for the API and a disposable test database with phpMyAdmin.

## Features found only in the code
- **Radius search.** Items are filtered to stores within `r` km of a lat/lng using MySQL `ST_Distance_Sphere`. A search-radius filter is in the UI.
- **Region filter** (store locations grouped by region).
- **Best price.** The lower of regular and sale price, used for sorting.
- **Sort options.** Distance near to far, distance far to near, price high to low, and price low to high. Ties break on the other value.
- **Item search** by name, or by exact category name. Multiple categories at once, subcategories, and barcode (EAN) lookup.
- **"Store count"** per item (how many stores carry it).
- **Item detail with every store's price,** and a single-store price endpoint.
- **Search suggestions** endpoint for type-ahead.
- **Admin page to merge duplicate items** ("Combine SKUs"). Shows two items side by side with their images, with a swap button.
- **Admin sync pages.** Per-brand scrape runs with success and failure tables, read from the scraper's logs.
- **Scraper services.**
  - A token-bucket rate limiter.
  - Store location filled in from coordinates or from an address.
  - Image download.
  - Per-brand success/failure/info log files.
- **Spiders** for New World, Pak'nSave and Foodstuffs, plus a "brand" spider. Scheduled with crontab.
- **User accounts** with email verification codes, resend code, and admin role.
- **Brand pages** with brand images and a brand's item list.
- **GitHub Actions** deploys for the API, front end and scraper. nginx with Let's Encrypt.

## What matters for potHole
- **Sort by "price, then distance" and "distance, then price".**
- **Item page listing every store's price for that item, with a store count.**
- **Type-ahead search suggestions.**
- **Admin "merge these two products" screen** for fixing duplicates that automatic matching misses.
- **Per-run sync report** with failures listed.
