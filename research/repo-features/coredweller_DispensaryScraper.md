# coredweller/DispensaryScraper

https://github.com/coredweller/DispensaryScraper · TypeScript (Puppeteer, nodemailer, AWS S3) · last commit 2026-04-05

Watches one dispensary's Dutchie menu (Krystal Leaves) for chosen flower brands and emails a daily report.

## Features in the README
- **Reads the menu from Dutchie's own API calls.** Loads the store's site in a headless browser and captures the `FilteredProducts` GraphQL responses the page makes. Pages it didn't capture are fetched from inside the Dutchie frame (same origin).
- **No CSS selectors** needed.
- **Brand filter** from settings (default Viola and 710 Labs). Case-insensitive, so "710labs" matches "710 Labs".
- **Email report** through Gmail with an app password.
- **Exit codes.** 0 sent, 1 config or network error, 2 no products found, 3 email failed.
- **Runs on a schedule.** Cron or Windows Task Scheduler instructions.
- **Daily log files,** plus a screenshot when navigation fails.
- **How to update the Dutchie query hash** when Dutchie changes it (copy `sha256Hash` from the browser's network tab).

## Features found only in the code
- **Daily full-menu snapshot to S3.** The whole menu is saved as JSON per day (not just the filtered brands), so price changes and strains coming and going can be checked later. Upload failures are logged and never stop the run.
- **GitHub Actions daily run** at 9 am Mountain, with manual trigger and AWS access through OIDC.
- **Email grouped by brand,** with price, THC, strain type and weight per product.
- **Brand alias table** for spelling and spacing variants.
- **Retries** for page navigation (3 tries) and email sending.
- **Debug scripts** that list every Dutchie/GraphQL response and frame the page loads, and capture and replay the exact `FilteredProducts` URL.
- **Spec documents** (spec-kit) for the scraper and the S3 snapshot feature.
- **Faked Chrome User-Agent** in the browser.

## What matters for potHole
- **Brand watch with a daily email** ("tell me when brand X shows up within my area").
- **Keep every day's full menu,** which allows "was this in stock on date Y" and price history.
