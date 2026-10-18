# Cannahelp/dutchiescraper

https://github.com/Cannahelp/dutchiescraper · Python (Selenium) · last commit 2023-12-13

Scrapes West Virginia dispensary menus that run on Dutchie. There is no README.

## Features (all from the code)
- **Store list.** Five WV dispensaries with their menu URLs: The Landing, Zen Leaf Clarksburg, The Next Level Wellness, Trulieve and WV Relief. Only The Landing is actually scraped in `DutchieSiteScraper.py`.
- **Separate scrapes per category.** Flower, concentrates and vapes are each scraped on their own.
- **Lazy loading.** It presses the space bar several times so the lazy-loading menu renders everything.
- **Fields.** It reads brand, name, strain type (sativa/indica/hybrid) and potency using XPath on partial class names (`ProductBrand`, `ProductName`, `StrainText`, `Potency`). These are sturdier than exact generated class names.
- **Price columns.** The CSV has columns for 1/8, 1/4 and 1/2 oz prices, but the price scraping is commented out, so they stay empty.
- **Timestamped output.** Each run writes a timestamped CSV, so older runs stay as price history. It also writes a plain-text dump of the whole menu page.
- **`scrape2.py`.** It is based on jcorjaycee/dutchie_scraper. It clicks through the age-verification "yes" button, then saves two stores (The Next Level Wellness and The Riverside Dispensary) to SQLite with size, price and price per gram per category.
- **Run history.** About 25 dated CSVs and text dumps from test runs are committed.
