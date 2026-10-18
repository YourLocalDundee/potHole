# BendITGuy/StrainScout

https://github.com/BendITGuy/StrainScout · React + Vite + Tailwind · last commit 2026-04-02

A pitch prototype for "find a strain at nearby Dutchie stores" in Bend, Oregon. There is no README. All results are simulated.

## Features (all from the code)
- **Search inputs.** Location (default "Bend, OR") and strain name.
- **Real store list.** Five real Bend-area stores with their Dutchie slugs and links to their real Dutchie menus (`dutchie.com/dispensary/<slug>`).
- **Builds a Dutchie city URL** from "City, ST" (`dutchie.com/us/dispensaries/<st>-<city>`).
- **"How search works" modal** before searching. It explains that each store's Dutchie menu is checked and results compare price, THC % and product type.
- **Store-by-store progress.** The search shows a progress list ticking off each store, found or not. The search can be aborted.
- **Result cards.** Product type badge, price with size (e.g. "$38 / 3.5g"), THC, CBD, brand, a link to the store menu, and a "set alert" button.
- **Strain alerts (mock).** "Notify me daily when this strain is available near you," with an optional email for early access.
- **Deals section.** Hard-coded weekly deals, BOGO and new-patient offers per store.
- **Demo banner.** It says results are simulated and live data needs Dutchie API access. The code comments plan a Vercel serverless `/api/search` that queries Dutchie's GraphQL server-side to get around browser CORS.
