# rbbydotdev/mapthing

https://github.com/rbbydotdev/mapthing · TypeScript, React 19, Bun, Google Maps JS API · last commit 2026-02-15

Draw a polygon on Google Maps, search for places of a kind inside it, collect results across several searches, and export CSV. Live at mapthing.vercel.app.

## Features in the README
- **Area and search.** Draw a polygon, then run a keyword search ("coffee shops", "dentists") inside it.
- **Results add up.** Each new search adds to one running list.
- **Fields per place.** Name, address, phone, website, rating and review count.
- **CSV export** for Sheets or Excel.
- **API key handling.** Bring your own Google API key, entered in the app or passed as `?apiKey=`. It is saved to localStorage and removed from the URL. A "Share API Key" button copies a link with the key in it.
- **Run.** With Bun locally, or deploy on Vercel.

## Features found only in the code
- **Place search box.** Google autocomplete, bound to the map view, jumps the map to a city or address.
- **Search inside a polygon.** It runs a Places text search limited to the polygon's bounding box, then keeps only results actually inside the polygon (`geometry.poly.containsLocation`). This is the same "bounding box first, then exact shape" trick potHole's ingest uses.
- **Follows result pages** with a 2-second delay between pages, which is the API's own requirement.
- **Details per result.** It fetches each place's details: phone, website, rating, review total, types, first photo and Google Maps URL.
- **De-duplication.** By place ID, across pages and across searches.
- **CSV columns.** Name, search term, address, phone, website, rating, review count, types, lat, lng, photo URL and place URL. Safe escaping, with a dated file name.
- **Result cards** with photos and an empty-state help list.
- **Template leftovers.** An unused Bun "API tester" page.
