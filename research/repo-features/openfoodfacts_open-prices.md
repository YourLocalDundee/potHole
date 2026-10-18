# openfoodfacts/open-prices

https://github.com/openfoodfacts/open-prices · Python (Django REST Framework, Postgres, django-q) · AGPL · last commit 2026-10-13

An open, crowd-sourced database of real shop prices around the world, with photo proof of every price.

## Features in the README
- **Public website** at prices.openfoodfacts.org. Browsing needs no account. Adding prices needs an Open Food Facts account.
- **API** (documented in API.md).
- **Open dataset** for reuse and research.
- **Translations** through Crowdin.

## Features found only in the code and docs
- **Data model.** Proof (the evidence), Price (one price from a proof), Location (a physical shop or website) and Product (barcode or category).
- **Proof types.** Shelf price-tag photo, receipt, GDPR data request from a store loyalty account, and shop import.
- **Automatic reading of photos.**
  - OCR on every uploaded proof, and a model that guesses the proof type.
  - For shelf photos, a detector finds each price tag. Tags that aren't invalid are read with Gemini.
  - Receipts are read with Gemini too.
  - Each result is saved as a prediction for a person to confirm.
- **Price fields.**
  - Price, whether it's discounted, the price without discount, and discount type: quantity (BOGO), sale, seasonal, loyalty program, expires soon, pick-up, second hand, other.
  - Per unit or per kg, currency, date, receipt quantity, an owner comment, and a "duplicate of" link.
- **Outlier detection.**
  - Prices are grouped by product, country, per-unit/per-kg and currency, using the last 5 years.
  - A price is an outlier if the group has at least 3 prices and the price is above 3× or below ⅓ of the median.
  - Group stats (mean, count, std dev, min, max, median) are kept in a materialized view. Outliers become moderation flags.
- **Moderation.** Anyone can report a price or proof. Moderators review, edit or delete. Every change to a price or proof is kept in history.
- **Duplicate removal** for prices from the same photo (same product, same price, same proof).
- **Barcode cleanup** commands for long or invalid barcodes.
- **API filters.**
  - Nearby search by `lat`, `lon` and `radius_km` (all three required together).
  - Product categories, labels, origins, location type (physical shop or online), proof type, tags and shop name.
  - "Community" vs "consumption" prices.
- **Locations from OpenStreetMap.** Stores the OSM id and a few fields (name, type, brand, lat/lng, version). Search uses Komoot Photon and Nominatim, with brand logos from a shared brand-images repo. A command detects when the OSM data for a shop has changed.
- **Gamification.** Time-boxed challenges by category and location, contributor rankings, badges.
- **Data exports.** Daily gzipped JSONL dumps of prices, proofs and locations, plus a Parquet dataset on Hugging Face. ODbL license.
- **Stats and status endpoints,** and OpenAPI schema with Swagger/ReDoc.

## What matters for potHole
- **Outlier rule** (more than 3× or under ⅓ of the group median, with at least 3 prices) to flag bad prices like the $0.43/g row at RE-UP Bartlesville.
- **Discount type field** (BOGO, sale, loyalty, expires soon).
- **"Report this price" button** with a moderation queue and change history.
- **User price reports with a photo of the shelf or receipt as proof,** if potHole ever accepts user-submitted prices.
