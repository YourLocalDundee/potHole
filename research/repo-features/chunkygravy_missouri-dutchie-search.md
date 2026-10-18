# chunkygravy/missouri-dutchie-search

https://github.com/chunkygravy/missouri-dutchie-search · JavaScript (Next.js pages router) · last commit 2025-12-12

A one-page Next.js site for searching a few Missouri dispensary menus at once.

## Features in the README
- Search products across Missouri dispensaries "using Dutchie's GraphQL API"
- No scraping, no database, "real-time inventory"
- Deploys serverless on Vercel
- Config through `DUTCHIE_API_URL` and `DUTCHIE_LOCATIONS` environment variables

## What the code actually does (not in the README)
- The README does not match the code. There are no API calls and the environment variables are never read.
- Each dispensary's own menu page is embedded in an iframe, one tab per store.
- Stores are grouped by chain (VIBE has St. Ann and Riverside, Proper has Downtown), with a dropdown to switch chain.
- The search box appends `?search=<text>` to each embedded menu URL, so the search runs on the store's own site.
- Quick-filter buttons for categories (Flower, Edibles, Vapes, Concentrates) and brands (Vibe, Proper, Sinse, Local Cannabis Co, Illicit). They just put that word in the search box.
