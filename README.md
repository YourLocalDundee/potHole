# potHole

Compares dispensary menu prices inside an area you pick on a map, with a travel distance and a state lock.

potHole runs on minime (a home server) at **https://pothole.minijoe.dev**. Use it two ways:

- **Android app.** Gets everything from minime over Wi-Fi or mobile data. When minime can't be reached, it uses
  its own database and fetches menus itself, and it can keep areas on the phone for trips with no signal.
- **In a browser,** or installed from Chrome or Edge as its own app window.

Anyone with the app or the address can use it: no account, no key. Each phone or browser has its own private
profile for saved searches, alerts, the cart and trips.

The [user guide](#user-guide) below explains every screen. How it's built and run: [From source](#from-source),
[On minime](#on-minime-home-server), and `HANDOFF.md`.

## Android app

Install `release/potHole-0.4.9.apk`, or open `https://pothole.minijoe.dev` on the phone and use **Settings > Get
the app** (about 29 MB). Allow installing from your browser or file manager when Android asks. It installs over an
earlier potHole app and keeps its data.

That's all: it uses minime right away.

- **When minime is down:** if minime can't be reached, or its menus are more than a day old, a yellow line at the
  top says the phone is using its own data. Then it refreshes menus itself until minime is back.
- **Trying it out:** **Settings > Server > Pretend minime is down** tries that mode before a trip.
- **Keep this area offline,** under the results after a search (up to 100 stores), stores that area's menus,
  deals and drive times on the phone. Searches and trips there then work with no internet. **Settings > Offline
  areas** lists them, with **Update**, **Check against minime** and **Remove**.

How the phone gets things when it's on its own:

- **Menus:** from Dutchie, Weedmaps, Jane and Leafly, fetched by the phone with the honest User-Agent
  `potHole/0.1 (personal price comparison)`.
- **Drive times and routes:** from the kept areas' drive times, else the public Valhalla server (FOSSGIS e.V.).
- **Maps** come from OpenFreeMap, and **place search** from Photon (komoot) and Zippopotam.us.
- **Mobile data:** loading menus uses mobile data when you're not on Wi-Fi.
- **Refreshes** run only while the app is open.

## On a computer

Open `https://pothole.minijoe.dev` in Chrome or Edge and choose **Install potHole**: the install icon in the address
bar, or **Settings > Get the app**. It opens in its own window and gets everything from minime, so nothing runs in
the background on the computer.

To have your saved searches, cart and trips on another device, copy the code in **Settings > Your profile** and enter
it there with **Use this code here**.

## User guide

### Screens

| Screen | What it's for |
|---|---|
| **Search** | Pick an area and what you want, compare prices and store deals, add items to a trip |
| **Saved** | Searches you saved, their alerts, and the daily or weekly digest |
| **Trips** | Finished trips: what each cost, what you paid, what you saved, receipt photos, totals by month |
| **Alerts** | Price alerts from your saved searches |
| **Reports** | The price trend, potHole's prices against WeedBuddy's, typical prices by state and city, price changes by weekday, store changes, state programs |
| **Data** | What's loaded and kept fresh, the refreshes running and waiting, their reports, and the accuracy checks |
| **Settings** | Which price counts, deals you qualify for, your discounts, your profile, getting the app, and (in the phone app) the server and offline areas |

On a phone the screen names scroll sideways in the top bar.

### Find the cheapest price near you

1. **Where.** Type a city, address or ZIP and pick it from the list, or press **Use my location**. You can also mark
   the map yourself:
   - **Pin** drops a point.
   - **Shape** draws an area corner by corner; tap the first corner to close it.
   - **Freehand** draws with your finger or mouse.
   - **Edit** moves a shape or its corners.

   Once a pin or shape is done, the map only moves: touching or dragging it won't change your area. Press **Edit**
   to change it, or **Pin**, **Shape** or **Freehand** to draw a new one. **Undo**, **Redo** and **Clear** work while
   drawing and after. Tick **Several areas** to search more than one place at once. Any size of area works; a whole
   state takes about 25 seconds, and a very large area needs a product type or size.
2. **How far.** Pick one:
   - **Miles:** a straight-line distance from your pin or shape.
   - **Drive minutes:** the area you can drive to in that time.
   - **Nearest stores:** the closest N stores, however far.

   The map shows the area, with its size and how many stores are in it.
3. **Stay inside state.** Pick your state to search only stores in it. Use this when you're traveling and must buy
   in-state. The area is cut at the state line, and the map outlines that state in green and dims the rest.
4. **Show street cameras and plate readers on the map** (optional):
   - mapped cameras from OpenStreetMap, with plate readers in red;
   - Flock Finder's *suspected* spots in orange (guesses from WiFi sightings);
   - with a planned trip, the cameras along its route.

   **Add or fix it on OpenStreetMap** reports one.
5. **Buying as.**
   - **Medical card holder** shows medical items and recreational ones too (marked R).
   - **Recreational (no card)** shows recreational items only.
6. **What.** Type what you want in the top box and press **Go**, and the filters fill themselves in. For example:
   `live rosin 1g under 30`, `sativa eighth over 25% thc`, `concentrate under $10/g`, `no shake`, or `top shelf`.
   Or type what's on the package, like `Jungle Juice sugar cones`: when the words don't work as filters, potHole
   looks for products with that name.
   Or set them by hand under **Products**. Each fold says how many of its filters are set:
   - Product type, Size, Flower kind, Shelf, Concentrate type, Vape type, Strain type, Infused, Terpenes.
   - Name, strain or brand.
   - Price and THC.

   **Size** also shows the state's purchase limits. The number next to a choice is how many prices it has in the
   area.
7. Press **Search**.

**Brands, stores and deals** narrows the results:
- Tap a brand or store to show only that one, or **×** to hide it.
- **Store offers** keeps stores with storefront, pickup or delivery.
- **Deals** keeps items on a BOGO, bundle, % off, $ off, loyalty or sale deal.

**Sorting and price** sets the sort order. **Show each product once** groups the same product across stores, and
**Drive minutes to each store** adds drive times. You can also sort by tapping a column header; tap again to
reverse it.

### Read the results

Each row is one product at one size at one store. Rows are tinted by who can buy them: **M** medical, **R**
recreational.

- **Store:** open now (hover for the week's hours), distance or drive time, and **navigate** (Google Maps
  directions). *Paid listing* means the store pays the app for placement; potHole's order ignores it.
- **Size:** with "3 left" or "sold out" when the store shows stock (Dutchie). A size over the state's purchase limit
  is marked.
- **Price:** the price that counts. By default that's the sale price, minus your discounts and deals you qualify for.
  *was* is the price before a sale.
- **$/g and $/100 mg THC:** what the price comes to per gram and per 100 mg of THC.
- **After tax:** an estimate with the store's state and local taxes.
- **vs. nearby:** how far under or over the typical price nearby, as a percent. Hover for the reasons.
- **Source:** which app the price came from and how old it is. *Trust* is how far to believe it; under 70% it's red.
  **check it** opens the item on the source's menu.
- **Notes:** data problems, such as a price far off the typical one or a size that doesn't match the name. **Hide
  prices with data problems** (under Price and THC) leaves them out.

On the map, store pins are colored green to red by each store's cheapest match. Tap a pin for the store's hours and
deals, with **Its prices**, **Only this store** and **Hide store**.

**Store deals** (next to **Products** above the results) lists every deal the stores in the area offer: bundles,
BOGO, % or $ off, loyalty, and deals for veterans, seniors or first-time patients. You can search the list, filter it
by kind, and see which deals end today or soon.

Tap a product's name for its **product page**:
- every store's price for the same product, at any size;
- its price history at that store;
- listings that might be the same product.

### Plan a shopping trip

1. Press **Add to trip** on a result, or on a store's price on a product page. **Add the cheapest** and **Add the
   closest** there let potHole pick the store. The cart lists items by store with a total, and warns when the trip
   goes over the state's purchase limits.
2. Pick a **Start**: the center of the search area, **Use my location**, or **Pick on map**.
3. Press **Plan route**.
   - The stops come in the fastest order, with what to buy at each.
   - You get the drive time and miles, and when to leave so every store is open. If today doesn't fit, it tries
     tomorrow.
   - With a state locked, a route that leaves the state is flagged.
4. On the way:
   - Tick items off as you buy them.
   - **navigate** opens a stop in Maps, and **Open the whole trip in Maps** opens the route.
   - **Re-plan from here** plans the stops left from where you are.
5. The **bill** shows each store's subtotal, estimated tax and total, what the sales took off, and how far under the
   typical prices the trip is. Fill in **Paid** with each receipt's total.
6. **Finish trip and save the bill** keeps it on the **Trips** screen. Add a receipt photo there; on the phone it opens
   the camera.

The cart and your trips follow your profile to your other devices.

### Save a search and get alerts

1. After a search, press **Save** and give it a name.
2. On the **Saved** screen, choose **Alert me when**:
   - the lowest price is new;
   - the price drops by a percentage you set;
   - something new matches;
   - the cheapest store changes.
3. Alerts are checked after refreshes, or press **Check alerts now**. They show on the **Alerts** screen and as a
   number on its tab.

**Run** puts a saved search back on the Search screen and runs it. **Today's digest** and **This week's digest** list
each saved search's best deals and its alerts.

### Reports

- **Price trend:** whether the same items' prices are going up or down, by category, for the whole US or one state.
  The chart starts at 100, so 102 means 2% higher. New stores being loaded don't move it.
- **Median eighth against WeedBuddy:** potHole's typical eighth next to WeedBuddy's published one, for the states and
  cities WeedBuddy covers. It's a check on potHole's prices.
- **Median price per gram** by state and city, **price changes by weekday**, **store openings and closings**, and
  **state programs**.

### What's loaded (Data screen)

- **Areas kept up to date:**
  - each area's source, how often it refreshes, when it last did, and when it will next;
  - **Refresh now** queues one;
  - what's running and waiting, with the time left.
- **Load stores and menus here,** on the Search screen, loads an area that has nothing yet from all four apps:
  Dutchie, Weedmaps, Jane and Leafly. The map shows it while it loads.
- **Refresh runs:** every refresh, with how many stores worked. **Report** shows its log and failures. *Kept last
  menu* means the app didn't answer, so the store's previous menu was kept.
- **Accuracy checks:** each day, potHole fetches 10 random stores' menus fresh and compares them with what it shows.
  It also checks one random town's store list. A score per app, and what didn't match.

minime keeps Oklahoma, Missouri and Michigan fresh every 12 hours. Other states refresh weekly while someone is
searching them, and every two weeks otherwise.

### Settings

- **Which price counts:** best (sale price, minus your discounts and deals you qualify for), the menu price, or the
  regular price ignoring sales.
- **Deals I qualify for:** veterans and military, seniors, first-time patients, industry workers, students, medical
  card holders. Those deals come off the price when ranking.
- **My discounts:** a patient-card, loyalty or employee discount, at one store, for one brand, or everywhere.
- **Your profile:** the code that puts your saved searches, cart and trips on another device.
- **Get the app** (on a computer), and in the phone app **Server** and **Offline areas**.

These choices are kept on each device.

### When you travel

1. On the Search screen, find where you are (**Use my location**) or where you're going.
2. Set **Stay inside state** to that state.
3. Press **Search**. If no stores are loaded there yet, press **Load stores and menus here**, wait, and search again.
4. Use **Drive minutes** or **Nearest stores** to keep it close, and plan the trip from the cart.
5. Going somewhere with no signal: press **Keep this area offline** first (phone app).

### Troubleshooting

- **"No stores are loaded in this area yet."** Press **Load stores and menus here**, and watch it on the Search screen
  or the Data screen.
- **No drive times, or "Can't reach the routing server."** minime's routing server and the public one were both out of
  reach. Try again in a minute. In a kept offline area, the phone uses its own drive times.
- **A store's menu is old.** Check its refresh on the Data screen. *Kept last menu* means the app didn't answer, and
  some stores are on no app at all (they come from the state's license list, without a menu).
- **The phone app restarts after being in the background.** Android closes apps that use a lot of memory while they're
  out of sight. potHole comes back to your last search.

## From source

Needs Node 22+ and Docker Desktop (for a local Postgres and Valhalla).

```powershell
copy .env.example .env
docker compose up -d          # Postgres + PostGIS on 5432, Valhalla routing on 8002
npm install
npm run migrate               # brings a database up to date (safe to run any time)
npm run load-states           # state outlines, run once
npm run ingest -- weedmaps --bbox 36.0,-96.6,37.1,-94.4
npm run ingest -- leafly --state oklahoma --towns miami,grove,vinita,nowata,bartlesville
npm run ingest -- dutchie --bbox 36.0,-96.6,37.1,-94.4    # Dutchie stores, specials, menus (needs curl or Perl)
npm run ingest -- jane --bbox 36.7738,-93.8364,37.6442,-92.7482   # Jane stores, specials, menus
npm run ingest -- websites --bbox 36.0,-96.6,37.1,-94.4   # store websites: Dutchie links, Sweed and Shopify menus
npm run ingest -- omma --state oklahoma   # checks the license numbers potHole has in OMMA Verify
# A whole state (any state): its bounding box, kept to the state's outline with --in-state.
npm run ingest -- weedmaps --bbox 41.6961,-90.4181,48.2388,-82.4135 --in-state MI
npm run ingest -- dutchie --bbox 35.9957,-95.7747,40.6136,-89.0988 --in-state MO
npm run ingest -- leafly --state new-mexico --in-state NM   # Leafly's state page, plus its town pages past 300 stores
npm run ingest -- registry --in-state MO   # the state's own license list (MO, MI, OK, NY, CT, MA, WA, CA)
npm run dev                   # http://127.0.0.1:3000 (this machine only; other devices use npm run lan)
npm run lan                   # optional: lets a phone's browser reach this server (prints its address and key)
```

The first time the `valhalla` container starts, it builds its road map from the `.osm.pbf` files in
`valhalla/custom_files` (Oklahoma's, `oklahoma-latest.osm.pbf`, to start), which takes a few minutes for one state.
To add states, download each state's `.osm.pbf` from https://download.geofabrik.de/north-america/us.html into the
same folder, delete `valhalla/custom_files/valhalla_tiles.tar` so the map is built again, and run
`docker compose restart valhalla`. For the whole country use `us-latest.osm.pbf` alone (about 12 GB, 4 to 5 hours and
8 GB of memory to build; minime's build is in HANDOFF.md, "Valhalla on minime"). A place missing from the local map
falls back to the public routing server (`VALHALLA_FALLBACK_URL`).

`--bbox` is `minLat,minLon,maxLat,maxLon`. Other ingest options:

- `--area file.geojson` keeps only stores inside that file's polygons.
- `--no-menus` loads stores without menus.
- `--cache-hours 6` reuses source responses fetched in the last 6 hours.
- `--no-schedule` leaves the area out of the scheduled refreshes.

Every area you ingest is refreshed on a schedule while the server runs. Set `POTHOLE_SCHEDULER=off` to turn that off.

Other commands:

| Command | What it does |
|---|---|
| `npm run typecheck`, `npm run lint` | Type check and lint |
| `npm run eval-matching` | Store matching against the hand-checked test list (precision and recall; `-- --sweep` tries other thresholds) |
| `npm run rekey` | Recomputes product keys after changing how they're made, without fetching menus again |
| `npm run explain-search -- '<search json>' [--plan]` | Times a search step by step, optionally with the database's query plan |
| `npm run icons` | Redraws the app icons |
| `cd mobile && npm install && npm run apk` | Builds the signed Android APK into `release/` and `public/downloads/` (needs JDK 21 and the Android SDK, platform 36) |
| `cd mobile && npm run build:web` | Builds the web page the Bun server serves (`mobile/dist-web`) |
| `cd mobile && npx vite` | Runs the phone app in a browser for development, with its own database. `window.potholeApi(path, init)` calls its API from devtools |

The APK is signed with `mobile/pothole-release.jks` (password in `mobile/keystore.properties`). Both are kept out of
git, with a copy on minime's SECRETS thumb drive (`minime-secrets/pothole/`): Android only installs an update signed
with the same key.

**Scripts and agents** can call `GET /api/v1/search?lat=36.87&lon=-94.88&miles=15&q=...`. It takes `fields=` and
`format=json|jsonl|csv`, and returns errors as JSON with a code. The file's comments list every parameter.

The old Windows app (`desktop/app/`, `npm run build:desktop`, `release/potHole-Setup-0.1.0.exe`) is retired.

## On minime (home server)

`deploy/minime/` runs potHole in Docker on minime: Postgres 18 with PostGIS, and the Bun server (`deploy/bun/`) as two
containers, `pothole-server-1` (web) and `pothole-worker-1` (refreshes, backups, accuracy checks, the price trend).
Only the gateway port (8380) is reachable, behind Caddy at `https://pothole.minijoe.dev`.
`deploy/minime/valhalla-compose.yml` is minime's own whole-US routing server; the public one is the backup.

```bash
bash deploy/minime/deploy.sh          # from the PC: builds on minime, restarts the server, then the worker
bash deploy/minime/deploy.sh --web    # the server only
```

The full deploy waits up to 15 minutes for running refreshes before it restarts the worker.

- **Open to everyone:** `POTHOLE_OPEN=1` lets anyone in without the access key, except for the owner's changes
  (`OWNER_ONLY` in `src/lan/proxy.ts`). Only scripts with the key reach those; the app has no owner screens.
- **The Bun server** answers the same `src/app/api` routes as `npm run dev` (Next), and serves the web page built
  with `cd mobile && npm run build:web`.
- **Backups:**
  - every 24 hours, into `/srv/media/backups/pothole` on minime (7 kept);
  - `deploy/pc/pull-backup.ps1` copies the newest to `D:\Backups\potHole` on the PC every 6 hours.

## Layout

- `db/schema.sql`: the tables. Every server start runs it, and so does the phone app when it changes; it's safe to
  run again.
- `src/ingest/`:
  - one adapter per source: `dutchie.ts`, `weedmaps.ts`, `jane.ts`, `leafly.ts`, `websites.ts`, `registry.ts`,
    `omma.ts`;
  - `save.ts`: store matching, menus, price history, snapshots, events and price flags;
  - `run.ts`: one ingest run and its report;
  - `http.ts`: polite fetching (pace per site, slowing down and resting when a site refuses); `http-cache.ts`: the
    response cache.
- `src/lib/`:
  - `normalize.ts`: sizes, price per gram, price per 100 mg THC, address matching;
  - `products.ts`: product keys, name splitting, multipacks;
  - `deals.ts`: deal types;
  - `limits.ts`: state purchase limits;
  - `bill.ts`: the trip's bill;
  - `trip.ts`: store sets and route order;
  - `hours.ts`: store hours and time zones;
  - `valhalla.ts`: drive times, drive-time areas and routes;
  - `net.ts`: requests to other sites (Node's fetch, then curl or Perl for sites that refuse it).
- `src/server/`:
  - `search.ts`: the search;
  - `scheduler.ts`: refreshes;
  - jobs: `accuracy.ts`, `price-index.ts`, `suspected-cameras.ts`;
  - also `alerts.ts`, `cameras.ts`, `tax.ts`, `offline-routing.ts`, `report-cache.ts`.
- `src/app/api/`: the API routes.
- `src/components/`: the screens, shared by the web page and the Android app.
- `src/lan/proxy.ts`: the gateway (access key, owner-only changes, request limits).
- `deploy/`:
  - `bun/`: the server image;
  - `minime/`: compose files, deploy and Postgres upgrade scripts;
  - `pc/`: the backup copy.
- `mobile/`: the Android app (Capacitor).
  - `mobile/src/server/` holds the phone's stand-ins for the server pieces: the database (PGlite, which is
    PostgreSQL with PostGIS compiled to WebAssembly, running in a worker), the API router, and requests through
    Android's HTTP client.
  - `mobile/vite.config.ts` swaps them in.
- `research/repo-features/`: notes on 69 sample repos (`D:\Projects\sampleRepos`).

## Test data

`testdata/out/` holds the hand-checked test lists for the Miami, OK tests: stores, every menu price, concentrates at
1/7/14/28 g, and the two test areas. `testdata/raw/` is the raw source responses they were built from, and the Python
scripts next to them rebuild the lists. `npm run eval-matching` checks store matching against `testdata/out/stores.csv`.
