# Features

Open work is at the top. Everything under **Done** is built and checked; don't rebuild it.
Last checked 2026-10-19 on minime: every API route, every screen in a browser and the background jobs (the "Feature
scan" under Done). Current app: 0.4.9.

## To do

Nothing Joseph asked for is waiting to be built. What's left waits on him (below and NEXT-SESSION.md).

### Needs Joseph

- [ ] Dutchie and Jane on the phone: built, not tried from the phone app on a real phone (Android's own HTTP client).
      Joseph, 2026-10-19: wait.
- [ ] A "minime is down" alert that runs somewhere else (healthchecks.io or similar). Joseph: wait.
- [ ] The pull-the-plug test of minime's power-on-after-outage BIOS setting (set 2026-10-19).

### Could be next (Joseph decides)

- Fast searches over very large areas (several states, the whole US): a precomputed search table, so a search
  doesn't build every price's row each time. Today all of Oklahoma takes about 25 s.

### Small, not built

- At most 3 waiting areas per profile (PLAN-SCALE.md 1e): refresh areas don't record a profile.

### Not wanted (Joseph)

- CannMenus (paid key; 2026-10-18: "skip"). Owner tools in the app, price reports from strangers, product merging
  ("buggy"), budgets on trips, Weedmaps delivery-only services, routing that keeps trips inside the state (2026-10-19).

### Not possible with the current sources

- In-stock filter: Weedmaps and Leafly give no stock counts. (Dutchie's stock per size is saved and shown since
  2026-10-18.)
- Medical vs adult-use price for the same item: Weedmaps lists each license as its own item, and the ones
  checked had the same price.
- Total THC from THCa: built, but the Weedmaps menus here list only THC and CBD.

## Done

### Map, search size and the whole-US refresh (2026-10-20)
- **The area stays put** (Joseph: "lock it to where if i move the map it doesnt erase my selected area ... only edit the
  map if we hit edit"). A finished pin or shape, and every search, put the map back to moving only: a touch or drag
  can't start a new shape or move the old one. Edit changes it; Pin, Shape or Freehand draw a new one. Freehand's
  "close here" dot no longer counts as a pin.
- **No size cap** ("dont limit the search range ... search everywhere that has a saved menu"; it was 20,000 sq mi).
  Measured on minime: Oklahoma-wide (366,508 prices) 39 s at first, 23.5 s after the database settings below; a
  15-mile search 0.6 s. A search that can't finish in 4 minutes (the web server's limit) says to pick a product type,
  size or smaller area; the whole US with no filters is that big.
  - **Database settings** for minime's SSD and memory (`ALTER SYSTEM`, kept in the database volume):
    `work_mem 64MB` (hash joins spilled to disk at 4 MB), `random_page_cost 1.1` (it read whole tables, as on a hard
    disk), `effective_cache_size 10GB`.
  - **The phone** gives searches, trips and other long calls 3 minutes (it was 15 s for everything, so a statewide
    search counted as minime being down and switched the phone to its own data).
- **Name search by words:** each word of "Name, strain or brand" matches on its own, in any order, plurals too
  ("sugar cones" finds "Sugar Cone"). When the quick search box's reading finds nothing ("Cannabis-Infused Sugar
  Cones" read as a sugar concentrate, infused only), it tries the words as a product name, leaving out package words
  like infused and THC. Jungle Juice's sugar cones (an edible) are on 143 Michigan menus and none in Oklahoma.
- **Whole-US refresh** ("start the whole us refresh"): every area runs once more and fetches each store fresh, after
  Oklahoma, Missouri and Michigan's due refreshes and anyone's "Load stores and menus here"
  (`refresh_areas.pass_requested_at`; the Data screen shows how many are left). Started 2026-10-20 with 212 areas.
- The accuracy check doesn't count items gone from a menu the store mostly changed since potHole's copy. App 0.4.9.

### Feature scan (2026-10-19; Joseph: "full scan of features")
- Every API route was called on minime with a throwaway profile (41 checks, cleaned up after), every screen was clicked
  through in headless Edge (search from a shared link, map, M/R rows, sorting, product page, Store deals, Add to trip,
  cart, Plan route, Saved, Trips, Alerts, Reports, Data, Settings; no page errors), and the background jobs were checked.
  All pass after these fixes:
- **Product page took 11 to 64 s** (the look-alike name and photo lookups over 7 million menu items): 0.5 to 1 s now,
  same results (`src/app/api/product/[id]/route.ts`).
- **Leafly's state pages stop at 300 stores** (page 11 is a 404), so New Jersey, Minnesota and Vermont failed every run,
  retried every 5 minutes: 418 failed runs in a day. Now it stops at Leafly's last page, and a state over the cap gets the
  rest from Leafly's town pages (`listStoresInState`, `townStores`, `leaflyByTown` in `src/ingest/run.ts`). Checked live:
  Minnesota's run finished (123 stores); New Jersey's 300 plus 12 town pages (58 more) gave 243 New Jersey stores.
- **A failing area waited only 5 minutes** before trying again; now 5, 10, 20 minutes and so on up to 6 hours.
- **Accuracy scores:** a sale that started or ended after potHole's copy counted as a wrong price (Dutchie's specials
  don't change an item's update time), and a store with almost everything changed scored 0% on the few items left. Sale
  changes now count as "changed since potHole's copy", and a store with fewer than 20 comparable items isn't scored.
- **A Weedmaps deal whose text was one deal showed twice** on Store deals; now once.
- Removed the leftover owner screens' files (Review, Products, Report), unused since 2026-10-19.
- Then fixed too (Joseph: "fix the last 3 please"):
  - **Multipacks priced for one piece:** "Cadillac Rainbow | Infused Joints | 1g each | 28pk" at $3, sold as "1 g", was
    read as $3 for 28 g ($0.11/g). A multipack that would cost under $0.30 a gram for the whole pack is now one piece's
    price (`packTier()` in `src/lib/products.ts`, used by all four sources); real packs, like 28 joints for $24.99,
    stay pack prices. Saved prices were corrected in `db/schema.sql`.
  - **Dutchie pausing itself:** 7 one-hour pauses in a day at a fixed 4 s between requests. Now a site that answers with
    a bot check or a rate limit is asked more slowly (the gap doubles with each, up to 8 times, and eases back with each
    answer that gets through); the hour's pause is the last resort (`src/ingest/http.ts`).
  - **Map labels:** the map style adds a second line in a place's own script, and the font server has no letters for
    some (the Osage Nation's, near Miami, OK): blank lines and two font 404s. Labels are in Latin letters only now
    (`AreaMap.tsx`). App 0.4.7.

### Price trend (2026-10-19)
- Joseph picked it from the sample repos' leftovers ("Number three first"). Reports > Price trend: for the whole US or
  one state, whether the same items' prices went up or down each day, by category (Flower, Vapes, Pre-rolls,
  Concentrates, Edibles, everything), as a chart (100 = the day before the first) and a table: last 7 and 30 days,
  since the start, without sales, and how many prices went up or down.
- Only prices that existed the whole day count, so stores and states still loading don't move it. Each change is a log
  ratio averaged over every such price; changes over 3x either way are left out as data problems. The worker adds each
  finished day (Central time) from `price_history` (`src/server/price-index.ts`, table `price_index`,
  `/api/price-index?state=`).
- Checked against WeedBuddy's open dataset (github.com/sarmis500-web/cannabis-price-index, CC BY 4.0, loaded weekly into
  `outside_medians`): potHole's median eighth by state and city next to WeedBuddy's, with WeedBuddy's rules (recreational,
  $8 to $120, 50 prices a state, 15 a city). WeedBuddy covers MI, OH, MD, CA, AZ, NV and CO.
