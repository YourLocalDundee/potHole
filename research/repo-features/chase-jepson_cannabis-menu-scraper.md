# chase-jepson/cannabis-menu-scraper

https://github.com/chase-jepson/cannabis-menu-scraper · TypeScript + Playwright · last commit 2026-04-01

A command-line tool that scrapes one dispensary's full menu from Leafly, Dutchie or Weedmaps into one shared format.

## Features in the README
- **One command per platform.** `scrape leafly|dutchie|weedmaps <slug>`.
- **Two ways to get data.** It reads the JSON the menu page loads (preferred) and falls back to reading the rendered page.
- **Paging.** Handles infinite scroll, lazy loading and "Load More" buttons.
- **De-duplication.** Removes products repeated across API pages.
- **Output.** JSON with metadata, or CSV (`--format`), with a custom path (`--output`) and `--verbose`. Default file name is `{platform}-{slug}-{timestamp}`.
- **Shared fields.** id (platform-prefixed), name, brand, category, subcategory, strain type, THC, CBD, price, weight, description, image, external ID and source.
- **Per-platform approach.** Leafly intercepts menu API responses. Dutchie intercepts GraphQL product responses and clicks through category tabs. Weedmaps calls the discovery API from inside the browser so session cookies are sent.

## Features found only in the code
- **Dutchie categories walked.** Flower, pre-rolls, vaporizers, concentrates, edibles, tinctures, topicals, accessories, seeds and clones.
- **Dutchie product fields handled.** `filteredProducts` and `dispensaryMenu` response shapes. Price comes from rec prices, then medical prices, then generic prices, then the first variant. THC/CBD ranges are shown as "min-max unit".
- **Leafly fallbacks.** A generic page-extraction mode for when known selectors fail, plus brand, THC, CBD, price, weight and image fallbacks.
- **Errors.** A typed `ScrapeError` that carries platform and slug. Exit code 1 on failure.
- **CSV safety.** Values with commas, quotes or newlines are escaped.
- **Tests.** 49 Vitest tests across CLI, output, packaging and each scraper.
- **Self-review included.** `codex-review.md` points out real problems. The packaged CLI only runs inside a dev checkout. Scraper failures can come out as successful empty files. Some products can be dropped because of a timing race in response interception. The tests are heavily mocked.
- **Only the first price is kept.** Every size except the first is dropped, so it is not good for comparing sizes.
