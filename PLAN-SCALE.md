# Plan: build to scale, then the whole US, sizes, accuracy checks

Written 2026-10-17 from the "To plan" items in `NEXT-SESSION.md` and Joseph's answers that evening. All steps are built
(2026-10-17 to 19) except "3 areas waiting at once per profile" (step 1e). Steps are in
build order. Each step ends with how it's checked on minime before going live (`deploy/minime/deploy.sh`).

## Joseph's answers (2026-10-17)

- **Build first: the scale work** (item 5).
- **Sizes: the state's purchase limits only** (not a list built from what menus sell).
- **Freshest states, the whole state:** Oklahoma, Missouri and Michigan, every 12 hours, or every 24 hours if a pass
  takes longer than 12. Colorado was in this list at first; Joseph changed it to three states the same evening.
- **States someone uses: weekly**, plus a refresh when someone opens potHole there. **States nobody uses: every two
  weeks.**
- **Refresh on use:** "for people that are coming on they don't actually need to have theirs be refreshing ... when
  they're not on ... it needs to refresh when they actually get on it". Areas other people load don't need to be
  kept fresh while nobody uses them; they refresh when someone opens potHole there.
- Keep running on minime for now ("a couple of dozen people at best"), built so a move to a hosted server later is a
  move, not a rebuild (HANDOFF.md, "Joseph's decision on scale").

## Measured for this plan (2026-10-17)

- **Search:** a 500-row search near Miami, OK, 15 miles, took about 0.64 s on minime. The reply is 704 KB, or
  55 KB compressed by Caddy.
- **APK:** 27.6 MB.
- **Weedmaps stores in each state's bounding box** (one count request each). The boxes take in a little of the
  neighboring states.

  | State | Stores |
  |---|---|
  | Oklahoma | 540 |
  | Missouri | 210 |
  | Michigan | 701 |
  | Colorado | 475 |
  | **Total** | **about 1,900** |

- **Weedmaps time:** about 11 s per store with menus. Joseph's three states (Oklahoma, Missouri, Michigan) have about
  1,450 stores, so about 4.5 hours per pass. That fits in 12 hours.