- Fixed the same day: the Reports screen failed on minime ("time zone "US/Eastern" not recognized"). Postgres 18's image
  has only current zone names; 189 stores had old ones. They're renamed (`db/schema.sql`) and mapped on save
  (`canonicalZone()` in `src/lib/hours.ts`).
- Also fixed: Reports took about 80 s with the whole US loaded (medians over every price, weekday patterns over all price
  history). Those and the WeedBuddy check are kept in `report_cache` and rebuilt in the background every 6 hours
  (`src/server/report-cache.ts`): 0.4 s now. First trend day, 2026-10-18: 800,792 prices, 3,485 up and 7,823 down, -0.1%.
  WeedBuddy check: MI and MD match ($20, $35), CO -0.8%, OH -2.8%, CA -7.7%, AZ -12.5%, NV +12.6%. App 0.4.6.
- Not wanted (Joseph, 2026-10-19): Weedmaps delivery-only services ("more hassle than what it's worth for legality
  wise"), and keeping trip routes inside the state (searches already stay in the state).

### Cameras and the offline phone (2026-10-19)
- **Suspected Flock cameras:** Flock Finder's spots (WiGLE WiFi sightings), loaded weekly in the worker
  (`src/server/suspected-cameras.ts`; 60,646 US spots). Orange rings in the camera layer, labeled unverified, with WiGLE
  credited as Flock Finder's data terms ask.
- **Cameras along a planned trip's route,** while the camera option is on: within 150 m of the route, marked at any zoom,
  with a count (`POST /api/cameras {line}`). A 9-mile Tulsa route: 17 mapped cameras and 6 suspected spots.
- **Reporting cameras:** "Add or fix it on OpenStreetMap" in each camera's popup and under the camera option. Each person
  uses their own free OpenStreetMap account, and DeFlock's map and potHole's both read OpenStreetMap. Flock Finder takes
  no reports (only WiGLE WiFi data).
- **The offline phone backup:** PLAN-NO-NODE.md "Phone backup" items 3, 4 and 7 (downloaded areas, the check against
  minime, routes with no internet). App 0.4.5.

### The trip's bill (2026-10-18; PLAN-BILLS.md)
- Joseph: "TRACK THE BILL LIKE SUBTOTAL FOR THE money for the trip". His choices: estimated tax, history synced across
  devices, no budget.
- **The cart** shows a bill per store and for the trip:
  - subtotal, estimated tax (each store's rate from `/api/trips?rates=`, the search's tax rules; "included" where the store
    says so, "rate unknown" where potHole has none) and total;
  - a "Paid" box per store, kept with the cart and synced like it;
  - savings from sales and against typical prices nearby.
- **"Finish trip and save the bill"** saves the trip to the profile (`trips`) and empties the cart.
- **The Trips tab:**
  - each trip's bill and items, and monthly totals of spent and saved;
  - paid amounts can still be filled in, a receipt photo added per store (the camera on a phone; `trip_photos`, opened
    with the trip's own key), and a trip removed.
- **Tested on minime with a throwaway profile:** the tax rate, the cart with a paid amount, finishing, filling in paid
  afterwards, the receipt photo (and a wrong key refused), and another profile seeing nothing. App 0.4.4.

### "Build the rest" (2026-10-18)
- **Dutchie's 24-hour rule** counts the source's passes over all of Joseph's states together (a source runs one area at a
  time), not each state alone. Measured then: Dutchie's latest passes over the three states took 3.1 h in all (many
  stores were skipped as got earlier in the cycle), so they stay on 12 hours for now.
