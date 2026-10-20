# Planning brief: potHole without an always-on Node server on the desktop

Written 2026-10-17 for a planning session (Claude cowork). Since decided and built: potHole runs on minime on Bun, and
the phone's backup mode is done (see "Phone backup"). The rest is the original brief. Joseph asked:
"can we find a way to plan how to get this running without node since its cpu hungry running always on
desktop?" The plan should answer that and go back to Joseph for a decision before anything is built.

Read first: `HANDOFF.md` (Joseph's rules, "Hosting on minime", "Phone app", the minime client results),
`ROADMAP.md` step 4, `FEATURES.md`.

## Status (2026-10-17)

- [x] Server moved to minime as it is, on Node (`~/docker/pothole`; HANDOFF.md "Server on minime").
- [x] Public at `https://pothole.minijoe.dev`, open to anyone with the app; only the owner's changes need the key.
- [x] The desktop is the website installed as an app (manifest); Electron, the Windows app and Docker Desktop are
      off Joseph's PC. The PC's CPU drain was a leftover Vite dev server (47 CPU hours), now stopped.
- [x] Refreshes every 12 hours, on minime.
- [x] Routing: minime's own whole-US Valhalla, with the public server as the backup.
- [x] Phone backup items 1, 2 and 8 (switching, database only when needed, pretend switch).
- [x] One profile per phone or browser, so household members' saved searches stay apart.
- [x] Switch the server from Node to Bun (2026-10-17; `deploy/bun/`, HANDOFF.md "Server on minime").
- [x] Phone backup item 6, cart sync (2026-10-17): the cart lives on the device and on minime under the
      profile; the newest change wins.
- [x] Phone backup items 3, 4 and 7 (2026-10-19, Joseph: "I can build these now: 1 and 2"):
  - **Downloaded areas:** "Keep this area offline" after a search (up to 100 stores). minime's `/api/offline/export`
    packs the area's stores, menus, prices, deals and tax rates, plus drive times from every store, and from points
    about 3 miles apart, to every store (its own Valhalla). The phone's `/api/offline/import` loads it; Settings >
    Offline areas has Update, Check against minime and Remove.
  - **Tests on both databases:** "Check against minime" runs the same search on minime and on the phone's copy
    (`/api/offline/search`).
  - **Routes with no internet:** `src/server/offline-routing.ts`. When no routing server answers, the phone's drive
    times, trips and drive-time areas use the stored times (straight lines on the map; the maps app navigates).
  - **Tested 2026-10-19:**
    - Miami, OK area: 11 stores, 7,626 items, 10 MB; exported in 0.6 s, imported into the phone build's PGlite in 3 s.
    - The same search gave all 200 of minime's cheapest prices and the same 7,904 offers.
    - With the browser's network cut, all 11 stores got drive minutes from the stored times.

## What the Windows app ran (before 2026-10-17)

All of this runs while the app is open, and the scheduler keeps refreshing menus in the background:

| Part | What it is | Always on? |
|---|---|---|
| Electron window | Chromium showing the screens (MapLibre map, WebGL) | while open |
| potHole server | Next.js standalone `server.js`, Node, started with `utilityProcess.fork` in `desktop/app/main.cjs` | while open |
| Scheduler | inside the server (`src/server/scheduler.ts`): checks every 5 min for an area that's due, runs its ingest | while open |
| Ingest runs | inside the server: fetches, JSON parsing, normalizing, saving, then `flagPrices` and `ANALYZE` | during refreshes |
| Postgres + PostGIS | Docker container (`pothole-app` project) | until Docker stops (the "stop services on quit" setting) |
| Valhalla routing | Docker container, Oklahoma map | same as Postgres |
| Docker Desktop | WSL2 virtual machine that holds the containers | whole time Docker runs |
| LAN proxy | `desktop/app/lan-proxy.cjs`, for a phone's browser | while open, if on |

Timers in the screens: the Data screen polls `/api/refresh` every 5 s while it's open; the app checks saved-search
alerts every 2 min (`src/components/App.tsx`).

**Not measured yet: which of these uses the CPU.** Joseph sees potHole as CPU hungry. It could be Node, but
it could also be Docker Desktop's VM, Valhalla, Chromium drawing the map, or a refresh that happens to be
running. Measure before choosing (see "First step").

## Constraints from Joseph (don't plan around these)

- The state lock matters; he travels and must buy in-state.
- "Phone does it all": the Android app works without the Windows app, on mobile data too. It already runs with
  no Node: the same screens and server code are bundled with Vite, with PGlite (Postgres in WebAssembly)
  for the database and Android's own HTTP client (`mobile/vite.config.ts`, `mobile/src/server/`).
- Hosting on minime: Joseph said yes, if it's fast (speed test in HANDOFF.md: 66 Mbps up). Worry to design for:
  if minime goes down while he's away, Headscale goes down with it.
- Menus come first from Dutchie, then Weedmaps, then the store's website, then Leafly (`MENU_PRIORITY`).
- Do only what he asks; plans go to him before building.

## What a non-Node fetcher has to do

Requests go out with potHole's User-Agent (`potHole/0.1 (personal price comparison)`) and a pause between them.
Which client gets an answer differs by machine (HANDOFF.md, "Node's fetch and Cloudflare" and "Step 2 retry
from minime"):

| Source | PC (Windows) | minime (Linux) |
|---|---|---|
| Weedmaps API | Node fetch works | not tried with each client; worked from datacenters before |
| Leafly JSON API | Node fetch works | not tried with each client |
| Dutchie GraphQL | curl works, Node fetch 403 | Perl (LWP, HTTP::Tiny) works; curl, wget, Python 403 |
| Jane search | curl and Python work, Node fetch 403 | curl, wget, Python and Perl all work |
| OMMA Verify | Node fetch works | not tried |

So a fetcher that tries more than one client, and reports which one answered, holds up best.

## Options to weigh (not a full list)

1. **Run the server on minime, make the desktop a viewer.** Node, Postgres and the scheduler move to minime
   (Intel N100, Docker). The desktop runs only a browser tab or a light window, so nothing runs in the background on
   the PC. Already ROADMAP step 4 (its three bug fixes come first). Still Node, just not on the desktop. Dutchie
   needs Perl (or another client that works) on minime instead of curl.
2. **Desktop like the phone: no Node, no Docker.** Wrap the phone build (screens + PGlite + the bundled server
   code) in a light desktop shell that uses the system's web view and an HTTP client that isn't held back by the
   browser's cross-site rules (for example Tauri with its HTTP plugin, which would replace Electron).
   Routing from the public Valhalla server, as on the phone. Costs to check: PGlite used about 700 MB of
   WebView memory on the emulator; refreshes still use CPU while they run.
3. **Fetch with scripts on a timer, serve reads only.** Refreshes become one-shot jobs (Perl or Python on
   minime, or the existing `npm run ingest` started by Task Scheduler or cron), and exit when done. The app only reads
   the database. Node then runs only during a refresh, or never if the fetchers are rewritten. A rewrite means
   the normalizing code (`src/ingest/*.ts`, `src/lib/normalize.ts`, `products.ts`, `deals.ts`) exists twice, or
   moves to the new language.
4. **Keep Node but make it idle.** Find what's busy and fix that: stop the scheduler when the window is hidden,
   stop Docker on quit by default, slow or pause the Data screen polling, run refreshes on a timer outside the
   app. The smallest change, if Node turns out to be the problem at all.
5. **Rewrite the server in a lighter runtime** (Go, Rust, Python). The most work: about 22 API routes, the search
   SQL (most of it is in Postgres already), ingest, trip planning. Only worth it if 1 to 4 don't do it.

These can combine, e.g. 1 + 3 (minime runs a fetch timer and a small server; the desktop is a viewer and the phone
keeps its standalone mode as the fallback).

## First step for the plan

Measure on Joseph's PC, with the Windows app open and idle, then during a refresh: CPU and memory of each
process (`Get-Process` sampled over a few minutes, or Task Manager's Details tab). Look at Electron's own
processes (GPU, renderer, utility = the server), `vmmemWSL`/`vmmem` (Docker's VM), and the Docker
containers (`docker stats`). The numbers decide between option 4 (one busy part) and the bigger moves.

## Questions to put to Joseph

- Is "without Node" about the desktop's CPU, or does he want no Node anywhere (minime included)?
- Is it fine for the desktop to need minime (through Headscale) to see fresh menus, with the phone as the fallback?
- Should refreshes run only on a timer (for example overnight) instead of while the app is open?

## Proposed plan (cowork, 2026-10-17; waiting on Joseph's answers below)

1. **Measure first (about 10 minutes, Joseph's PC).** With the Windows app open and idle, then during a
   refresh, run in PowerShell:
   `Get-Counter '\Process(*)\% Processor Time' -SampleInterval 5 -MaxSamples 24 | % { $_.CounterSamples | sort CookedValue -Desc | select -First 8 InstanceName, @{n='CPU%';e={[math]::Round($_.CookedValue/$env:NUMBER_OF_PROCESSORS,1)}} }`
   and `docker stats --no-stream`. Write the top processes into HANDOFF.md. This decides whether step 2 alone
   is enough.
2. **Quick wins on the desktop now (option 4), whatever the numbers say.** Scheduler off by default in the Windows
   app (refreshes run on a timer instead, see 3). Data screen polling only while that screen is visible. Alerts
   check only after a refresh, not every 2 minutes. "Stop Docker services when quitting" stays on.
3. **Move the always-on work to minime (options 1 + 3; ROADMAP step 4).** minime runs Postgres + PostGIS and the
   potHole server in Docker Compose, with `POTHOLE_SCHEDULER=off`. Refreshes run as one-shot jobs from a
   systemd timer (or cron) calling the ingest for each refresh area, so they use CPU only while they run.
   Routing from the public Valhalla server, so no Valhalla container. Nightly `pg_dump`, kept off minime too.
4. **Desktop becomes a viewer.** A browser tab (or the Windows app as a plain window) pointed at minime through
   Headscale. No Docker, no server, no Postgres on the PC. If minime is down, the desktop says so instead of
   showing stale data.
5. **Phone keeps its standalone mode as the fallback** and talks to minime when it can reach it (ROADMAP step 5).
6. **Not now:** option 2 (Tauri + PGlite on the desktop: about 700 MB of memory and refreshes still on the PC) and
   option 5 (rewrite in another language: most of the work, and Node on minime doesn't cost the desktop anything).

### Questions for Joseph

- Is "without Node" about the desktop's CPU only, or no Node anywhere (minime included)? The plan above keeps
  Node on minime.
- Is it OK for the desktop to need minime (through Headscale) for fresh menus, with the phone as the fallback?
- Refresh times: overnight only, or every few hours?

## Joseph's answers (2026-10-17)

- **No Node anywhere.** Joseph: if it stays as efficient and works like it does now, get rid of Node for the most
  efficient method. So the target is:
  - Server on minime runs on **Bun** (not Node, not Go). Changed 2026-10-17 after checking the phone app:
    the phone already runs the same API routes, search and ingest without Node (`mobile/src/server/router.ts`
    hands each call to the matching `src/app/api/**/route.ts`). A Go rewrite would split minime and the phone's
    backup into two codebases that drift apart. Bun's server takes a `Request` and returns a `Response`, the same
    shape the route files already use, so minime's server is a small Bun wrapper around that router plus the
    Postgres `db.ts`. No Next server. It serves the pages and the API, and runs the timed refreshes.
  - Pages as a static build, the same kind the phone app already uses.
  - Electron dropped. The desktop opens minime in the browser, installable as an app window.
  - Dutchie keeps going through curl, called from Bun (`Bun.spawn`). Bun's own fetch may get blocked by
    Cloudflare the same way Node's fetch does.
  - Node stays only as the build tool for the pages. Nothing runs on Node day to day.
- **Order.** Move the server to minime first (as it is, on Node), which takes Docker Desktop and the polling off
  Joseph's PC right away. The switch to Bun comes after that.
- **Minime hosts everything.** The desktop and the phone both get everything from minime.
- **Refreshes every 12 hours.**
- **Phone standalone mode stays, only as the backup** for when minime is down. See "Phone backup" below.

## Phone backup (Joseph, 2026-10-17)

Built 2026-10-17 (app 0.2.0): items 1 (switching, with `/api/health`), 2 (the database opens only when needed) and
8 (the pretend switch). Built since: 6 (the cart, 2026-10-17; trips, 2026-10-18), and 3, 4 and 7 (downloaded areas,
tests on both databases, routes with no internet; 2026-10-19, app 0.4.5). Was not built yet: 3, 4, 6 (cart and trips
sync) and 7 (routes on the phone). Item 5: Jane answered curl and Dutchie answered Perl from minime; neither has
been tried from a real phone.

The phone calls minime normally. Its own mode (PGlite database, fetching menus itself) runs only when minime is
down. Make it a backup that can be counted on:

1. **Switching.** A quick health call to minime with a short timeout. After a couple of failures in a row, switch to
   the phone's own mode and show a banner ("minime is down, using the phone's own data from <time>"). Keep checking
   in the background and switch back when minime answers. Also treat minime as down if it answers but its last
   refresh is more than 24 hours old.
2. **Off until needed.** PGlite (about 700 MB of WebView memory, 6 to 9 s to start) loads only when the phone
   switches over.
3. **Downloaded areas, like Google Maps offline maps.** Joseph picks areas (or states) to keep on the phone. While
   minime is up, after each 12-hour refresh the phone downloads a compact copy of the latest menus for those areas.
   When minime goes down, the phone loads that copy and has prices right away, then refreshes on its own.
   Show each downloaded area's size and last update, with delete and update buttons.
4. **Same code on both.** Bun on minime and the phone run the same route, search and ingest code (see above). Run
   the tests against both PGlite and Postgres so a change that breaks one side is caught.
5. **Test fetching from the phone.** Dutchie and Jane have not been tried from a real phone yet (CapacitorHttp,
   Android's own HTTP client). If Cloudflare blocks them there, they'll be missing in backup mode.
6. **Cart and trips live on the phone too,** and sync to minime when it's back.
7. **Routes** use the routing plan below, so the phone can route in its downloaded areas with no internet.
8. **A "pretend minime is down" switch** in settings, to test the backup before a trip.

## Routing plan (Joseph, 2026-10-17)

potHole makes three Valhalla calls (`src/lib/valhalla.ts`): `/sources_to_targets` (drive times from a start to
many stores), `/isochrone` (the area reachable in N minutes, used by search) and `/route` (the trip route).

1. **Own Valhalla on minime.** Done 2026-10-17: the whole US, 4.5 hours to build, 7.6 GiB peak memory, 51 GB on
   disk (HANDOFF.md "Valhalla on minime"). Same calls, only `VALHALLA_URL` changes. No daily limit, no fair-use worry about a
   public server. Run Valhalla 3.9.1 in Docker (the same version as the PC). Do a test build from Geofabrik's
   whole-US extract and record disk, memory and build time in HANDOFF.md. If the whole US is too heavy for minime
   (14 GiB RAM, 10 free), build the states Joseph travels in. The PC's Oklahoma-only `valhalla/` folder is about
   950 MB. Clean minime first (`minime-clean.ps1`, results in HANDOFF.md "### minime cleanup").
2. **Routes on the phone with no internet, in its downloaded areas.** `valhalla-mobile`
   (github.com/Rallista/valhalla-mobile, MIT, Android on Maven Central as `io.github.rallista:valhalla-mobile`,
   0.6.1, updated 2026-10-07) runs Valhalla on the phone from downloaded tiles.
   - Each downloaded area (see "Phone backup" item 3) holds its menus and its road tiles together.
   - On the phone it supports `route` and `sources_to_targets`, but not `isochrone` or `optimized_route`. So in
     backup mode the drive-time filter uses `sources_to_targets` from the start to each store instead of the
     isochrone polygon.
   - It needs a small Capacitor plugin wrapping its Kotlin API.
   - It's built on Valhalla 3.6.3, so the phone's tiles must be built with that version (or confirm 3.9.1 tiles
     load in it).
3. **Public server last.** FOSSGIS `valhalla1.openstreetmap.de` stays as the last fallback.

Order the app tries: minime's Valhalla, then the phone's downloaded tiles, then the public server.

Checked and not better for this: OpenRouteService (free, quotas, matrix up to 3,500 elements per call) and
Stadia Maps (hosted Valhalla, free tier non-commercial only, matrix 625 elements on Standard). Live traffic only
comes from paid services (Google, HERE, TomTom); their prices weren't checked.