- **Dutchie time:** about 1 minute per store (4 s per request, about 17 requests per menu). If half of those stores are
  on Dutchie, that's about 12 hours per pass, right at the limit. Step 2a measures the real count; over 12 hours means
  every 24 hours (Joseph's rule, 1c).

## Step 1: scale work

**Done and live on minime, 2026-10-17** (1a, 1b, 1c, 1d, 1e, 1f; 1g needs nothing now). Tested first on a copy of
the newest backup in a separate stack on minime, which was removed afterwards. Results:
- Jane, Leafly and Dutchie refreshed side by side. A Weedmaps area waited for the same place's Dutchie area.
- A server restart didn't touch a running refresh. A worker restart marked it cut off, and it ran again by itself.
- Tiers: Oklahoma at 12 h; Colorado at 14 days, then 7 days after one Denver search.
- An 8-day-old snapshot was pruned.
- Search: identical results to the old query on 5 searches (after adding a fixed tie order), 20 to 30% faster
  (Miami 15 mi: 0.51 to 0.40 s; Tulsa 25 mi grouped, 1,000 rows: 3.3 to 2.4 s). Short of the 0.2 s target. The
  prices query builds every matching row (9,215 near Miami) before ranking; worth another look once whole states
  are loaded. A cached repeat answers in 0.007 s on minime, 0.03 s through Caddy.
- Limits: 120 searches answered, then 429 "Too many searches"; the owner key and other profiles were unaffected.
  Not done: "3 areas waiting at once per profile" (refresh areas don't record a profile yet).

### 1a. Refreshes in their own process

Today `deploy/bun/start.ts` runs everything in one process: the schema, the web server, the gateway, the scheduler
and the backups. The scheduler can already be turned off (`POTHOLE_SCHEDULER=off`). Two things live only in the web
server's memory:
- **`schedulerState()`** says whether a refresh is running. `/api/refresh` reads it for the Data screen and for
  "queued".
- **"Refresh now" and "Load stores and menus here"** call `refreshArea()` inside the web process
  (`src/app/api/refresh/route.ts`).

Change:
- **`POTHOLE_ROLE`**: `web` (schema, server, gateway), `worker` (scheduler and backups), or `all`. `all` is today's
  behavior and the default, so nothing changes until compose says so.
- **Requests go through the database.** Add a `requested_at` column to `refresh_areas`, set by the web route. The
  worker picks requested areas first, claiming them with `FOR UPDATE SKIP LOCKED` so two workers never take the same
  area.
- **"Running" comes from the database:** `ingest_runs` with status `running` instead of `schedulerState()`. The Data
  screen and the "Loading: ..." line keep working with any number of web copies.
- **The phone app is unchanged.** Its router runs everything in one process (`all`), and `setSchedulerGate` stays.
- **minime runs two services from the same image:** `pothole-server` (`web`) and `pothole-worker` (`worker`). It's
  the same box, but a busy refresh can't slow a search's process, and later the web part can run as several copies.

Check on minime:
- a search answers while a refresh runs;
- "Load stores and menus here" queues, and the worker picks it up;
- the Data screen shows the running refresh;
- a backup still follows a full round;
- restarting the web service doesn't cut off a refresh.

### 1b. One refresh per source, side by side

Today one advisory lock (`LOCK_KEY` 4207 in `src/ingest/run.ts`) allows one refresh at a time, whatever the source.
- **One lock per source**, so a Weedmaps pass and a Dutchie pass can run at once. Same source, same lock: Dutchie is
  still one request at a time from minime's one IP.
- **The worker runs one area per source at a time.**
- **The flags and `ANALYZE` at the end of a run** take their own short lock, so two runs finishing together don't
  collide.
- **The backup rule stays:** no refresh running, none due, and one finished since the last backup.

Check: start a Weedmaps and a Dutchie refresh together. Both finish, and their run reports are right.

### 1c. Refresh on use (Joseph's rule)

Three tiers (Joseph, 2026-10-17):
- **Joseph's states: Oklahoma, Missouri and Michigan** ("those three states instead of four"), every 12 hours. If a
  pass takes longer than 12 hours, they go to every 24 hours instead ("if it takes longer than 12 hours ... we can do
  a refresh every 24 hours"). The worker sets this from the measured pass times, and the Data screen shows which
  interval applies. The owner key marks an area as Joseph's.
- **States someone uses: weekly.** Plus a refresh when someone opens or searches there and the menus are more than a
  week old ("When someone opens pothole that use that location is kind of need to refresh"). It's queued at the front,
  and the "Loading: ..." line shows it.
- **States nobody uses: every two weeks** ("the states that don't have any access in it like every two weeks").
  "Used" means a search or an app open inside the state in the last two weeks. Each area records `last_used_at` for
  this.

Colorado is now in the middle tier, used or not by its searches. Its two refresh areas on minime (ids 5 Dutchie and 6
Weedmaps, the Colorado box) were changed from 12 hours to weekly (168) on 2026-10-17, at Joseph's yes. Next runs:
2026-10-24.

Check:
- an unused test area waits two weeks;
- a search inside it queues it when its menus are over a week old;
- Joseph's areas switch to 24 hours when a pass ran over 12.

### 1d. Faster search

- **Find where the 0.64 s goes:** `EXPLAIN (ANALYZE, BUFFERS)` on the search query from `src/server/search.ts`, and
  timing for the SQL, the row building and the JSON.
- **Fix the slow part.** Likely candidates: an index for the area and price filters, and fewer columns per row.
  Target: under 0.2 s for the Miami test search.
- **Cache identical searches**, keyed by the request body and the newest finished `ingest_runs` id, so any refresh
  clears it. Held in memory per web process, capped by size. A cache hit doesn't touch the database.

Check: the Miami search before and after, cold and cached. The results must be identical.

### 1e. Request limits

The gateway (`src/lan/proxy.ts`) has no limit. Add one per profile (`x-pothole-profile`) and per IP. Behind Caddy,
the IP comes from Caddy's `X-Forwarded-For`, trusted only from Caddy's network. Joseph wanted more room for searches
("I could do tons of searches really quick"), so:
- **Searches:** 120 a minute per profile (2 a second, sustained) and 300 a minute per IP, since a household shares one
  IP. Calls with the owner key aren't limited. The cache (1d) makes repeated searches cheap anyway.
- **"Load stores and menus here" and other refresh requests:** 5 an hour per profile, 3 areas waiting at once per
  profile.
- **Everything else:** 300 a minute per IP.

Over the limit answers 429 with a plain message ("Too many searches. Try again in a minute."). The app shows it
instead of switching to its own data.

Check: a script that goes over each limit gets 429, and normal use never does.

### 1f. Snapshot pruning (needed before step 2)

`menu_snapshots` keeps a full menu per store per day (FEATURES.md bug). At about 1,900 stores that's about
650 MB a day. The phone already drops snapshots older than 7 days (`mobile/src/server/local.ts`).
- Do the same on the server: the worker prunes daily, keeping 7 days (Joseph, 2026-10-17: "Yes keep things 7 Days").
- Nothing in the code reads `menu_snapshots` (checked 2026-10-17: only `save.ts` writes it, and the phone prunes
  it). Price history is in `price_history`, which gets a row only when a price changes. The product page and the
  search's "lowest price" use it, and it isn't pruned.
- The backups (14 dumps of the whole database, about 7 days) are separate from this: they're full copies taken
  after each refresh round.

### 1g. APK download

There's no change now. Later the file can go to the Play Store or GitHub, and the download link in Settings > Get the
app would point there.

## Step 2: the whole US

- **2a. Count first.** Before any big load, count each state's stores by source (one request each): Weedmaps,
  Dutchie (store search in tiles), Jane. Work out each pass's time. A source whose pass over Joseph's three states takes
  longer than 12 hours runs every 24 hours there (1c).
- **2a done, 2026-10-17.** Stores inside each state (state outline):

  | State | Weedmaps (with menus) | Dutchie | Jane |
  |---|---|---|---|
  | Oklahoma | 540 (497) | 52 | 5 |
  | Missouri | 149 (130) | 157 | 16 |
  | Michigan | 532 (515) | 589 | 17 |

  potHole had 212 Oklahoma and 13 Missouri stores. Measured time per store (unspread runs): Weedmaps 5.8 s, Dutchie
  21.6 s, Leafly 8.7 s. So a pass over all three states is about 2 hours for Weedmaps and 4.8 hours for Dutchie, both
  within 12 hours.

  **Found and fixed: Dutchie's store search comes back short over long distances.** One search across Michigan listed
  130 stores against 589 in 4 or 16 pieces. `dutchie.listStores` now searches in pieces no more than 75 miles out
  (`MAX_SEARCH_MILES`). Its list also decides which stores closed, so the Colorado box (loaded with one search) is
  corrected on its next refresh.

  **Added: `inState`** on a refresh area (`--in-state OK` on the command line) keeps only the stores inside that
  state's outline. In the Missouri box, Weedmaps lists 210 stores; the outline keeps 149, exactly those Weedmaps labels
  Missouri.
- **2b. Areas as states.** Use the 56 state outlines already loaded as the `area` filter, with the state's bounding
  box split into tiles. Dutchie's store search is by radius; check whether a large radius caps its results.
- **2c. Leafly by state.** It needs a town list per state (census places, or Leafly's own city index).
- **2d. Load order:** Oklahoma, Missouri and Michigan first, then the rest of the US.
- **2e. Being polite.** Each source keeps its own delay. On 403, 429 or a challenge page, back off: pause that source
  for an hour, then retry, and show it on the Data screen. Everything comes from minime's one IP, so a block would
  hit Joseph's own areas too.

## Step 3: sizes from the state's purchase limits

- **A table of purchase limits** per state, license type (medical or adult-use) and product type (flower,
  concentrate, edibles by mg THC, and any combined limit). Also the period it applies to (per visit, per day or per
  month). Each row has its source link and an as-of date. It sits next to `src/lib/programs.ts` (state programs, as of
  mid-2025).
- **Under Size, when a type is ticked:** "Oklahoma medical: up to 1 oz concentrate", for example (real numbers come
  from the table). Sizes above the limit get marked.
- **The cart warns** when a trip's total for a type goes over the state's limit.
- **Question for Joseph at build time:** sizes over the limit hidden, or shown and marked? Marked is the suggestion,
  since a buyer can still see them.

## Step 4: random accuracy checks

Proposed defaults (Joseph to confirm):
- **How many:** once a day, 10 random stores (weighted toward Oklahoma, Missouri and Michigan) and 1 random town.
- **What's compared:** for each store, a fresh fetch from its menu's source, compared item by item with potHole's
  menu: missing or extra items, price, sale price, size and stock.
- **What's not a mismatch:** a store whose menu changed after potHole's last refresh. The source's own updated time
  decides, when it gives one.
- **Where results go:** a `accuracy_checks` table and a score per source, with mismatches listed on the Data screen.

## Step 5: refresh progress, the rest of item 4

- **The queue on the Data screen** with time left, from each source's measured time per store.
- **The loading area drawn on the map.**
- **A notice when it's done**, through the existing alerts.
- **Strangers queueing many areas at once:** limited by 1e (3 waiting areas per profile). Only areas someone uses
  stay on schedule (1c).

## Open questions for Joseph

Answered 2026-10-17: the three refresh tiers (1c), more room for searches (1e), 7 days of snapshots (1f).
Answered later the same day: step 3, sizes over the limit are **shown and marked**; step 4, **the defaults are fine**
(10 random stores and 1 town a day). Joseph then said "rest of [the] plan": build 2e, 5, 3 and 4, then load the rest of
the US.

## Built after "rest of [the] plan" (2026-10-17)

- **2e, backing off** (`src/ingest/http.ts`):
  - 3 refusals in 10 minutes from a source's own site (429 after retries, or a bot-check page) pause that source for an
    hour: `SOURCE_SITES`, `assertSourceOpen`.
  - The run stops, the pause is saved (`source_pauses`), the scheduler leaves the source's areas until it ends, and
    the Data screen says so.
  - Store websites don't count.
- **Queue order:** asked-for areas first, then Joseph's states (`s.core`), then states in use, then the longest
  waiting. So loading the rest of the US doesn't hold up the 12-hour refreshes.
- **Step 5, progress:**
  - Data screen: time left for each running refresh (its own pace so far), a "Waiting to run" list with each area's
    last duration (`last_minutes`), and paused sources.
  - Search screen: the loading areas drawn on the map (orange; filled while refreshing), and the search runs again by
    itself when the load finishes.
- **Step 3, purchase limits** (`src/lib/limits.ts`; Oklahoma, Missouri and Michigan, each row with its source):
  - Under Size, the state's limits for the buyer (the chosen state, else the states of the stores found).
  - Size chips over the limit for the ticked types are marked "over limit" ("shown and marked").
  - Result rows over the limit get a badge.
  - The cart warns per store for per-visit limits, and over the whole trip for longer limits and Oklahoma's (also a
    carry limit).
  - Missouri counts other forms as flower (1 g concentrate or 100 mg THC = 3.5 g flower).
  - Other states: not entered yet.
- **Step 4, accuracy checks** (`src/server/accuracy.ts`, `accuracy_checks`, `/api/accuracy`, Data screen):
  - Daily in the worker: 10 random stores with a fresh menu (Joseph's states 4 times as likely), compared size by size
    with a fresh fetch; plus 1 random town (Weedmaps' store list against potHole's).
  - Items changed at the source after potHole's copy don't count.
  - `bun scripts/accuracy.ts [stores]` runs it at once.
