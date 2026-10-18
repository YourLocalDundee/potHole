# matthewnha/Weedmaps-Listing-Search

https://github.com/matthewnha/Weedmaps-Listing-Search · Node.js + a React stub · last commit 2019-02-03

A command-line search for "which nearby dispensaries carry an item matching these words".

## Features in the README
- Only the stock Create React App README for the unfinished `wm-better-search` front end

## Features found only in the code
- **Terminal prompt.** Asks for search words, e.g. "cbd syringe".
- **Store list.** Loads listings for a region from Weedmaps' discovery API (Davis/Sacramento hard-coded). The old version used a bounding-box filter on `api-v2`, and both are kept in comments.
- **Menu search.** Pulls each store's menu (`menu_items`, 150 per page), then fetches each item's detail (`menu_items/<slug>?include[]=listing`). It matches the name, category and description against all search words as one case-insensitive regex.
- **Request limit.** At most 5 requests in flight at once, using a hand-rolled queue.
- **Output.** Prints the dispensaries that have a match.
- **Map stub.** The `wm-better-search` React app is just a Mapbox dark map with one marker.
- **Tests.** There is a Mocha test file for `MenuSearch`.
