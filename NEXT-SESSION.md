# Next session: where things stand

Updated 2026-10-20. Everything Joseph has asked for is built, checked on minime and pushed. Read this first, then
`HANDOFF.md` (his rules, minime, what's known about the sources) and `FEATURES.md` (the top says what's open; "Done" is
built, don't rebuild it). The 2026-10-17 planning brief this file used to hold became `PLAN-SCALE.md`, all built.

## Running

- **Whole-US refresh** started 2026-10-20 (212 areas; the Data screen shows how many are left). It runs after the three
  core states' due refreshes; Dutchie makes it take a few days.

- **potHole on minime** at `https://pothole.minijoe.dev`, open to anyone with the app (no key, no accounts).
  - Bun server (`deploy/bun/`) in two containers: `pothole-server-1` (web) and `pothole-worker-1` (refreshes, backups,
    checks).
  - Postgres 18.6 with PostGIS 3.6.4, minime's own whole-US Valhalla (the public FOSSGIS server as backup), Caddy in
    front.
  - Deploy: `bash deploy/minime/deploy.sh`, or `--web` for the server alone. It builds on minime, and waits up to 15
    minutes for running refreshes before it restarts the worker.
  - Changes that affect everyone need the access key (`OWNER_ONLY` in `src/lan/proxy.ts`). The app has no owner
    screens.
- **Sources, everywhere in the US:** Dutchie, Weedmaps, Jane and Leafly; store websites (Sweed, Shopify, Dutchie
  storefronts); and 8 states' own license lists (MO, MI, OK, NY, CT, MA, WA, CA).
  - On 2026-10-19: 12,761 stores and 5.3 million menu items.
  - Store listings by source: Leafly 9,352, Weedmaps 6,819, the license lists 4,569, Dutchie 2,100, Jane 1,089, store
    websites 45.
- **Refreshes:**
  - Oklahoma, Missouri and Michigan every 12 hours (24 when a pass runs longer). Other states weekly while someone
    searches them, every two weeks otherwise.
  - A store already got this cycle is skipped.
  - A site that pushes back is asked more slowly, then rests for an hour if it keeps refusing. A failing area waits
    longer each time, up to 6 hours.
- **Background jobs in the worker:**
  - **Backups** every 24 hours: running refreshes finish first, and new ones wait. 7 are kept on minime's media
    drive. The PC copies the newest to `D:\Backups\potHole` every 6 hours (Windows task "potHole backup copy",
    headless). 7 kept there too.
  - **Checks:** random accuracy checks and the price trend, daily.
  - **Weekly loads:** Flock Finder's suspected cameras and WeedBuddy's medians.
  - The Reports screen's numbers are rebuilt every 6 hours.
- **Apps:** the website installs from Chrome or Edge. **Android app 0.4.9** is in `release/` and at `/downloads/potHole.apk`.
  - It uses minime and falls back to its own database.
  - It can keep areas offline: menus and drive times.
  - Each phone or browser has a private profile, so saved searches, alerts, the cart and trips follow it.
- **The APK signing key** is `mobile/pothole-release.jks` with `mobile/keystore.properties`. They aren't in git; a
  copy is on minime's SECRETS thumb drive in `minime-secrets/pothole/`.
- **minime's hardware:** a Trycoo mini PC; the board reports PELADN WI-6, with AMI BIOS 100D_T. It's set to power on
  after an outage, and runs kernel 7.0.0-38.

## Waiting on Joseph (his calls)

Things only he can do:
- Install app 0.4.9 on his phone (Settings > Get the app, or `/downloads/potHole.apk`).
- Try it there: a freehand area then moving the map, a statewide search, and searching with "Pretend minime is down"
  (Dutchie and Jane fetched from the phone itself). He said wait on the phone test.
- Pull minime's power cord and plug it back in, to confirm the BIOS setting.

Decisions for him:
- Build fast searches over very large areas (a precomputed search table; FEATURES.md "Could be next")? Oklahoma-wide
  takes about 25 s today, and the whole US with no filters is too big to finish.
- A "minime is down" alert that runs somewhere other than minime (for example healthchecks.io). He said wait.
- A UPS and a smart plug for minime: not now (cost).

## Not wanted (don't build or re-ask)

- CannMenus (needs a paid key).
- Owner tools in the app; price reports from strangers.
- Product merging ("buggy"); a trip budget.
- Weedmaps delivery-only services; routing that keeps trips inside the state.
- Telegram; Share and CSV in the phone app.

## Small and not built

- At most 3 waiting refresh areas per profile (`PLAN-SCALE.md` 1e): refresh areas don't record a profile.

## How to work (from HANDOFF.md, short)

- **Joseph's rules:**
  - Do all of what Joseph asks, and only that; don't re-ask what he has answered.
  - Four sources everywhere: Dutchie, Weedmaps, Jane and Leafly.
  - No attribution lines in commits.
- **Cowork sessions:** one may edit files at the same time; if a file changed unexpectedly, keep a copy and ask.
- **Testing:** test on minime before switching anything live. The access key is read from `~/docker/pothole/.env`
  inside a shell and never printed.
- **The Android app:** rebuild it after screen changes (`cd mobile && npm run apk`, after bumping the version in
  `android/app/build.gradle` and `package.json`). The APK becomes the website's download on the next deploy.
- **Python edits on Windows:** write files with `newline=''`, because the repo keeps Unix line endings.
