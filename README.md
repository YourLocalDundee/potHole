# potHole

Compares dispensary menu prices inside an area you pick on a map, with a travel distance and a state lock.

There are three ways to run it:

- **Android app.** Works on its own, over Wi-Fi or mobile data. It keeps its own database on the phone
  and pulls menus straight from the sources, so it doesn't need your computer.
- **Windows app.** The same screens on your PC, with its own database (in Docker).
- **From source,** for development.

The phone and the PC don't share data: each has its own menus, saved searches and settings.

The [user guide](#user-guide) below explains every screen.

## Android app

Install `release/potHole-0.3.3.apk` on the phone (or open `https://pothole.minijoe.dev` on the phone and use
**Settings > Get the app**) (about 29 MB). Allow installing from your file manager
or browser when Android asks. It installs over the earlier potHole app and keeps its data.

**That's all.** Anyone who installs the app can use it: it gets menus, searches and trips from potHole on minime
(`https://pothole.minijoe.dev`) over Wi-Fi or mobile data, with no key or sign-in. When minime can't be reached,
or its menus are more than a day old, a yellow line at the top says the phone is using its own data, and it
refreshes menus itself until minime is back. **Settings > Server > Pretend minime is down** tries that before a
trip. The **Owner key** there is only for the server owner (removing refresh areas, server-wide settings).
The same address works in a browser.

**On its own (no server set):**

1. Open potHole. The first start takes about 10 seconds while it sets up its database.
2. Press **Set up data**, then **Load them** to download the US state outlines (once, about 9 MB). The
   "stay inside state" lock needs them.
3. Go to **Search**, type a city or ZIP (or press **Use my location**), and press **Search**. An area with
   no stores yet shows **Load stores and menus here**. Press it, wait about a minute for every 10 stores,
   then search again.

How the phone app works:

- **Menus** come from Weedmaps, fetched by the phone with the honest User-Agent
  `potHole/0.1 (personal price comparison)`, along with Weedmaps' deals feed. Leafly adds stores, hours and
  deals, and menus for stores that have none on Weedmaps (not yet tried from a phone).
- **Drive times, drive-time areas and trip routes** come from the public Valhalla server run by
  FOSSGIS e.V. for OpenStreetMap (`valhalla1.openstreetmap.de`). Your search area and the stores' locations
  are sent there. It's free and has fair-use limits, so potHole only asks when you search or plan a trip.
- **Maps** come from OpenFreeMap, and **place search** from Photon (komoot) and Zippopotam.us.
- **Mobile data.** Loading and refreshing menus uses mobile data when you're not on Wi-Fi. Searching
  uses the menus already on the phone.
- **Storage.** About 130 MB with one area of 11 stores loaded. It grows with every area you load.
- **Refreshes** happen only while the app is open; Android pauses it in the background. Each area
  refreshes once a day when it's due.
- **Not in the phone app:** Share and CSV export. The report photo opens the gallery, not the camera.

## On a computer

Open `https://pothole.minijoe.dev` in Chrome or Edge and choose **Install potHole**: the install icon in the
address bar, or **Settings > Get the app**. It opens in its own window from the Start menu or the desktop, and
gets everything from minime, so nothing runs in the background on the computer. Anyone can use it; nothing to
sign in to.

Each phone or browser keeps its own saved searches and alerts. To have yours on another device, copy the code
in **Settings > Your profile** and enter it there.

The old Windows app (`release/potHole-Setup-0.1.0.exe`, its own server and Docker Desktop) is retired.

## User guide

### Screens

| Screen | What it's for |
|---|---|
| **Search** | Pick an area and what you want, compare prices, plan a shopping trip |
| **Saved** | Searches you saved, their alerts, and the daily or weekly digest |
| **Alerts** | Price alerts from your saved searches |
| **Reports** | Typical prices by state and city, price changes by weekday, store changes, state programs |
| **Review** | Price reports you filed: accept, reject or reopen them |
| **Products** | Listings merged as the same product, and merging more |
| **Data** | The areas kept up to date, refreshing them, and a report for every refresh |
| **Settings** | Which price counts, your discounts, deals you qualify for, tax rates, the refresh schedule |

On a phone the screen names scroll sideways in the top bar.

### Find the cheapest price near you

1. **Where.** Type a city, address or ZIP and pick it from the list, or press **Use my location**. You can
   also mark the map yourself:
   - **Pin** drops a point.
   - **Shape** draws an area corner by corner; tap the first corner to close it.
   - **Freehand** draws with your finger or mouse; the shape closes when you come back to the start.
   - **Edit** moves a shape or its corners. **Look** lets you tap store pins.

   **Undo**, **Redo** and **Clear** work while drawing and after. Turn on **Several areas** to search
   more than one place at once.
2. **How far.** Pick **Miles** (a straight-line distance from your pin or shape), **Drive minutes** (the
   area you can drive to in that time), or **Nearest stores** (the closest N stores, however far). A dashed
   outline on the map shows the area, with its size and how many stores are in it.
3. **Stay inside state.** Pick your state to search only stores in it. Use this when you're traveling and
   must buy in-state. The search area is cut at the state line, and trips that cross it are flagged.
4. **Buying as.** **Medical card holder** shows items listed for medical patients; **Recreational** shows
   recreational items.
5. **What.** Type what you want in the top box, like `live rosin 1g under 30`, `sativa eighth over 25% thc`
   or `concentrate under $10/g`, and press **Go**: the filters fill themselves in. Or set the filters by
   hand:
   - **Products:** type, size, concentrate or vape type, and strain type.
   - **Infused flower and pre-rolls:** show all, only infused, or hide infused.
   - **Name, strain or brand.**
   - **Max price, Max $/gram, Min THC %.**
   - **On sale only, Open now,** and **Hide prices with data problems.**

   The number next to a choice is how many prices it has in the area.
6. Press **Search**.

**Brands, stores and deals** narrows the results:

- Tap a brand or store to show only that one, or **×** to hide it.
- **Store offers** keeps only stores with storefront, pickup or delivery.
- **Deals** keeps only BOGO, bundle, % off, $ off, loyalty or sale deals.

**Sorting and price** sets the sort order: price per gram, price, price after tax, price per 100 mg THC,
best deal, distance, drive time, or price then distance. **Show each product once** groups the same product
across stores. **Drive minutes to each store** adds drive times.

### Read the results

Each row is one product at one size at one store.

- **Store:** whether it's open now (on a computer, hover for the week's hours), medical or recreational,
  and **navigate**, which opens Google Maps directions. *Paid listing* means the store pays the source for placement; it
  doesn't change potHole's ranking.
