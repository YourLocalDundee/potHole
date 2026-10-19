# Next session: brief for planning (Claude cowork) and then building (Claude Code)

Written 2026-10-17 at the end of a long Claude Code session, so the next one can start with fresh context. Cowork:
turn the "To plan" items into a plan (questions for Joseph first, then steps), and leave the result in this file
or a new `PLAN-*.md` it points to. Claude Code: read this, `HANDOFF.md` (rules, minime, sources), `ROADMAP.md`
and `FEATURES.md` ("To do" is open; "Done" is built, don't rebuild).

## Where things stand (2026-10-17)

- **potHole runs on minime** at `https://pothole.minijoe.dev`, open to anyone with the app (no key, no
  Headscale; Joseph). Server: Bun (`deploy/bun/`), Postgres, minime's own whole-US Valhalla (public server as the
  backup), Caddy in front. Deploy with `bash deploy/minime/deploy.sh` (builds on minime; the PC needs no Docker).
  Owner-only changes need the access key (`POTHOLE_ACCESS_KEY` in `~/docker/pothole/.env`); see `OWNER_ONLY` in
  `src/lan/proxy.ts`.
- **Refreshes every 12 hours**, one area at a time: Dutchie, Weedmaps and Jane for northeast Oklahoma, Leafly for 5
  towns, and (queued by Joseph on 2026-10-17 from "Load stores and menus here") Dutchie and Weedmaps for a box
  around all of Colorado, loaded 2026-10-17 evening. Colorado's two areas were set to weekly the same night (Joseph:
three 12-hour states, Oklahoma, Missouri and Michigan; `PLAN-SCALE.md` step 1c).
- **Backups:** after each full refresh round on minime (14 kept, media drive), copied to the PC desktop
  ("potHole backups", 14 kept) by a Windows task every 30 minutes.
- **Apps:** the website installs as an app from Chrome or Edge; Android app 0.3.3 (`release/`, also
  `https://pothole.minijoe.dev/downloads/potHole.apk`) uses minime and falls back to its own data. Each phone or
  browser has a private profile (saved searches, alerts and the cart follow it; Settings > Your profile).
- Built on 2026-10-17 (all in FEATURES.md "Done"): Dutchie, Jane, store-website reading, the trip cart with checklist
  and re-plan, Products folds, state borders, the street camera layer, deal-day and size fixes, load queue and
  progress, the Node-to-Bun move.

## To plan: Joseph's requests from the evening of 2026-10-17

