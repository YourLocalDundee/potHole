# 9ft6/leakly

https://github.com/9ft6/leakly · Python (aiohttp, pydantic, PySide GUI) · last commit 2024-04-09

A fast async downloader for Leafly's strain library and user reviews, with a desktop browser for the results. It has no menus or prices.

## Features in the README
- Async scraping with aiohttp and pydantic models
- 7,000+ strains and 350,000+ reviews in a few minutes
- `-u/--update` flag to refresh strains
- Stops early once a page contains only strains it already has
- Desktop GUI with screenshots of strain cards and comments
- Planned: move from pickle to MongoDB, add Jupyter graphs

## Features found only in the code
- **Leafly's consumer API.** It uses `consumer-api.leafly.com`, with `/api/strain_playlists/v2` for strains and `/api/strains/v1/<slug>/reviews` for reviews, paged 50 at a time with 4 pages fetched in parallel.
- **Reviews in parallel.** For each strain, all review pages are requested at once once the total count is known.
- **Retries.** Requests are retried up to 5 times on non-2xx responses.
- **Update mode.** It checks page 1 first and aborts if nothing new is there.
- **Storage.** Saved as a single pickle file.
- **Fuzzy name helpers.** Levenshtein similarity plus a word-contains search that prints review count, category and Leafly URL.
- **Review fields in the GUI.** Username, user ID, sign-up date, product form, consumption method, review text, and reported benefits, feelings, flavors and negatives.