- **Price:** the price that counts. By default that's the sale price, minus your discounts and deals you
  qualify for, or a newer price someone reported. *menu* is the listed price; *was* is the price before a
  sale.
- **$/g and $/100 mg THC:** what the price comes to per gram and per 100 mg of THC. *Typical* is the area's
  median for that type and size.
- **After tax:** the price with the tax rates from Settings.
- **Deal:** a score from 0 to 100 for how good the price is, with the main reason under it (cheaper than
  typical, on sale, lowest in N days, and so on). On a computer, hover for every reason.
- **Source:** which app the price came from and how old it is. *Trust* is how far to believe it; below
  70% it's shown in red. On a computer, hover over it for the reasons. **check it** opens the item on the source's menu.
- **Notes:** data problems, such as a price far off the median or a size that doesn't match the name.
- **Report:** tell potHole a price is wrong (see [Report a wrong price](#report-a-wrong-price)).

On the map, store pins are colored green to red by each store's cheapest match. Tap a pin to show only that
store, hide it, or list its items.

Tap a product's name for its **product page**:

- every store's price for the same product, at any size;
- its price history at this store;
- **Might be the same product:** listings that look like it, from a similar name or the same photo. Press
  **Merge** if one is the same product, so their prices are compared together. Merges are listed (and can
  be undone) on the **Products** screen.

### Plan a shopping trip

Under the results, **Shopping list trip** finds the cheapest way to buy a list:

1. Add each item: type, size, and optionally a concentrate or vape type and a name, strain or brand.
2. Pick a **Start**: **Use my location**, **Pick on map**, or the center of the search area.
3. Set **Most stores to visit**, **Minutes inside each store**, and when you'll leave (blank means now).
4. Press **Plan trip**.

Each option shows its total cost, the stops in the fastest order, the drive time and miles, and when to
leave so you reach every store while it's open with your shopping done before it closes. If nothing fits
today it tries tomorrow. It also shows how much it saves against the best single store. **navigate** opens
one stop in Google Maps; **Open the whole trip in Maps** opens the route. Prices with data problems are
left out of trips. With a state locked, routes that leave the state are flagged and listed last.

### Save a search and get alerts

1. After a search, press **Save** and give it a name.
2. On the **Saved** screen, choose **Alert me when**:
   - the lowest price is new;
   - the price drops by a percentage you set;
   - something new matches (a brand or strain shows up);
   - the cheapest store changes.
3. Alerts are checked after every refresh, or press **Check alerts now**. They show on the **Alerts**
   screen and as a number on its tab. The Windows app also shows a Windows notification.

**Run** puts a saved search back on the Search screen and runs it. **Today's digest** and
**This week's digest** list each saved search's best deals now and its alerts from the day or week.

### Report a wrong price

Press **Report** on a row and pick what's wrong:

- you saw a different price;
- the price or the size is wrong;
- it's not in stock;
- something else.

You can add the price you saw, a note and a shelf or receipt photo. Reports are listed on the **Review**
screen:

- **A price you saw** counts right away: it's used as that item's price for 14 days, or until the
  store's menu price changes. **Reject** it if it was a mistake.
- **Other reports** wait for you. **Accept** hides that price while the store's menu still shows it.
- **Reopen** undoes a decision.

### Keep menus up to date (Data screen)

- **Getting started** shows until menus are loaded.
- **Areas kept up to date** lists each area with how often it refreshes, when it last did, and when it will
  next. **Refresh now** refreshes one right away (one refresh runs at a time). The checkbox turns its
  schedule off, and **Remove** drops it.
- **Add an area** takes a Weedmaps box (`minLat,minLon,maxLat,maxLon`) or Leafly towns. Usually it's
  easier to search a place and press **Load stores and menus here** on the Search screen.
- **Refresh runs** lists every refresh with how many stores worked. **Report** shows its log and any
  failures. *Kept last menu* means the source didn't answer, so the store's previous menu was kept.

### Settings

- **Which price counts:** best (sale price, minus your discounts and deals you qualify for), the menu
  price, or the regular price ignoring sales.
- **Deals I qualify for:** veterans and military, seniors, first-time patients, industry workers,
  students, medical card holders. Store deals for these groups come off the price when ranking.
- **My discounts:** a patient-card, loyalty or employee discount, at one store, for one brand, or
  everywhere.
- **Tax rates:** state, county, city and cannabis taxes used for **After tax**. Oklahoma's state sales
  tax and 7% medical excise are filled in.
- **Menu refresh:** turn the daily refresh off, or spread each refresh's stores over more minutes.

Price choices and discounts are kept on each device. Tax rates and the refresh schedule are kept in that
device's database.

### When you travel

1. On the Search screen, find where you are (**Use my location**) or where you're going.
2. Set **Stay inside state** to that state.
3. Press **Search**. If no stores are loaded there yet, press **Load stores and menus here**, wait, and
   search again.
4. Use **Drive minutes** or **Nearest stores** to keep it close, and **Plan trip** to see when to leave.

The phone app does all of this over mobile data. The Windows app's drive times only cover the state its
road map is for. Change it with **potHole → Road map for drive times**.

### Troubleshooting

- **"No stores are loaded in this area yet."** Press **Load stores and menus here**, or add the area on
  the Data screen.
- **"A refresh is already running."** Only one refresh runs at a time. Wait for it, and watch it on the
  Data screen.
- **No drive times, or "Can't reach the routing server".**
  - Phone: needs an internet connection. Try again in a minute; the public server limits how often it
    answers.
  - Windows app: the road map may still be building (about 10 minutes after the first start), or the
    place is outside the state its map is for.
- **A store's menu is old.**
  - Check the store's row on the Data screen's **Report**.
  - *Kept last menu* means the source didn't answer.
  - Some stores aren't on Weedmaps at all; HANDOFF.md lists the ones near Miami, OK.
- **The phone app restarts after being in the background.** Android closes apps that use a lot of memory
  while they're out of sight, and potHole's database is large. It comes back to your last search. A
  refresh that was running is marked failed and runs again a few minutes after you reopen the app.
- **The Windows app won't start.** Docker Desktop must be installed. **Logs** on the loading screen opens
  the log folder.

## From source

Needs Node 22+ and Docker Desktop.

```powershell
copy .env.example .env
docker compose up -d          # Postgres + PostGIS on 5432, Valhalla routing on 8002
npm install
npm run migrate               # brings an existing database up to date (safe to run any time)
npm run load-states           # state outlines, run once
npm run ingest -- weedmaps --bbox 36.0,-96.6,37.1,-94.4
npm run ingest -- leafly --state oklahoma --towns miami,grove,vinita,nowata,bartlesville
npm run ingest -- dutchie --bbox 36.0,-96.6,37.1,-94.4    # Dutchie stores, specials, menus (needs curl)
npm run ingest -- jane --bbox 36.7738,-93.8364,37.6442,-92.7482   # Jane stores, specials, menus (needs curl)
npm run ingest -- websites --bbox 36.0,-96.6,37.1,-94.4   # what store websites run on; Dutchie-run menus
npm run ingest -- omma --state oklahoma   # checks the license numbers potHole has in OMMA Verify
# A whole state (any state): its bounding box, kept to the state's outline with --in-state.
npm run ingest -- weedmaps --bbox 41.6961,-90.4181,48.2388,-82.4135 --in-state MI
npm run ingest -- dutchie --bbox 35.9957,-95.7747,40.6136,-89.0988 --in-state MO
npm run ingest -- leafly --state new-mexico --in-state NM   # Leafly's state page lists every store; no towns needed
npm run ingest -- registry --in-state MO   # the state's own license list (MO, MI, OK so far)
npm run dev                   # http://127.0.0.1:3000 (this machine only; other devices use npm run lan)
npm run lan                   # optional: lets a phone's browser reach this server (prints its address and key)
```

The first time the `valhalla` container starts, it builds its road map from the `.osm.pbf` files in
`valhalla/custom_files` (Oklahoma's, `oklahoma-latest.osm.pbf`, to start), which takes a few minutes for one state.
To add states, download each state's `.osm.pbf` from https://download.geofabrik.de/north-america/us.html into the
same folder, next to the ones already there (it builds from all of them, so trips can cross state lines), delete
`valhalla/custom_files/valhalla_tiles.tar` so the map is built again, and run `docker compose restart valhalla`. For
the whole country use `us-latest.osm.pbf` alone (about 12 GB, and 4 to 5 hours and 8 GB of memory to build; minime's
build is described in HANDOFF.md, "Valhalla on minime"). `docker compose logs -f valhalla` shows the build. A state
missing from the local map falls back to the public routing server (`VALHALLA_FALLBACK_URL`).

`--bbox` is `minLat,minLon,maxLat,maxLon`. Other ingest options:

- `--area file.geojson` keeps only stores inside that file's polygons.
- `--no-menus` loads stores without menus.
- `--cache-hours 6` reuses source responses fetched in the last 6 hours.
- `--no-schedule` leaves the area out of the daily refresh.

Every area you ingest is refreshed daily while the server runs. Set `POTHOLE_SCHEDULER=off` to turn that
off.

Other commands:

| Command | What it does |
|---|---|
| `npm run eval-matching` | Store matching against the hand-checked test list (precision and recall; `-- --sweep` tries other thresholds) |
| `npm run rekey` | Recomputes product keys after changing how they're made, without fetching menus again |
| `npm run explain-search -- '<search json>' [--plan]` | Times a search step by step, optionally with the database's query plan |
| `npm run icons` | Redraws the app icons |
| `npm run build:desktop` | Builds the Windows installer into `release/` (`-- --no-pack` stages it; `npm run desktop` then runs it unpacked) |
| `cd mobile && npm install && npm run apk` | Builds the signed Android APK into `release/` (needs JDK 21 and the Android SDK, platform 36) |
| `cd mobile && npx vite` | Runs the phone app in a browser for development, with its own database. `window.potholeApi(path, init)` calls its API from devtools |

The APK build makes a signing key the first time (`mobile/pothole-release.jks`, password in
`mobile/keystore.properties`). Both are kept out of git. Back them up: Android only installs an update
signed with the same key.

**Scripts and agents** can call `GET /api/v1/search?lat=36.87&lon=-94.88&miles=15&q=...` on the Windows app
or a source server. It takes `fields=` and `format=json|jsonl|csv`, and returns errors as JSON with a code.
The file's comments list every parameter.

## On minime (home server)

`deploy/minime/` runs potHole's server and database in Docker on a Linux machine. Only the gateway port
(8380) is reachable. With `POTHOLE_OPEN=1` (minime) anyone can use it without the access key, except for the
owner's changes; without it, every request needs the key. `deploy/minime/valhalla-compose.yml` is minime's
own routing server; the public one is the backup.

```bash
docker build -f deploy/bun/Dockerfile -t pothole-server .         # from the project folder (or deploy/minime/deploy.sh)
cd deploy/minime && cp .env.example .env                           # fill in the two secrets
docker compose up -d
```

The server there is Bun (`deploy/bun/server.ts`), not Next: it answers the same `src/app/api` routes and serves
the web page built with `cd mobile && npm run build:web`. `npm run dev` (Next) is still the way to work on it.

On minime it's `https://pothole.minijoe.dev` through Caddy. The owner opens it once with `?key=<access key>`
to be remembered for the owner-only changes.

## Layout

- `db/schema.sql`: the tables.
  - It runs automatically the first time the database container starts.
  - `npm run migrate` and the Windows app run it on every start.
  - The phone app runs it when it changes.
- `src/ingest/`:
  - one adapter per source;
  - `save.ts`: store matching, menus, price history, snapshots, events and price flags;
  - `run.ts`: one ingest run and its report;
  - `http.ts`: polite fetching; `http-cache.ts`: the response cache.
  - `websites.ts`: what a store's own website runs on, and reading Dutchie storefront products from it.
  - Dutchie requests go through curl (`curlFetch` in `src/lib/net.ts`): Dutchie answers curl and refuses
    Node's fetch. curl comes with Windows 10 and later and with Linux.
- `src/lib/`:
  - `normalize.ts`: sizes, price per gram, price per 100 mg THC, address matching;
  - `products.ts`: product keys, name splitting, multipacks;
  - `deals.ts`: deal types;
  - `net.ts`: requests to other sites.
- `src/server/search.ts`: the search (area, stores, prices, typical prices, deal scores, facets). Next to it
  are `alerts.ts`, `scheduler.ts` and `setup.ts`.
- `src/app/api/`: the API routes. `src/proxy.ts` keeps other websites from changing data.
- `src/lib/trip.ts`: store-set and route-order logic. `src/lib/hours.ts`: store hours and time zones.
  `src/lib/valhalla.ts`: drive times, drive-time areas and routes.
- `src/components/`: the screens, shared by the web page, the Windows app and the Android app.
- `src/lan/proxy.ts`: the gateway a phone's browser connects through (it checks the access key).
- `desktop/app/`: the Windows app (Electron).
- `mobile/`: the Android app (Capacitor).
  - `mobile/src/server/` holds the phone's stand-ins for the server pieces: the database (PGlite, which is
    PostgreSQL with PostGIS compiled to WebAssembly, running in a worker), the API router, and requests
    through Android's HTTP client.
  - `mobile/vite.config.ts` swaps them in.

## Test data

`testdata/out/` holds the hand-checked test lists for the Miami, OK tests: stores, every menu price,
concentrates at 1/7/14/28 g, and the two test areas. `testdata/raw/` is the raw source responses
they were built from, and the Python scripts next to them rebuild the lists. `npm run eval-matching` checks
store matching against `testdata/out/stores.csv`.