**Step 2 started 2026-10-17 (Joseph's yes):** whole-state areas for Oklahoma, Missouri and Michigan on Dutchie, Weedmaps and
Jane (refresh areas 9 to 17, state box plus `inState`, every 12 hours). A store another area got earlier in the same
cycle is skipped (`store_sources.got_at`; Joseph: "it was already got within the existing cycle but obviously refresh it
come the next cycle"), so the old northeast Oklahoma areas stay. State registries researched: `PLAN-REGISTRIES.md`.

**Step 1 (scale work) is built and live (2026-10-17); step 2 (the whole US) is next. Planned in `PLAN-SCALE.md`** (Joseph's answers, the build order with scale work first, and the
questions still open for him). The items below are the brief it was written from.

### 1. Sizes that fit the product type, per state

Joseph: "when I click on concentrates I like the limits for concentrate to show up under my sizes. Per state".
Today the Size fold always offers 0.5, 1, 2, 3.5, 7, 14 and 28 g, whatever type is ticked. Two readings; ask Joseph
which (maybe both):
- **Sizes that exist:** the Size chips come from what the menus in the area or state actually sell for the ticked
  type (a size facet, like the counts the type chips already show), e.g. concentrates 0.5/1/2/3.5 g, edibles by
  mg.
- **The state's purchase limits:** each state's legal limit per type (e.g. how much flower and concentrate a
  medical or recreational buyer may buy at once) shown under Size, sizes above it hidden or marked, and the cart
  warning when a trip goes over. Needs a table of limits per state and license type, kept current (sources and
  how to keep it current are part of the plan; `src/lib/programs.ts` already holds some state program data).

### 2. Every store in the US, from every source, kept fresh

Joseph: "pulling all the stores from all of the indexes and populating the whole US ... Keep them all going".
Facts for the plan:
- **Weedmaps** lists 7,709 dispensaries in the lower 48 (one count query, 2026-10-17). A Weedmaps pass ran about 11
  s per store with menus (northeast Oklahoma: 136 stores in about 25 min), so the whole US is about a day per pass.
- **Dutchie** goes 4 s per request (faster drew Cloudflare challenges) and about 17 requests per store menu, so
  about a minute per store; thousands of stores mean days per pass. One Dutchie store search covers a radius;
  large boxes should be split into tiles (not checked whether a big radius caps the results).
- **Jane** is one search per area plus a menu per store; few stores outside a few states.
- **Leafly** works by town (`--towns`), so a whole state needs a town list (census places, or Leafly's own city
  index).
- **One refresh at a time** (an advisory lock), so a 12-hour schedule can't cover the country. Ideas: tiers (the
  states Joseph travels in every 12 hours, the rest weekly), one lock per source so sources run side by side, a
  request budget per source per hour, back-off when a site starts refusing.
- **Storage:** the database is 220 MB for 229 stores; the whole US is roughly 8 to 10 GB. `menu_snapshots` keeps a
  full menu per store per day (about 350 KB), which at 10,000 stores is about 3.5 GB a day: snapshot pruning
  (FEATURES.md bug) has to come first. minime has 361 GB free on `/`.
- **Being polite and not getting blocked** matters more at this size: one IP (minime's) for everything; if
  Weedmaps or Dutchie block it, the household loses its current areas too.
- The map, search and routing already work anywhere in the US (Valhalla covers the whole country).

### 3. Random accuracy checks

Joseph: "test random stores or random towns at random from manual pulls to what our app is pulling up". Plan a
checker: pick random stores (and towns), fetch the source's own menu page or API for them fresh, compare with what
potHole has (items, sizes, prices, sale prices, stock), and record the result: a table of checks, a score per
source, mismatches listed on the Data or Review screen. Decide how often, how many, and what counts as a mismatch
(a menu changed since the last refresh isn't a potHole bug).

### 4. Show what a refresh is doing

Joseph, on "Load stores and menus here" in Colorado: "it says a refresh is already running but nothing is popping
up ... give some indication that it is populating to let me know if it is done or not done". Done on 2026-10-17: the
load is queued instead of failing, and the search screen shows "Loading: Weedmaps, 125 of 136 stores · 2 of your
areas still to load" until it's finished. Still to plan:
- the queue on the Data screen with an estimate of time left;
- the loading area drawn on the map;
- a notice (and an alert) when it's done;
- what a stranger sees if many people queue areas at once (now that it's open to anyone).

### 5. Build it to scale

Joseph: "I want to build it scalable ... I have to build it to the scalable for lots of people". potHole stays on
minime for now ("a couple of dozen people at best"), but thousands of users (30,000 was the number discussed) should
only need a move to a hosted server later, not a rebuild (HANDOFF.md, "Joseph's decision on scale"). Measured
2026-10-17: a 500-row search is 704 KB (55 KB compressed) and took about 0.64 s on minime; the APK is 27.6 MB. What
would get in the way:
- **Refreshes run inside the web server** (the scheduler and backups start in `deploy/bun/start.ts`, in the same process). Two copies of the server
  would both fetch menus. Plan a separate worker for refreshes and backups, so the search server can run as several
  copies.
- **One refresh at a time** (the advisory lock). Same as item 2: one lock per source, or a queue.
- **Search speed.** 0.64 s each would keep about 3 of minime's 4 cores busy at 5 searches a second. Look at caching
  popular searches and at the query plan and indexes.
- **No request limit.** The gateway (`src/lan/proxy.ts`) is open to anyone and has no rate limit, so one runaway phone
  or script could keep minime busy. Plan a limit per profile and per IP.
- **The APK is served by minime** (`/downloads/potHole.apk`). 30,000 downloads would be about 828 GB of upload. It can
  move to the Play Store or GitHub later with no code changes.

## Still open from before (FEATURES.md, ROADMAP.md)

- Bugs: shake and ground flower in searches (the flower kind filter covers it), "no shake" search, deal type
  filter too broad, trip planner speed (old `/api/trip` only), menu snapshots never pruned.
- Filters: column-header sorting, flower kind chips (Buds, Smalls, Ground, Infused, shake), store tier chips
  (Exotic, Premium, Top shelf ...).
- Camera layer: cameras along a planned trip route.
- Phone backup: downloaded areas (menus and road tiles), tests against both databases, routing on the phone with
  no internet (`valhalla-mobile`, PLAN-NO-NODE.md "Routing plan").
- Saved searches, alerts and reports are per profile, but price reports from strangers can still affect what
  everyone sees once accepted (accepting is owner-only).

## Waiting on Joseph

Updated 2026-10-19. Everything Joseph asked for is built; these wait on him.
- Try the app (0.4.6) on a real phone, including Jane and Dutchie from the phone itself. Joseph: wait.
- A "minime is down" alert that runs somewhere else (for example healthchecks.io, a free account). Joseph: wait.
- Hardware: the BIOS is set to power on after an outage (2026-10-19); the pull-the-plug test isn't confirmed. A UPS
  and a smart plug: not now (cost).
- Whether the backup copies syncing to OneDrive (the desktop is in OneDrive) is fine.
- Answered: suspected cameras (yes, built), owner tools (none in the app), price reports from strangers (not yet),
  product merging (shelved).

## How to work (from HANDOFF.md, short)

- Do only what Joseph asks; run anything extra by him; ask short questions when unsure. Only list rules he
  actually said.
- A cowork session may edit files at the same time; if a file changed unexpectedly, keep a copy and ask.
- Test on minime before switching anything live; `deploy/minime/deploy.sh` waits up to 15 minutes for a running
  refresh.
- Rebuild the Android app (`cd mobile && npm run apk`, bump the version in `android/app/build.gradle` and
  `package.json`) after screen changes; the APK also becomes the website's download on the next deploy.
