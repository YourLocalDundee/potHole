# nachuamah/WeedMaps

https://github.com/nachuamah/WeedMaps · Python · last commit 2019-02-05

Downloads every Weedmaps dispensary, delivery and doctor listing in the US and Puerto Rico into SQLite.

## Features in the README
- Pulls all stores (dispensaries, delivery services, doctors) in the US and Puerto Rico
- Fields: business name, address, city, state, ZIP, timezone, license type, listing type, web URL and a count
- Saves to a SQLite database; the resulting database is described as included

## Features found only in the code
- **Search by state.** Loops over all 50 states plus Puerto Rico, using the old `wm/v2/listings` endpoint with region-slug filters for each listing type, 100 per page.
- **De-duplication counter.** A row is inserted once, and a `count` column is bumped each time the same listing appears again. A state stops early once any listing has been seen 150 times. This is a crude way to detect that paging is looping.
- **No error handling beyond skipping bad rows.** The database file is not actually in the repo.