- **State license lists** for New York, Connecticut, Massachusetts, Washington and California as well as Oklahoma,
  Missouri and Michigan (PLAN-REGISTRIES.md).
- **Purchase limits for every state with a program**: 62 rows, 39 states and DC, medical and recreational. They include
  edible caps in mg THC and the states that count other forms as flower (New Jersey, Rhode Island, Mississippi, Montana,
  Maine). The other states come from IndicaOnline's state table (updated 2026-07-06), and each row names its source.
  Not listed: states with no sales (shown as "medical sales only" and the like).
- **Store-website menus:**
  - **Sweed** (Zen Leaf and others): the menu is in the page's own data, 24 products a page with stock. Zen Leaf
    Buchanan: 419 products on 18 pages in 34 s, every size with stock, 205 on sale.
  - **Shopify** (`/products.json`), when the store sells cannabis there (Safeport's lists none).
  - Both go through the Dutchie reader, after Dutchie, Weedmaps and Jane in menu priority.
  - **Joint Commerce** has no menus of its own (it syncs from Dutchie, Jane and Blaze, which potHole reads directly).
  - **Hytiva** has no store menus to read (a strain and education site).

### Joseph's answers, 2026-10-18
- **All four sources in "Load stores and menus here":** Dutchie, Weedmaps, Jane, then Leafly. Leafly reads the Leafly
  page of each state under the box and keeps the stores inside it. ("four of them ... all of them".)
- **Outlier flag loosened** ("I want to be able to see my $2.95 carts"): a cheap price is flagged only under a sixth of
  the state median (was a third). Expensive prices are still flagged at 3×. About 169,000 prices lose the old flag as
  each area's refresh finishes.
- **M and R, color-coded:** every result row shows M (medical) or R (recreational), from the item's own license or a
  store that sells only one. Medical rows are blue and recreational rows green, with a key above the table.
- **Medical card holders see recreational items too**, marked R ("Medical card holder (recreational items too, marked
  R)"). Near Detroit: 200,788 offers for a card holder, 199,478 for a recreational buyer.
- **Every package on its newest major version:**
  - maplibre-gl 6.15 (the security fix; its worker file is pointed to with `setWorkerUrl`, without which the map drew
    no roads, labels or pins);
  - React 19.3.1, Next 16.4.2, terra-draw 1.38, Electron 44.9, ESLint 10;
  - TypeScript 7.0.2 as `tsc`, with the TypeScript 6 API kept for typescript-eslint (`typescript` is
    `@typescript/typescript6`; `@typescript/native` is 7);
  - @types/node 26, Capacitor 8.5.3, PGlite 0.5.10 with PostGIS 0.2.10, fflate 0.8.3;
  - Node 26 for the image build;
  - Postgres 18 with PostGIS 3.6 (`deploy/minime/upgrade-postgres-18.sh`).

  `npm audit`: the app has 0. The root has 13, all in `braces` (under eslint-config-next) and `sprintf-js` (under
  electron-builder), with no fixed version of either yet. Both are PC-only build tools. `npm audit fix --force` would
  downgrade eslint-config-next to 14, so it wasn't run.

### Joseph: "any more features? make them all" (2026-10-18)
- **Leafly in every state**, like Dutchie, Weedmaps and Jane ("there's four of them"): a state's Leafly page lists every
  store (`listStoresInState`, `?page=N`, 30 a page; Oklahoma 1,113 on 38 pages), so no town list is needed. Leafly also
  skips stores got earlier in the same cycle.
- **Deal type filter fixed:** an item matches only its own deal of the kinds picked (`deal_kind_of()` in
  db/schema.sql, the same rules as `classifyDeal`); a sale price without a deal title counts as Sale. Store-wide deals
  are on the Store deals list.
- **Flower kind** (Buds, Smalls, Ground, Shake / trim, Infused, Flower with no kind given), from the stores' own labels
  and shake or trim in the name (`flower_kind_of()`), with counts and "Hide shake, trim and ground flower". The search
  box reads "no shake", "without trim", "no ground", "smalls", "shake". Fixes the shake bugs.
- **Shelf** (Exotic, Top shelf, Premium, Reserve, VIP, Mids, Craft, Value, Mid shelf), only the words stores put in
  item names (`tier_of()`), shown only when present; "top shelf", "exotic", "mids" in the search box.
- **Terpenes** on screen: chips for the terpenes the matching items list (Jane's menus have them).
- **Ending soon** on deals: "Ends today / tomorrow / in N days" within 3 days, on the Store deals list and in the map's
  store popup (not Weedmaps' daily deals, which renew every day).
- **Trip planner speed:** `cheapestSets()` keeps only the best sets as it goes. 10 lines, 4 stops, up to 120
  candidates: 0.33 s and a few MB, against 4.4 s and about 460 MB.
- **Dutchie stock per size** (`prices.stock`, from `POSMetaData`): "3 left" or "sold out" under Size when 10 or fewer.
- **Docs:** README says how to add states to the road map and shows whole-state, Leafly-by-state and license-list
  ingests; `testdata/*.py` run from anywhere and `normalize.py` writes `out/menu_items.csv`; the New Buffalo, MI and
  Springfield, MO areas are in `testdata/out/area-*-cheapest-2000.csv` (the CSV API's 2,000-row cap).
- **State license lists** (the "master store list" item): built for Oklahoma, Missouri and Michigan (PLAN-REGISTRIES.md).

### Rest of PLAN-SCALE.md (2026-10-17, "rest of [the] plan")
- Backing off when a source's site refuses (2e), and Joseph's states first in the queue.
- Refresh progress (step 5): time left, the waiting queue and pauses on the Data screen; loading areas on the map; the
  search runs again when a load finishes.
- Purchase limits (step 3) for Oklahoma, Missouri and Michigan: under Size, marked sizes, row badges and cart warnings.
- Random accuracy checks (step 4): daily, with scores on the Data screen. App 0.4.0. Details in PLAN-SCALE.md.

### Store deals list (2026-10-17)
- Joseph: "a deal that the stores offer per store ... so I can scroll through deals in the area to help save some money
  instead of just raw price". Above the results: Products | Store deals. The list has every deal the stores in the
  searched area offer, nearest first (store_deals: Dutchie specials, the Weedmaps deals feed, Jane, Leafly). It has a
  text filter ("cart", "28g") and kind chips, plus "Open to everyone", which hides deals only for veterans, first-time
  patients and so on. `src/components/DealsList.tsx`. Tulsa, 15 mi: 880 deals at 61 stores.
- The Deal column is now "vs. nearby": the line that says how far under or over the typical price nearby it is. No score
  number ("I don't want the number"). It still sorts.
- Deal text (Joseph: "yes add the reload bar and the rest"): Weedmaps' deal text is saved whole (`store_deals.detail`) and
  shows under the title, folded after 140 characters. A Dutchie special's longer description shows there too. Sized
  bundles ("3g for $25", "28g/$150") are marked Bundle (`classifyDeal`). Both apply as each store's deals refresh.

### Reload bar (2026-10-17)
- An open web page kept showing the old screens after an update. Now `mobile/src/UpdateBar.tsx` compares the page's script
  file with the one minime's page names, every 5 minutes and when the tab comes back into view. When they differ, it
  shows "A new version of potHole is ready" with Reload and Not now. Web only: the phone app's screens are in the APK.

### Where: no Look button (2026-10-17)
- Joseph: "the button that says look we can get rid of". Pin, Shape, Freehand and Edit switch off when clicked again;
  with none lit, store pins open their details (what Look did). After a search with a pin, none is lit. App 0.3.6.

### No longer apply (2026-10-17)
- Telegram bot takeover and "digests marked sent when Telegram fails": the bot was removed (2026-10-15).
- "Second app instance keeps starting", the Windows app's own database, and plain-http phone traffic to the LAN
  gateway: the Windows app is retired; phones and computers use `https://pothole.minijoe.dev`.
- Routing one state at a time: minime routes the whole US. Dutchie from minime: works through Perl
  (HANDOFF.md "Step 2 retry from minime").

### Area and travel
- [x] State borders on the map (2026-10-17): every state outlined in bold; with "Stay inside state" set, that state
      is outlined in green and everything outside it is dimmed (`/api/states`, outlines simplified to about 1 km).
- [x] Street camera layer (2026-10-17, off by default; "Show street cameras and plate readers on the map"):
      license plate readers in red and other cameras in gray, with a cone for the way a camera faces when it's
      known, and a popup with the maker and operator. From OpenStreetMap (the data DeFlock maps) through Overpass,
      cached per 0.25-degree square for a week (`src/server/cameras.ts`); "© OpenStreetMap contributors" shown.
      Downtown Tulsa: 380 cameras, 96 plate readers (93 Flock). Sources checked and not merged in: ringmast4r/FLOCK
      (mostly OSM, others with no clear license, last updated 2025-11), simeononsecurity/flock-finder (every spot
      inferred from WiFi in WiGLE, whose terms don't clearly allow sharing), MapQuest (not an open feed).
      Not built yet: cameras along a planned trip route.
- [x] Pin, shape and freehand areas; several areas merged into one search
- [x] Travel by straight-line miles, by drive minutes (Valhalla isochrones), or nearest N stores
- [x] Keep results inside one state; live preview of the buffered area and store count
- [x] Self-crossing shapes blocked, 20,000 sq mi cap, freehand smoothing and auto-close, edit, undo/redo
- [x] Search from my location, a city, an address or a ZIP code (Photon, zippopotam.us)
- [x] Drive minutes to each store in the results

### Sources and stores
- [x] Weedmaps stores and menus; Leafly stores
- [x] Leafly menus (2026-10-16) from Leafly's JSON API, for stores with no Weedmaps menu, so no store is
      listed twice (a fresh Weedmaps menu takes a Leafly one down). Menus Leafly hasn't seen updated in 30
      days are skipped. Each size is its own price, with Leafly's sale price; Leafly's "Other" category is
      typed from the name where it can be. Also from Leafly for every store with a menu: license number,
      website, and its deals with weekdays and end dates. Oklahoma test towns: 23 stores, 14,178 items.
- [x] Dutchie stores, menus and specials (2026-10-16), by area like Weedmaps (`npm run ingest -- dutchie`),
      from Dutchie's GraphQL API through curl. Dutchie's menu is used first (Joseph, 2026-10-17); Weedmaps then
      skips that store's menu. "Load stores and menus here" loads Dutchie, then Weedmaps. Each size is its
      own price with Dutchie's special price; a store selling both medical and recreational at different
      prices lists each. Springfield, MO test box: 10 stores, 11,621 items.
- [x] Jane stores, menus and specials (2026-10-17, `npm run ingest -- jane --bbox ...`), from Jane's search
      (Algolia) with the public key Jane's store pages give every visitor, read each run and never saved. Through
      curl on the PC. Menus for stores with no Dutchie or Weedmaps menu; each size is its own price with Jane's
      sale price; specials come from the menu items. Terrabis, Springfield, MO: 620 items, 20 specials.
- [x] Store websites (2026-10-16, `npm run ingest -- websites`): records what each store's site runs on
      (Dutchie embed, Dutchie-built, Buddy, Jane, Sweed, WordPress, ...), links the Dutchie store the site names
      (or the nearby Dutchie store that matches) and saves that menu, and reads the menu from the site's own
      pages when they list Dutchie storefront products (Cookies' site: 2,584 products).
- [x] Scored store matching across sources (`npm run eval-matching`: 16 of 16 pairs)
- [x] Flags for renamed stores, bad map pins, pins outside the address's state
- [x] Store hours and open now, license number, medical/recreational/hybrid store type, services
      (storefront, pickup, delivery), paid placement tagged and never used in ranking
- [x] Store opened, closed, reopened, renamed and license-changed events
- [x] OMMA license check (2026-10-16): `npm run ingest -- omma --state oklahoma` (or a scheduled "OMMA
      license check" on the Data screen) looks up every Oklahoma license number potHole has in OMMA Verify,
      saves status, trade name, address, phone, hours and expiry in `licenses`, and flags stores whose license
      is suspended, expired, past its expiry date or not found. Test data: 143 licenses, 14 stores flagged.

### Prices and comparing
- [x] Fixed 2026-10-17: sizes in names: "1g+1g" is 2 g, "2 x 1g" is 2 g, "(5x.7g)" is 3.5 g, "1/8th" is 3.5 g,
      "1/4th" is 7 g (`weightFromName()`).
- [x] Every size as its own price; price per gram; price per 100 mg THC for edibles, drinks, flower and
      concentrates
- [x] Medical/recreational per item (Weedmaps item license) with a "Buying as" filter in search and trips
- [x] Prices after tax (state, excise, county and city layers in Settings)
- [x] Which price counts (best, menu, regular); my discounts per store or brand; deals I qualify for
- [x] Typical price nearby, deal score with reasons, "lowest in N days", how long a sale has run
- [x] Same product at many stores shown once; product page with every store's price and price history
- [x] Map pins colored by price per gram and clustered when zoomed out
- [x] Sort by price, distance, drive time, after tax, deal score, and price/distance combinations
- [x] CSV export; search kept in the URL with a Share button; saved searches

### Filters and search
- [x] Products folds (2026-10-17): Product type, Size, Concentrate type, Vape type, Strain type, Infused, Name/strain/
      brand, and Price and THC each fold, closed by default, with the number set on the closed header, e.g.
      "Concentrate type (2)" (Joseph also asked for Product type and Size, and a label for Size).
- [x] Product type, size, name/strain/brand, max price per gram, min THC, on sale, open now
- [x] Concentrate type, vape type, strain type, infused flag
- [x] Include or exclude stores and brands; storefront vs delivery; deal type
- [x] Facet counts that narrow each other; free-text search; type-ahead suggestions
- [x] Hide prices with data problems

### Deals
- [x] Fixed 2026-10-17: deal days read as ranges and lists ("Mon-Fri" is Monday to Friday, "Sat/Sun" both,
      "Fri-Sun" wraps, "Mon, Wed & Fri" all three); short names alone no longer count, so "Sun-grown" isn't Sunday.
- [x] Fixed 2026-10-17: lines with no number, no audience and only a deal word or a call to action ("Check out our
      deals!", "sign up for our loyalty program", "Claim the deal before you head in") aren't saved as deals.
- [x] Deal kinds (BOGO, % off, $ off, bundle, loyalty, sale), audience (veteran, senior, first-time,
      industry, student, medical), weekdays and end dates read from deal text (see bugs above)
- [x] Leafly deals; item sale prices from Weedmaps
- [x] Weedmaps deals feed, pulled with every Weedmaps refresh (2026-10-16): each store's daily deals, plus
      the deal lines listed in a deal's text, promo codes and first-time deals. The last feed deals are
      kept if the feed fails. Miami test area: 72 deals, 49 stores, 142 deal rows.

### Trip planning
- [x] Trip checklist (2026-10-17): each stop lists what to buy there with a checkbox (saved in the cart, so it
      follows the profile); a stop with everything ticked is crossed off; "Navigate to next stop" opens directions
      to the first stop not done; "Re-plan from here" plans the stops left from where you are now.
- [x] Trip cart (2026-10-17, Joseph's design from 2026-10-16), replacing the shopping-list trip form:
      "Add to trip" on every result and on every store's price on a product page puts that exact item at that store
      in the cart; "Add the cheapest" / "Add the closest" on a product page lets potHole pick the store for that
      size. The cart lists items by store with a total and remove buttons, and stays on the device. "Plan route"
      makes its stores fixed stops (up to 8; `/api/trip/stops`, `planRoute()`): fastest order, leave-by window that
      fits store hours, each stop with what to buy there, the route on the map and a Maps link. Tested in Chrome
      on pothole.minijoe.dev: 2 items at 2 Miami-area stores, 33 min, 14.4 mi, leave 10:24 AM to 8:56 PM.
- [x] The cart follows the profile (2026-10-17): saved on the server too (`carts` table, `/api/cart`), so a phone
      and a computer with the same profile code have the same cart; each device keeps its own copy for when it's
      offline, and the newest change wins. This is "Send to phone": set the phone to the computer's profile code once.
- [x] Cheapest stores for a shopping list with a max number of stops, savings vs the best single store
- [x] Fastest order, leave-by window that fits store hours, tries tomorrow when today doesn't fit
- [x] Route line and numbered stops; "Navigate" links for each stop and the whole trip
- [x] Routes that leave the locked state are flagged and listed last

### Price trust
- [x] Source, fetch time and "check it yourself" link on every price; trust score per price
- [x] Outlier, impossible THC, THC bunching, low-THC flower, multipack and fake-sale ("was" price) flags
- [x] Strain type from the name first, then the genetics tag (Weedmaps' category is never used)
- [x] Product keys, name splitting; "Might be the same product" on a product page
- Price reports with photos, their review queue and product merging are built but have no screens since 2026-10-19
  (Joseph: no owner tools; no stranger reports yet; merging shelved). The server keeps them behind the owner key.

### Keeping data fresh
- [x] **Built to scale, step 1 of `PLAN-SCALE.md` (2026-10-17, live on minime):**
  - Refreshes run in their own worker container (`POTHOLE_ROLE`), so restarting the server doesn't cut one off.
  - One refresh per source, side by side (up to 3), each site at its own pace.
  - "Refresh now" and "Load stores and menus here" queue areas in the database (`requested_at`).
  - Refresh tiers: Joseph's states (`coreStates`: OK, MO, MI) every 12 h, or 24 h when a pass runs longer. Elsewhere
    weekly while the state is searched, else every two weeks. A due area in a state being searched goes first.
  - Menu snapshots pruned to 7 days (this was a bug: never pruned).
  - Searches about 25% faster with the same results (ties in a fixed order), and repeated searches come from a
    cache (0.03 s).
  - Request limits: 120 searches a minute per profile, 300 per IP, 20 refresh requests an hour; the owner key isn't
    limited.
- [x] Go next to the search box keeps the ticked filters (it used to clear them when the box was empty), and Where
      folds like the other sections (2026-10-17, app 0.3.4).
- [x] "Load stores and menus here" while another refresh runs (2026-10-17): the areas are saved and queued (never-run
      areas go first) instead of an error ("A refresh is already running"), and the search screen shows progress
      ("Loading: Weedmaps, 125 of 136 stores · 2 of your areas still to load") until they're done. The Bun
      server marks a refresh cut off by a restart as failed, so it doesn't stay "running".
- [x] Scheduled refreshes in minime's worker, spread over 30 minutes, run reports
- [x] Never save a partial menu; keep the last good menu when a refresh is short, empty or blocked
- [x] Price history rows only on change; removed items marked, not deleted; daily menu snapshots
- [x] Response cache with an expiry (`--cache-hours`); "last refreshed N hours ago" on the page
- [x] Batched menu saves (fast ingest)
- [x] Fixed 2026-10-17: a refresh whose run record can't be written lets go of the refresh lock (it used to
      stick until restart, "Another refresh is already running").

### Fixed 2026-10-17 (ROADMAP step 4)
- [x] Run from source, the server listens only on this machine (`next dev -H 127.0.0.1`, same for `npm start`),
      as the Windows app already did. Other devices go through `npm run lan`, which checks the access key.
- [x] Search and trip planning send the reason when they fail (503 "the database isn't running or can't be
      reached", or 500 with the error) instead of an empty 500 (`src/server/errors.ts`).

### Alerts and reports
- [x] Saved-search alerts (new low, drop, new match, cheapest store changes); daily and weekly digest
- [x] Median price by state and city, day-of-week patterns, state programs (as of mid-2025), the price trend
      (2026-10-19). The Telegram bot was removed (2026-10-15).
- [x] `/api/v1/search` for scripts (fields, JSON lines, CSV, JSON errors)

### Apps
- [x] On a computer: `https://pothole.minijoe.dev` installs from Chrome or Edge as its own app window (manifest,
      2026-10-17; Settings > Get the app). The old Windows app (`release/potHole-Setup-0.1.0.exe`, its own server
      and Docker Desktop) is retired and was uninstalled from Joseph's PC.
- [x] Several people on one server (2026-10-17): each phone or browser has a private profile, so saved searches
      and alerts stay separate; Settings > Your profile shares one across devices with a code. No passwords.
- [x] Android app (`release/potHole-0.4.9.apk`, also downloadable from the website). Since 2026-10-17 it uses potHole on minime
      (`https://pothole.minijoe.dev`) out of the box, with no key (Joseph: anyone with the app can use it), and falls back to its own database and
      refreshes when minime is down, a call fails twice, the key is refused, or minime's menus are over a day old;
      a yellow line says so. Its own database opens only when needed. "Pretend minime is down" tries it.
      Tested on the emulator: a cleared install searched minime's menus right away (Miami, OK: 21 stores);
      pretend down. Not tried on a real phone yet. Since 0.4.5 it can keep areas offline (menus and drive times).

## Library and tool capabilities

| Tool | What it gives potHole | In potHole now |
|---|---|---|
| terra-draw | Point, polygon and freehand drawing, validation, editing, undo/redo, smoothing | Yes |
| PostGIS | Buffer, union, state intersection, `ST_Covers`, `ST_MakeValid`, nearest stores, route-in-state check; `pg_trgm` for look-alike products | Yes |
| Valhalla | Isochrones, matrix, routes | Yes (drive-time areas, drive minutes, trips; the whole US on minime) |
| Turf | Buffer, intersect, kinks, clustering in the browser | No (terra-draw, PostGIS and MapLibre cover it) |
| Leaflet.draw, Leaflet.FreeDraw, Leaflet.buffer | Drawing ideas only (Leaflet plugins; potHole uses MapLibre) | No |
| openrouteservice | Isochrones, matrix, avoid polygons | No (Valhalla does it) |
| OSRM | Fast matrix and trip order, no isochrones | No |
| routingpy | One client for several routers | No |
| Splink | Matching on Postgres | No (its weighted-evidence idea is in the store matcher) |
| dedupe, recordlinkage, Zingg | Other matching libraries | No |
| Scrapy, Crawlee | Crawlers with throttling, retries, cache, resume | No |

The 69 repo notes behind these features are in `research/repo-features/`.
