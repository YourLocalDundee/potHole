# Handoff

What a new session needs to pick up potHole without redoing work. Open work is the "To do" list in
`FEATURES.md`. This file holds the state of Joseph's machine, the rules, and what was learned about the
sources. Last updated 2026-10-20. The older sections below are kept as they were written; where something changed
later, the later section says so.

## Rules from Joseph

- Do only what he asks. Run anything extra by him first. Ask a short question when genuinely unsure.
- No trailers or attribution lines in commits, PRs or any output ("Co-Authored-By", "Generated with ...").
- Joseph travels and must buy in-state, so the state lock matters.
- Only list things here that Joseph actually said. Don't add limits or rules on his behalf.

## Joseph's decisions (2026-10-15)

- The Android app must work without the Windows app, on mobile data as well as Wi-Fi ("phone does it
  all"): its own database and its own menu fetching. Done; see "Phone app" below.
- No Telegram bot: it was removed, with its settings and the scheduled digest it sent.
- No bill tracking (LegiScan): not needed. (2026-10-18: "bill tracking" means the trip's bill, the money: "I WANT TO TRACK THE
  BILL LIKE SUBTOTAL FOR THE money for the trip". Planned in PLAN-BILLS.md.)
- No Share or CSV in the phone app. A camera for report photos is wanted later (FEATURES.md).
- A Claude cowork session may edit project files at the same time as Claude Code. If a file changes
  unexpectedly, keep a copy and ask before overwriting it.

## Joseph's decisions (2026-10-16, ROADMAP step 3)

- Order: Weedmaps deals feed, then Leafly menus, then Jane, then OMMA's list. Check the store websites too.
- Leafly menus that are stale (like NFUZE's, last updated 2025-07-16): skip them.
- OMMA's list: Oklahoma only for now. Look at OMMA Verify in Joseph's Chrome first.
- Menus from store websites built on Dutchie: back burner. Joseph leans yes, since other places may differ.
- Jane: skip for now. Try Jane's search once from the phone app (Android's own HTTP client) when testing on
  a real phone.
- OMMA: look up the license numbers potHole already has (built 2026-10-16). The full list stays on the
  back burner.
- Shopping cart: also allow "add" on a product with no store picked; potHole picks the store, cheapest or
  closest.

## Start of the next session

Read `NEXT-SESSION.md` first: what's running, Joseph's latest requests (sizes per type and state, the whole US,
random accuracy checks, refresh progress) and what's waiting on him.

## Joseph's decisions (2026-10-17)

- Menus: Dutchie first, then Weedmaps (`MENU_PRIORITY` in `src/ingest/save.ts`).
- "Load stores and menus here" on the Search screen loads Dutchie too (Dutchie, then Weedmaps).
- Plan how to run potHole without an always-on Node server on the desktop, since it's CPU hungry. The brief for
  the planning session is `PLAN-NO-NODE.md`.
- Step 2 retried from minime with other HTTP clients (results under "Step 2 retry from minime").
- **Several people on one server (2026-10-17):** "I don't want my searches and Britney searches getting
  conflated into one search". Each phone or browser makes a private profile id on first use and sends it with
  every call (`x-pothole-profile`; `src/lib/profile.ts`, `src/server/profile.ts`). Saved searches, their alerts
  and digests belong to it; price reports record it. There are no passwords: Settings > Your profile shows the
  code, and entering it on another device shares that profile. Tested from outside: two test profiles saw only
  their own saved search, and one couldn't delete the other's. Owner-only additions: merging products, and
  accepting or rejecting price reports (Review).
- **Install from the website (2026-10-17):** "installable as an app that we can get from the website". There's a
  manifest (`src/app/manifest.ts`, `public/icon-192.png`, `public/icon-512.png`); Chrome and Edge offer
  "Install potHole". Settings > Get the app has the install button on a computer, and on an Android phone the
  APK download `/downloads/potHole.apk` (copied there by `npm run apk` and shipped in the server image).
- **Open to anyone (2026-10-17):** "if anyone has access to my app then they can use it no passwords no head
  scale no extra layer security needed ... except installing the app". So minime runs with `POTHOLE_OPEN=1`:
  no key to use potHole, in the app or a browser. Claude kept the key for two changes that affect everyone:
  removing or pausing refresh areas, and server-wide settings (refresh schedule, tax rates). Joseph can drop
  that too (`OWNER_ONLY` in `src/lan/proxy.ts`).
- Backup routing: the public Valhalla server when minime's can't be reached (Joseph: part of the plan). Clean up
  the extra 32 GB of Valhalla files.
- potHole on minime: go ahead, in `~/docker/pothole`. Reachable by "anyone with the app. its for me and my
  household for now", from anywhere: "no headscale. i said anyone who has the app can use it". So: a public
  name through minime's Caddy, guarded by the access key (planned, see "Server on minime"). Start empty and load Dutchie, Weedmaps,
  Jane and Leafly. Keep the public routing server for now and do minime's own Valhalla test build ("go for it").
- "Continue with the rest of the plan": Jane was built next (2026-10-17), through curl like Dutchie. Its menus
  come after Dutchie's and Weedmaps' (`MENU_PRIORITY`: Dutchie, Weedmaps, Jane, website, Leafly; Jane's place
  is Claude's choice, not Joseph's). The real-phone test with Dutchie is still to do.

## Joseph's decisions (2026-10-18)

- **Four sources, everywhere: Dutchie, Weedmaps, Jane and Leafly.** "there's four of them I don't know why we keep losing
  one every time we talk about this"; "all of them all of them". Every place that loads stores uses all four, including
  "Load stores and menus here". Don't ask about it again.
- **Do everything he asks**, all of it: "I want everything that I'm asking for". Don't come back asking whether he wants
  part of it.
- **Price outlier flag: loosen it** so real cheap prices show ("I want to be able to see my $2.95 carts").
- **Medical and recreational:** mark each price M or R and color-code the row's background, so it shows while scrolling.
  Medical card holders also see recreational items, color-coded the same way.
- **Backups every 24 hours** ("Do a backup every 24 hours then"; `deploy/bun/backup.ts`), and never mid-refresh:
  "If something is being refreshed let that state finish then do the backup pause the other things ... so it's a full
  backup ... then continue everything else".
  - At the 24-hour mark no new refresh starts (`holdRefreshes` in `src/server/scheduler.ts`).
  - The running ones finish their state, then pg_dump runs, then everything carries on.
  - The Data screen says what it's waiting for.
  - They used to wait for a complete refresh round, which stopped happening once the whole US was loading.
  - 7 are kept on minime and on the PC (a week). The PC copies a new one within 6 hours.
- **Upgrades:** "do all the major upgrades for all the packages for everything", the map library's security fix
  included. Done the same day (FEATURES.md "Joseph's answers, 2026-10-18"):
  - every npm package is on its newest major, with TypeScript 7 as `tsc` and the 6 API kept for typescript-eslint;
  - the image builds on Node 26;
  - **the database is Postgres 18.6 with PostGIS 3.6.4** (`deploy/minime/upgrade-postgres-18.sh`: a 750 MB dump, then
    a restore into the volume `pothole_pgdata18`; every count matched). The Postgres 16 data is kept in
    `pothole_pgdata`, and `~/docker/pothole/docker-compose.yml.pg16` goes back to it. The dump is also in the backups
    folder (`pothole-before-pg18-20261018-1337.dump`).

## Joseph's decisions (2026-10-19)

- **No owner tools in the app:** "no owner tools dude we cant know if its me if theres no logins or accounts. i dont want
  them. i have the source code here that i can mod if needed for my tools".
  - Removed from the screens: the Review and Products tabs; the Data screen's per-area on/off, interval, Remove and "Add
    an area"; Settings' tax rates and server refresh settings; the phone's owner key field; the Report and Merge buttons.
  - The server still refuses those changes without the key (`OWNER_ONLY` in `src/lan/proxy.ts`), so only scripts with
    the key reach them.
- **No price reports from strangers yet:** sending one needs the key too.
- **Product merging shelved:** "the idea is buggy".
- **Suspected cameras:** flock-finder's spots as their own layer. Cameras along a planned route when the camera option
  is on.
- **The phone backup:** downloaded areas, routes with no internet, and tests on both databases.
- **From the sample repos' leftovers:** the price trend, built (FEATURES.md "Price trend"). No delivery-only services
  ("more hassle than what it's worth for legality wise"). No routing that keeps trips inside the state: searches already
  stay in the state.

## Joseph's decision on scale (2026-10-17)

- Keep the plan exactly as it is: potHole stays on minime for now, and he expects "a couple of dozen people at
  best".
- Build it to scale anyway: "I want to build it scalable ... I have to build it to the scalable for lots of
  people". Thousands of users (30,000 was the number discussed) should only need a move to a real server later
  ("maybe one day I'll get it set up with a server"), not a rebuild.
- For reference, measured that day: a 500-row search is 704 KB (55 KB compressed by Caddy) and took about 0.64 s
  on minime; the APK is 27.6 MB. Mediacom's acceptable use policy forbids servers that provide content and
  service for people outside the home, which is one reason a wide release would need a hosted server.

## State of Joseph's machine (2026-10-17)

- **Project.** `D:\Projects\potHole`, a git repo since 2026-10-18 (Joseph: "we should probably open up its own GitHub
  repo"): **private** at https://github.com/YourLocalDundee/potHole, branch `main`.
  - The PC signs in with the GitHub CLI (`%LOCALAPPDATA%\Programs\ghin\gh.exe`, the portable install).
  - Kept out by `.gitignore`: `.env` files, `mobile/pothole-release.jks` and `mobile/keystore.properties` (the APK
    signing key and its password; a copy is on the SECRETS thumb drive on minime, `minime-secrets/pothole/`, since 2026-10-19), builds, `release/`, the Valhalla map and `testdata/raw/`.
  - `.gitattributes` keeps Unix line endings for minime's scripts.
  - Commits have no attribution lines (rule above).
  - Sample repos are in `D:\Projects\sampleRepos`.
- **potHole runs on minime now** (HANDOFF "Server on minime"). The PC runs nothing of potHole's day to day.
  Deploy with `bash deploy/minime/deploy.sh`: the source goes over SSH into `docker build` on minime, so
  the PC doesn't need Docker.
- **Cleaned up 2026-10-17 (Joseph: "clean up the resource hungry stuff on the desktop"):**
  - **Stopped two leftovers from the 2026-10-15 sessions.** The phone app's Vite dev server (port 5174) had
    used **47 hours of CPU**, most likely the CPU drain Joseph noticed. A hung `explain-search.ts` run was the
    other.
  - **Windows app uninstalled** (silent uninstaller; shortcuts gone). Its Docker stack `pothole-app`
    (containers, `pothole-app_pgdata` with the old 225-store copy, network) and `%APPDATA%\potHole`
    (976 MB: Oklahoma road map, cache, logs, config) are removed. `release/potHole-Setup-0.1.0.exe` is still
    in `release/` but out of date.
  - **The source stack (`pothole-db-1`, `pothole-valhalla-1`) is stopped**; its data (`pothole_pgdata`) is
    kept for development. Start it again with `docker compose up -d`.
  - **Docker Desktop stopped and `wsl --shutdown`**, which freed about 3 GB. Docker's own AutoStart setting
    is False, and its `HKCU\...\Run` entry was removed (Joseph's yes), so it no longer starts at sign-in.
    Start it by hand when needed.
  - One `vmmem` (586 MB, no command line) is still running. It isn't potHole's or Docker's and was left alone.
- **Desktop use:** `https://pothole.minijoe.dev` in Chrome or Edge, installed as an app (manifest since
  2026-10-17; Settings > Get the app).
- **Release files** (`release/`): `potHole-0.4.9.apk` is current (map area kept until Edit, no area size cap, long searches; 2026-10-20) (also served at
  `https://pothole.minijoe.dev/downloads/potHole.apk`); older APKs and the 0.1.0 installer are still there.
  APKs are signed with `mobile/pothole-release.jks`.
- **Android tools.** The SDK is at `C:\Android\sdk`. The emulator `pothole_test` (shut down) has app 0.2.1
  with cleared data. Debug builds need `adb uninstall com.pothole.app` first, because their signing key differs.
- **Not tried on a real phone yet,** only the emulator.
- **VS Code** has the Claude Code extension (`anthropic.claude-code`). There's no Claude extension for
  Visual Studio.

## Ingest commands for the test areas

```
npm run ingest -- weedmaps --bbox 36.0,-96.6,37.1,-94.4
npm run ingest -- leafly --state oklahoma --towns miami,grove,vinita,nowata,bartlesville
npm run ingest -- weedmaps --bbox 41.7594,-86.8248,42.1625,-86.1628   # New Buffalo, MI (42 stores, ~40 min)
npm run ingest -- weedmaps --bbox 36.7738,-93.8364,37.6442,-92.7482   # Springfield, MO (9 stores)
```

## Phone app (standalone since 2026-10-15)

- `mobile/vite.config.ts` bundles the same screens and server code (API routes, search, ingest) and swaps
  four files for phone versions in `mobile/src/server/`:
  - `src/lib/db.ts` becomes PGlite;
  - `src/lib/net.ts` becomes CapacitorHttp;
  - `src/ingest/http-cache.ts` becomes no cache;
  - `next/server` and `node:fs` get stubs.
- `router.ts` answers `api()` calls in the app by finding the matching `src/app/api/**/route.ts`.
- **PGlite 0.5.8 + `@electric-sql/pglite-postgis` 0.2.8** (PostGIS 3.6) and pg_trgm run in a worker.
  `db/schema.sql` loads unchanged and runs again whenever its hash changes.
- **Storage is IndexedDB.** OPFS (`opfs-ahp://`) hung on setup ("cannot drop active portal",
  "ERRORDATA_STACK_SIZE exceeded") and returned empty rows.
- **One session.** `db.ts` holds other queries back while a transaction is open, and keeps the ingest's
  advisory lock itself.
- **Values match node-postgres.** It returns int8 as a string and dates as local midnight.
  PGliteWorker ignores `parsers` passed as options, so they're set on the instance.
- **Smaller settings.** It starts with `shared_buffers=16MB` and `max_wal_size=64MB` (the defaults are
  160 MB and 1 GB).
- **Measured on the emulator:**
  - first start about 9 s; later starts about 6 s with 11 stores loaded;
  - about 126 MB of storage for 11 stores;
  - about 700 MB WebView memory.
- **Android's packaging (AAPT) unzips `.gz` assets and drops the extension.** So the PostGIS and pg_trgm
  bundles ship as `.tgz` (`assetFileNames` in the Vite config).
- **Requests to other sites** go through CapacitorHttp, which sends the honest User-Agent (checked against
  a local echo server). They also get around the browser's cross-site rules (CORS), which census.gov
  enforces.
- **Drive times** come from FOSSGIS's public Valhalla server, `https://valhalla1.openstreetmap.de`, which
  covers the whole map. It's fair use: low volume, honest User-Agent. Its terms page is behind a bot check
  (Anubis) and wasn't read.
- **On every start the phone:**
  - drops menu snapshots older than 7 days;
  - marks refreshes left running (the app was closed mid-refresh) as failed.
- **Testing.** `cd mobile && npx vite` runs it in a browser, with `window.potholeApi` for API calls.
  The debug APK (`android\gradlew assembleDebug`) allows WebView devtools:
  `adb forward tcp:9224 localabstract:webview_devtools_remote_<pid>`.

## Hosting on minime (considered 2026-10-15; decided and running since 2026-10-17, see "Server on minime")

- Why: the standalone phone database grows with every area (about 150 MB for the 3 test areas; the app
  already used about 700 MB of memory on the emulator), so Joseph is weighing running potHole's server,
  Postgres and the scheduled refreshes on minime (his homelab: Intel N100, Ubuntu, Docker, Caddy,
  Headscale, Authentik, CrowdSec, Porkbun DDNS at minijoe.dev) and making the phone a thin client.
- Options discussed: reach it privately through Headscale (nothing exposed), or publicly at a minijoe.dev
  subdomain behind Caddy plus Authentik or an access key. Public needs the "API open without a key" bug
  in FEATURES.md fixed first.
- Worry to design for: if minime goes down while Joseph is away, Headscale goes down with it. Ideas
  discussed: BIOS power-on after power loss, Docker restart policies, a UPS, a down alert that runs
  somewhere other than minime, a smart plug for remote power-cycling, a second remote-access node at home,
  and keeping the phone's standalone mode as a read-only fallback.
- Sizes for planning: a 500-row search reply is about 370 KB before compression; Oklahoma routing tiles
  are about 330 MB. One user needs roughly 5 Mbps of home upload or more.
- Next step: measure minime's upload with `D:\Projects\potHole\minime-speedtest.ps1` (results go in
  the section below). No decision made yet.

### minime speed test results

Measured 2026-10-15 over SSH (`joe@10.10.10.10`, hostname `mini`), with curl against speed.cloudflare.com.
Read-only; nothing installed or changed.

- **Route.** The test measured the home connection, not ProtonVPN. minime's own traffic leaves through
  the home router (default route 10.10.10.1, no VPN interface on the host). Its exit IP matches the
  Windows PC's; Cloudflare edge is ORD (Chicago).
- **Upload:** 66 Mbps median (runs 45, 66, 68 Mbps; 25 MB each).
- **Download:** 364 Mbps median (runs 365, 364, 353 Mbps; 25 MB each). The script's 100 MB request was
  refused by Cloudflare (403) three times, so 25 MB was used.
- **Latency:** 67 ms median to open a connection. That includes about 34 ms of DNS lookup; the TCP
  handshake itself was about 33 ms.
- **Headroom:**
  - 4 cores;
  - 14 GiB RAM with 10 GiB available (4 GiB swap, 0.8 GiB used);
  - 135 GB free of 466 GB on `/` (70% used);
  - 7 containers running.
- **No Ookla speedtest is installed.**
- **What it means.** 66 Mbps up is about 13 times the roughly 5 Mbps one user needs. A 500-row search
  reply (about 370 KB before compression) takes about 0.05 s to send. There's room for potHole's
  server, Postgres and Oklahoma routing tiles (about 330 MB).

### minime and desktop speed test, 2026-10-17 (`minime-network.ps1`)

Joseph's plan is 1 gigabit; the question was whether the 66 Mbps upload is the line, the router or minime.
Read-only; nothing changed on minime or the PC. Same method as 2026-10-15 (curl, 25 MB, speed.cloudflare.com).

- **minime's network:** Ethernet. The default route is on `enp1s0` (10.10.10.10 via 10.10.10.1); Wi-Fi
  (`wlp2s0`, RTL8822CE) is disconnected. Realtek RTL8111/8168 gigabit card, driver `r8169`. Link 1000 Mb/s full
  duplex, auto-negotiated (the router port also advertises 1000baseT/Full, the card's maximum). No RX or TX errors;
  62,568 RX drops out of 169 M packets (0.04%). The netplan files are root-only and weren't read.
- **CPU:** governor `powersave` on all 4 cores (cores at 2.9 GHz). During an upload the CPU was 91 to 97% idle and
  curl used 3%.
- **Background traffic** before the test: about 9 kbps down and 8 kbps up.
- **minime:** download 348, 378, 351 Mbps (median **351**); upload 68.3, 68.6, 68.5 Mbps (median **68.5**).
  4 uploads at once: 100 MB in 13.0 s, **62 Mbps** in total (the 4 connections' own rates add up to 68). So more
  connections don't help.
- **Desktop:** `Ethernet`, Realtek PCIe 5GbE, link 2.5 Gbps. Download 344, 222, 375 Mbps (median **344**); upload
  43.9, 41.0, 46.9 Mbps (median **44**).
- **What it means:** minime isn't the limit. Its link is gigabit, the CPU is idle, and the desktop on a 2.5 Gbps link
  gets the same download and less upload. The upload cap of about 68 Mbps is the internet line or the router: many
  "1 gig" plans have a much lower upload, so check the plan's upload figure and the router's QoS or speed settings.
  The download of about 350 Mbps was single-connection; a multi-connection download test wasn't run.
- **Changes:** none. The Ethernet link is already at its fastest. No core was busy, so the governor was left as
  it is.
- **Router and modem (same day, Joseph: "look up the information of the router itself").** None of this needed a login.
  - **Router:** TP-Link "BE9300 Tri-Band Wi-Fi 7 Router" (the Archer BE550) at 10.10.10.1. The model comes from its
    login page's `/cgi-bin/luci/;stok=/locale?form=lang`. UPnP didn't answer.
  - **Modem:** Hitron CODA (DOCSIS 3.1, hardware 2A, firmware 7.3.5.3.1b5), status at `http://192.168.100.1`.
    The pages under `/data/*.asp` (`getCmDocsisWan`, `dsinfo`, `usinfo`, `dsofdminfo`, `usofdminfo`, `getLinkStatus`)
    answer after a POST to `goform/home` with `user=nologin&pws=nologin`. Its link to the router is 2500 Mbps full
    duplex. The route out goes router, then Mediacom (`mchsi.com`, Springfield, MO), with no second NAT.
  - **The plan:** Mediacom's config file on the modem ends in **`1000DN-50UP`**: provisioned 1000 Mbps down, 50 Mbps
    up. **That's the upload cap.** The 64 to 68 Mbps measured is already a little over it.
  - **Signal:** healthy. 16 downstream SC-QAM channels at 6.3 to 8.3 dBmV with an SNR of 38.6 to 40.4 dB, plus 2
    OFDM channels with an SNR of 40. Few uncorrectables. Upstream: 1 SC-QAM channel (64QAM, 43.5 dBmV) and 1 OFDMA
    channel (22 MHz, 49.1 dBmV).
  - **Ookla Speedtest CLI** (installed on the PC with winget, `Ookla.Speedtest.CLI`), Brightspeed in Branson, MO:
    **1,123 Mbps down, 64 Mbps up**, 25 ms ping, no packet loss. So the line and router deliver gigabit down. The
    roughly 350 Mbps from speed.cloudflare.com (also with 8 at once) is a limit on that test's side, not the line's.
    Latency under load rose to 97 ms (download, IQM; peaks of 563 ms), which is bufferbloat. The router's QoS
    could help, but it wasn't looked at (it needs the router's admin login).
  - **What would raise the upload:** a Mediacom plan with more upload (their symmetrical 1 Gig is rolling out by
    market), or another provider. Nothing on minime, the PC or the router will.

### Server on minime (running since 2026-10-17)

**On Bun since 2026-10-17** (PLAN-NO-NODE.md: no Node day to day). `deploy/bun/`: `server.ts` answers
`/api/...` by loading `src/app/api/**/route.ts` (like the phone's router), serves the page from `mobile/dist-web`
(`npm run build:web` in `mobile/`, Vite's web mode: `mobile/web.html`, `mobile/src/web-main.tsx`) and the manifest,
and starts the scheduler. `start.ts` applies the schema and starts the gateway (`src/lan/proxy.ts`) under Bun.
`next/server` is a stand-in package (`deploy/bun/next-stub`, only `connection()`). The image is Ubuntu 26.04 with
Bun 1.4.3 and the same Perl packages; Node runs only in its build stage, for Vite. 465 MB against 576 MB for Node.
Idle: 32 MB of memory against 93 MB. Tested on minime before switching: every route, a profile's saved search,
the CSV API, Dutchie through curl then Perl ("dutchie.com answered perl"), and routing. The Node image is kept as
`pothole-server:node`: to go back, `docker tag pothole-server:node pothole-server:latest && docker compose up -d`.
The Node notes below describe the first setup.

Step one of PLAN-NO-NODE.md's order: the server as it is (Next.js on Node), moved to minime. Files are in
`deploy/minime/`: `Dockerfile`, `docker-compose.yml`, `start.cjs`, `.env.example`.
- **Image `pothole-server`** (518 MB). It's built in two stages: `next build` on `node:24-slim`, then run on
  `ubuntu:26.04` with curl and the Perl HTTP packages minime has (libwww-perl, liblwp-protocol-https-perl,
  libio-socket-ssl-perl). The run stage matches minime's own OS because Cloudflare's decision depends on the TLS
  library.
- **Start (`start.cjs`).** It applies `db/schema.sql`, then starts the gateway (`src/lan/proxy.ts`, the one used for
  phones) on port 8380, which checks the access key. Then it starts the server on 127.0.0.1:3000 inside the
  container. The in-server scheduler runs the refreshes; new areas default to every 12 hours.
- **Compose.** Postgres + PostGIS 16-3.4 (volume `pgdata`) and the server (volume `cache`); only 8380 is
  published. The secrets are in `deploy/minime/.env`. `POTHOLE_BIND` picks the address: 0.0.0.0, or minime's
  Headscale address only. Routing: the public Valhalla server for now (`VALHALLA_URL`).
- **Sites that refuse Node's fetch** (Dutchie, Jane) go through curl, then Perl (`OTHER_CLIENTS` in `src/lib/net.ts`).
  The run report says which one answered ("dutchie.com answered perl").
- **On minime (2026-10-17, Joseph's yes):** `~/docker/pothole` holds `docker-compose.yml` and `.env`. The `.env`
  was made on minime, mode 600, never printed; the access key is its `POTHOLE_ACCESS_KEY` line. The image was
  copied over with `docker save | ssh docker load`.
  - Containers `pothole-server-1` and `pothole-db-1`, restart `unless-stopped`. The gateway listens on 0.0.0.0:8380
    (Joseph: "anyone with the app", meaning his household). Home network: `http://10.10.10.10:8380/?key=<key>`.
    Since 2026-10-17 it's open (`POTHOLE_OPEN=1` in `.env`): anyone can use it without the key. Only `DELETE`/`PATCH
    /api/refresh` and `PUT /api/settings` need it ("Only the server's owner can change this.").
  - Started empty; 56 state outlines loaded. Refresh areas, every 12 hours: Dutchie, Weedmaps and Jane for the
    northeast Oklahoma box (36.0,-96.6,37.1,-94.4), and Leafly for miami, grove, vinita, nowata and bartlesville.
    First load started 2026-10-17 01:23, in that order. Dutchie has only 14 stores in that box (8 within 15 mi of
    Tulsa); that's what Dutchie lists, not a search limit.
  - **From anywhere: `https://pothole.minijoe.dev`** (Joseph picked the name, 2026-10-17; not Headscale).
    - **Caddy:** a `pothole.minijoe.dev` block appended to `~/docker/caddy/Caddyfile` (`lab_common`, `encode`,
      `reverse_proxy pothole-server-1:8380`), with no `remote_ip` guard on purpose, since the gateway checks
      the key. `pothole_default` was added to Caddy's networks in its `docker-compose.yml` and connected live
      (`docker network connect`). Then `caddy validate` and `caddy reload`, with no restart. Backups:
      `Caddyfile.bak-20261017-014809` and `docker-compose.yml.bak-20261017-014809`.
    - **Certificate:** Let's Encrypt issued it right away through DNS-01.
    - **Tested through Caddy on minime:** 401 without the key, 200 with it; `minijoe.dev` and Jellyfin answered
      as before.
    - **DNS:** a Porkbun record, `CNAME pothole -> minijoe.dev`, TTL 600 (record id 595286079), added 2026-10-17
      through Porkbun's API with the key Caddy already has in `~/docker/caddy/.env` (Joseph offered his Porkbun
      details; the key on minime was used instead and never printed). It resolved within a minute, and from outside
      it answered 401 without the key.
  - **Phone app 0.2.0 (`release/potHole-0.2.0.apk`)** uses minime: Settings > Server, with the address
    (`https://pothole.minijoe.dev` filled in) and the access key. Code: `src/lib/remote.ts`, `mobile/src/server/remote.ts`
    and `local.ts`, `mobile/src/RemoteBanner.tsx`, `src/components/RemoteSettings.tsx`. Calls go to minime with the
    `x-pothole-key` header; the gateway's CORS allows the app's `http://localhost` page.
    - It switches to its own data after two failed calls, a refused key, or menus over 24 hours old
      (`/api/health`), checks every minute, and switches back.
    - The phone's own refreshes run only while it's on its own data (`setSchedulerGate` in `src/server/scheduler.ts`).
    - **App 0.2.1** uses `https://pothole.minijoe.dev` right after install with no key; the key field is now
      "Owner key". A refused owner-only change shows minime's answer and doesn't fall back.
    - **Emulator test, 2026-10-17:** started on its own with no server set. With a wrong key it reached
      pothole.minijoe.dev, was refused, and showed the yellow line. Pretend-down worked. With 0.2.1 after
      `pm clear`, it searched minime's menus at once (Miami, OK: 21 stores, product counts from minime). The real key wasn't
      typed into the emulator; from minime the app-style calls answered (CORS preflight, health, and a search near
      Miami: 13 stores).
  - To update the server: `bash deploy/minime/deploy.sh` from the project folder (it builds on minime). It restarts
    the server right away, then waits up to 15 minutes for a running refresh before restarting the worker.
  - **Server and worker (since 2026-10-17, PLAN-SCALE.md step 1).** Same image, two containers: `pothole-server-1`
    (`POTHOLE_ROLE=web`: gateway and pages) and `pothole-worker-1` (`POTHOLE_ROLE=worker`: refreshes, up to
    `POTHOLE_REFRESH_PARALLEL`=3 sources at once, and the backups). The worker checks in to `refresh_workers`; the
    Data screen reads what's running from `ingest_runs`. A worker restart marks only runs whose source lock is free as
    cut off, and their areas stay queued. Tiers: the `refresh_schedule` view in `db/schema.sql`, `coreStates` setting
    (`PUT /api/settings`, owner key). Request limits: `LIMITS` in `src/lan/proxy.ts` (IP from Caddy's
    X-Forwarded-For). Search cache: `src/server/search-cache.ts` (`x-pothole-cache: hit` header).
  - **Backups (first setup, 2026-10-17; every 24 hours since 2026-10-18, see "Joseph's decisions (2026-10-18)"; Joseph,
    2026-10-17: "every 12 hours, after the refresh is completed in full ... retry every 30 minutes ... then go back to
    the preset 12-hour schedule"):** `deploy/bun/backup.ts`, in the Bun server. Every
    5 minutes it checks: no refresh running, none due, and one finished since the last backup. Then the round is
    complete, and it runs `pg_dump -Fc` (postgresql-client 18 in the image; the database is 16) into
    `/srv/media/backups/pothole` (mounted at `/backups`; `POTHOLE_BACKUP_DIR`). A failure is tried again every 30
    minutes until it works. Names are Central time (`pothole-2026-10-17-1240.dump`), and 14 are kept (a week).
    Tested 2026-10-17: a hand-run Jane refresh was followed by a 15.2 MB backup. The 03:30 cron job was removed;
    `~/docker/pothole/backup.sh` is still there for a backup by hand.
  - **Copy off minime:** `deploy/pc/pull-backup.ps1`, run by the Windows task "potHole backup copy" every 6
    hours (no end date; it runs a missed check when the PC is back on). It starts through `conhost.exe --headless`, since PowerShell's
    hidden window still flashed a terminal on screen every 30 minutes (Joseph noticed it, 2026-10-19). It copies minime's newest
    dump to `D:\Backups\potHole` only when it's newer than what's there. So a new backup arrives
    within 6 hours, and a failed copy is tried again at the next run. It runs every 6 hours since 2026-10-19 (Joseph:
    "every 6hrs then"; it was every 30 minutes). It keeps 7 and logs to `pull.log`.
    It uses Windows' own ssh/scp with Joseph's key. Moved off the desktop (OneDrive) on 2026-10-19: "put them in my
    d drive ... I don't have space in one drive". D: doesn't sync.
    Tested: it fetched the new backup at once.
  - **Old cached pages:** browsers that kept the old Next.js page show the old trip form. The Bun server answers the
    old page's `/_next/...` and `?_rsc=` requests with `Clear-Site-Data: "cache"`; Ctrl+F5 fixes it at once.
- **Tested on the PC (2026-10-17)**, as a separate stack bound to 127.0.0.1:
  - The schema applied; without the key the gateway answered 401, with it the API and pages answered 200.
  - A Dutchie refresh of the Miami box saved 1,677 items. Inside the Ubuntu container curl got the 403 and Perl
    answered, the same as minime. The test stack was removed afterwards.

### Valhalla on minime: whole US (built 2026-10-17)

Joseph: "go for it". In `~/docker/valhalla` (the compose file is also in the project as
`deploy/minime/valhalla-compose.yml`). `ghcr.io/valhalla/valhalla-scripted:3.9.1`, capped at 2 cores and 8 GB
(`mem_limit`/`memswap_limit`), on potHole's `pothole_default` network with no published port. Restart
`unless-stopped`. potHole uses it through `VALHALLA_URL=http://valhalla-valhalla-1:8002` in `~/docker/pothole/.env`.

- **Source:** Geofabrik `us-latest.osm.pbf` (us-261016), 12.2 GB, downloaded in about 13 minutes at 25 MB/s.
- **Build:** 01:38 to 06:11 CDT, about 4.5 hours on 2 cores. Admin areas 4 min; reading ways 43 min; nodes
  40 min (427.6 M nodes in routable ways); edges 5 min (117.6 M); shapes 14 min; tiles 80 min (15,368);
  enhancing 16 min; road levels 21 min; shortcuts 2 min; turn restrictions 12.5 min; validating 17 min;
  binning 5 min. No elevation (`build_elevation` False).
- **Memory:** peak 7.57 GiB of the 8 GiB cap, during the way and node reading. Host swap went from 0.8 to
  about 2 GB, and nothing was killed. While serving: about 350 MB.
- **Disk:** peak 89 GB while building. After: 51 GB (`valhalla_tiles` 20 GB, `valhalla_tiles.tar` 20 GB, the
  12 GB .pbf, admin and time-zone databases). The tile folder and the .pbf could go to save 32 GB (not done).
  minime: 335 GB free.
- **Checked:** `/status` lists route, sources_to_targets, isochrone and optimized_route. Miami, OK to Tulsa:
  143 km, 97 min. Miami, OK to New Buffalo, MI: 646.6 mi, 649 min. A restart reused the tiles with no rebuild.
  potHole's drive-time search from Miami: 20 min gave 9 stores, 60 min gave 16 stores (11,280 offers).
- **Backup (2026-10-17):** `src/lib/valhalla.ts` tries `VALHALLA_URL`, then `VALHALLA_FALLBACK_URL` (default the
  public FOSSGIS server; empty turns it off). A server is skipped when it can't be reached, times out (30 s), or
  answers 5xx; after that the backup goes first for 60 s. A "not on this map" answer ("unconnected regions",
  "no suitable edges") also tries the backup, which helps the Windows app's one-state map. Tested on minime by
  stopping Valhalla: a 60-minute drive-time search from Miami still worked through the public server
  (26 stores; the public server's drive area is drawn a little larger).
- **Cleanup (2026-10-17):** the tile folder (20 GB) and the US .pbf (12 GB) were removed, from inside the container,
  since they're root's files. Kept: `valhalla_tiles.tar`, `admins.sqlite`, `timezones.sqlite`, the config and hashes.
  With `use_tiles_ignore_pbf` and the .tar present it doesn't rebuild; a restart afterwards went straight to tile
  loading. `custom_files` is now about 21 GB; minime has 366 GB free. Re-download the .pbf for a new build.

### minime cleanup

Done 2026-10-17, before potHole's server and a Valhalla build go on minime (PLAN-NO-NODE.md, "Routing plan").
Claude ran the survey and the Docker build-cache prune over SSH. Claude Code's permission check blocked the
deletes after that, so Joseph ran those himself in an SSH session.

| | Before | After |
|---|---|---|
| Main disk `/` (466 GB) | 303 GB used, 140 GB free (69%) | 70 GB used, **373 GB free** (16%) |
| Docker images | 28 (14.1 GB, 8.6 GB unused) | 7, all in use (4.1 GB) |
| Docker build cache | 73.4 GB (57.7 GB reclaimable) | 15.7 GB (14.6 GB reclaimable) |
| Docker volumes | 1.2 GB | 1.2 GB (not touched) |

What was removed:
- Docker build cache: 57.7 GB (`docker builder prune -f`).
- Rust build output (`target` folders): `~/unified-media-rs` 145 GB, `~/rs-wt/lane-a` 14 GB, `lane-b` 15 GB,
  `lane-5` 0.8 GB. The next build of those projects starts from scratch.
- Every Docker image no container used (21 images), `~/.cache` (367 MB) and the apt cache (115 MB).

Not touched: containers, Docker volumes, `/srv/media`, the SECRETS drive, app data and configs, including Claude
desktop's `~/.config/Claude/vm_bundles` (12 GB). The system logs (204 MB) were already under the 500 MB cap.

Still open:
- minime runs kernel 7.0.0-38 since the 2026-10-19 reboot. Joseph ran `sudo apt-get autoremove --purge`; Ubuntu keeps
  7.0.0-31 as the fallback kernel on purpose, so it stays. `/boot` is 8% used.
- **Power after an outage (2026-10-19):** Joseph set the BIOS (AMI 100D_T, board PELADN WI-6, sold as Trycoo) to power on when
  power returns. minime came back at 15:54 with every container up and pothole.minijoe.dev answering. The pull-the-plug
  test isn't confirmed yet.
- 14.6 GB more of Docker build cache can go with `docker builder prune -a -f`. Plain `prune` keeps some.

## What was learned about the sources

### Weedmaps (`https://api-g.weedmaps.com/discovery/v1`)

- Listings, listing detail (`/listings/dispensaries/{slug}`: hours, timezone, license type and number,
  services, store text) and menus (`/listings/dispensaries/{slug}/menu_items`, 150 a page) all work from a
  server. CORS is open, so they also work from a browser.
- Each menu item has its own `license_type` (medical or recreational). Stores that sell both list a product
  twice, once per license. Zen Leaf Buchanan, MI had 212 recreational and 11 medical items. Same-name pairs
  checked had the same price. Dispo New Buffalo is labeled hybrid but every item is recreational.
- Item deal fields (`current_deal_title`, `deal_ids`) were empty in Oklahoma. Only 2 items in the Miami
  area carried a sale price (SoonerGlue Falcanna 28g $55.20, was $80).
- **Deals feed:** `/deals?latlng=LAT,LON&filter[bounding_radius]=25mi&page_size=100`. `filter[bounding_latlng]`
  alone is ignored and returns every deal in the country. Each deal has `title`, `body`, `deal_type`,
  `storewide`, `first_time_customer`, `discount`, `expires_in`, `menu_item_ids` (empty here) and
  `listing` (id, slug, name, license_type). potHole pulls it with every Weedmaps refresh since
  2026-10-16 (`fetchDeals()` and `feedDeals()` in `src/ingest/weedmaps.ts`; ids `deal:{id}` in
  `store_deals`).

### Leafly

- City pages (`/dispensaries/{state}/{town}`) work from a server. Menu pages
  (`/dispensary-info/{slug}/menu`) return 403 to a datacenter server. From home they load for curl but
  show a Cloudflare challenge to Node's `fetch` (see "Node's fetch and Cloudflare" below). Store info
  pages (`/dispensary-info/{slug}`) load from home with curl; their `dispensary.website` field is the
  store's own site when the store gave one.
- **potHole's Leafly menus (2026-10-16)** use the JSON API instead, which answers Node:
  `consumer-api.leafly.com/api/dispensaries/v1/{slug}` (details), `/deals`, and
  `/menu_items?skip=N&take=50&sort[0][menu_item_name]=asc`. Without the name sort, the default order
  shifts between pages and about 3% of items are missed. Items are only pulled for stores with no
  Weedmaps menu; menus older than 30 days (`lastMenuUpdate`) are skipped.
- Menu page `__NEXT_DATA__` → `props.pageProps`: `dispensary` (hasMenuItems, lastMenuUpdate,
  menuSyncOptionId, orderIntegrationPartners), `menuData` (menuItems, totalItems, availableFilters) and
  `deals`. 18 items a page; `?product_category=Flower|Cartridge|Concentrate&page=N` filters and pages it.
  Items carry `variants` (quantity, unit, price, deal). Fast paging hits rate limits.
- Near Miami, OK only NFUZE - Wyandotte (`nfuze-dispensary`, OMMPOS sync) has a Leafly menu, last updated
  2025-07-16. Full Tilt shows a GrowFlow link but 0 items. Happy Harry's, The Cheese and the rest have none.

### Dutchie

- `dutchie.com` returns a Cloudflare 403 challenge to a server, from a datacenter and from home alike
  (minime, 2026-10-16). It works in a real browser.
- In the browser the page's Apollo client (`window.__APOLLO_CLIENT__`) runs the `FilteredProducts` query.
  Shopper view variables: `{includeEnterpriseSpecials:false, useCache:false, page, perPage:50,
  productsFilter:{dispensaryId, pricingType:'med', types:[...], Status:'Active', isKioskMenu:false,
  removeProductsBelowOptionThresholds:true, bypassOnlineThresholds:false}}`. With `Status:'All'` and
  `bypassOnlineThresholds:true` it also returns low-stock items.
- Product fields: `Name, brandName, type, subcategory, strainType, Options, medicalPrices, recPrices,
  medicalSpecialPrices, recSpecialPrices, medicalOnly, recOnly, THCContent, special, specialData`, and
  `POSMetaData.children[].quantity` (stock per size). Specials are `Specials` objects in the Apollo cache.
- Near Miami, OK only Miami Natural Health is on Dutchie (dispensaryId `66ec49517704cd8afc06fa11`).
- **Dutchie reader (2026-10-16).** Joseph: build it and test it on the phone together with Jane.
  `https://dutchie.com/graphql` (also `api.dutchie.com/graphql`) answers curl (Git Bash's and Windows'
  own `System32\curl.exe`) with potHole's User-Agent, and takes plain query text. Node's fetch gets a 403.
  Introspection is off. Working queries:
  - Stores in an area: `filteredDispensaries(filter: $f)`, type `dispensariesFilterInput`, with
    `{nearLat, nearLng, distance (miles), activeOnly:true, sortBy:"distance", type:"Dispensary"}`. The returned
    `distance` is in meters. Around New Buffalo, MI it lists 38 stores, including every Buddy-site store, House of
    Dank, DACUT, King of Budz, the embed sites and Cookies (as "New Buffalo", 19001 U.S. 12). Lookup by slug or id:
    `{cNameOrID: "miami-natural-health"}`. Fields: `id cName name status chain timezone phone address
    medicalDispensary recDispensary offerPickup offerDelivery offerCurbsidePickup menuUrl embeddedMenuUrl
    location { ln1 ln2 city state zipcode geometry { coordinates } }` (coordinates are [lon, lat]) and
    `hoursSettings { inStorePickup { hours { Monday { active start end } ... } } }`. `start`/`end` "open" means
    open 24 hours (it matches Weedmaps for Miami Natural Health).
  - Menu: `filteredProducts(filter: $productsFilter, page, perPage)`, type `productsFilterInput`, variables as in
    the shopper view above. At most 100 a page (Miami Natural Health: 1,686 items, 17 pages). Fields that work:
    `id cName Name brandName type subcategory strainType Options Image medicalPrices recPrices
    medicalSpecialPrices recSpecialPrices medicalOnly recOnly special THCContent { unit range }
    CBDContent { unit range } measurements { netWeight { unit values } }
    POSMetaData { children { option quantity quantityAvailable } } updatedAt`, and `queryInfo { totalCount totalPages }`.
    Dutchie types some infused pre-rolls and disposables as "Concentrate", so the name has to decide.
  - Specials: `filteredSpecials(filter: $specialsFilter)`, type `filteredSpecialsInput`, `{dispensaryId, current:true}`.
    Fields: `_id active name menuDisplayName menuDisplayDescription specialType menuType isRecurring
    recurring { days startTime endTime endDate } startStamp endStamp` (an `endStamp` in the year 4200 means no end).
    Miami Natural Health: 16 specials.
- **Store websites built on Dutchie.** They answer Node's fetch. Buddy sites list Dutchie `retailerId` UUIDs
  (not usable in the query above) with each store's address, and load products in the browser. Dutchie-built
  sites (shophod.com, dacut.com) have `dispensaryId` in `__NEXT_DATA__`. Embed sites have the id in
  `dutchie.com/api/v2/embedded-menu/{id}.js`. Cookies (`cookiesmi.com/shop?page=N`, 60 a page) and King of Budz put
  Dutchie storefront product objects in the page: `{id, name, category, strainType, subcategory, brand.name,
  potencyThc, variants: [{option, priceMed, priceRec, specialPriceMed, specialPriceRec, quantity}]}`.
- **Built (2026-10-16).**
  - `src/ingest/dutchie.ts`: stores by area (one search from the box's center to its corners, then kept
    inside the box), specials, and menus. Every Dutchie request goes through curl (`curlFetch` in
    `src/lib/net.ts`); on the phone it's Android's own HTTP client.
  - `src/ingest/websites.ts` and the "websites" refresh: one look at each store's website, plus its shop or
    menu page when the home page doesn't say. It saves the platform in `store_websites`. When the store isn't
    on Dutchie yet, it links the Dutchie store the site names (embed id or `dispensaryId`), or the Dutchie
    store within 1 mile that matches by potHole's store scoring. If neither, and the site's pages list
    storefront products, it reads them (`?page=N` until a page adds nothing).
  - One menu per store, in `MENU_PRIORITY` order (`src/ingest/save.ts`): Dutchie, Weedmaps, the store's
    website, Leafly (Joseph, 2026-10-17). A Weedmaps refresh skips the menu of a store that has a Dutchie one.
  - Dutchie strains "Indica-Hybrid" and "Sativa-Hybrid" count as Hybrid. Edibles give THC as a percent of the
    package, so the dose is the largest "Nmg" in the name, else that percent of the package weight.
- **Test runs (source stack, 2026-10-16).**
  - Miami, OK box: Dutchie has 1 store (Miami Natural Health). It matched the Weedmaps store; the menu stays
    Weedmaps'.
  - Springfield, MO box: 10 Dutchie stores, none in the database before, 11,621 items. Their websites: 6
    Dutchie embeds, 4 Good Day Farm pages that mention Dutchie, and 1 Dutchie menu link that 404s (Flora Farms
    Springfield's points at another store's site).
  - Northeast Oklahoma box, websites only: 64 stores have a website. 7 were linked to their Dutchie store
    (Flora Farms and Greenlight Joplin, both Main St. Meds, all 3 Mango); their menus stay Weedmaps'. The
    rest: 13 none found, 12 Weedmaps store sites, 12 unreachable (dead domains, 404s, one untrusted
    certificate, one 429), 8 Squarespace, 5 Wix, 3 WordPress, 3 WooCommerce, 1 Jane (Kush Dispensary - Tulsa).
    Mango's sites refuse Node's fetch (403) and answer curl, so the check retries with curl when Node's fetch
    fails or gets a 403. Good Day Farm Joplin mentions Dutchie, but no Dutchie store within a mile matched.
  - Cookies' website (`cookiesmi.com/shop`): 2,584 products read from its pages. Cookies is also on Dutchie,
    as "New Buffalo".

### Reachability from home (minime, 2026-10-16)

Run over SSH on minime (`joe@10.10.10.10`). Its traffic left through the home connection: same exit IP as
the Windows PC, Cloudflare edge ORD, no VPN. One GET per URL, potHole's own User-Agent
(`potHole/0.1 (personal price comparison)`), no cookies, no JavaScript, no retries, 10 s apart. Nothing was
installed or left on minime. Script: `reach.sh` in the session scratchpad (not kept in the project).

| URL | Status | What came back |
|---|---|---|
| Leafly menu, `leafly.com/dispensary-info/nfuze-dispensary/menu` | 200 | **Real page.** `__NEXT_DATA__` with `menuData`: 1,863 items, 18 on the page, 2 deals; `lastMenuUpdate` still 2025-07-16 |
| Dutchie menu, `dutchie.com/dispensary/miami-natural-health` | 403 | **Challenge.** Cloudflare "Just a moment...", header `cf-mitigated: challenge` |
| Jane store page, `iheartjane.com/stores/6908/terrabis-springfield-mo-rec-med/menu` | 200 | **Real page, app shell only.** Title "Jane", about 6 KB, no store data in the HTML (the menu loads in the browser). No challenge |
| Leafly store info pages for the 9 no-menu stores | 200 (all 9) | **Real pages.** Only 3 give a website (next rows) |
| Hippie Joint, `hippiejointdispensary.com` (from Leafly) | none | **Dead.** The domain doesn't exist (no DNS record) |
| Speakeasy on Route 66, `speakeasyonroute66.wixsite.com/home` (from Leafly) | 404 | **Dead.** Wix "Page Not Found" |
| Alternacare (from Leafly) | not requested | Facebook page only |

- The other 6 (Frapp House, Full Tilt, The Cheese, Sticky Palace, Whole Body Wellness, miTs Farmacy) list no
  website on Leafly, and web searches found only directory pages (Leafly, Herb, Joint Commerce's directory).
  So none of the 9 has a store website with a menu to pull.
- Leafly page data for those stores: Full Tilt has GrowFlow as its order partner and `lastMenuUpdate`
  2026-10-16, but `hasMenuItems` is false. The Cheese has OMMPOS (last update 2021-01-22). The rest have no
  menu sync.
- No Oklahoma store on Jane turned up in web searches; Terrabis (Springfield, MO test area) was used.
  Jane's Joplin, MO store is Verts Neighborhood Dispensary (`/stores/4344/...`).

### Step 2 retry from minime: other HTTP clients (2026-10-16, Joseph asked)

Over SSH, with only what minime already has (nothing installed or left behind). One request per line,
potHole's User-Agent, 5 s apart. minime's Cloudflare edge was ORD over HTTP/2 and TLS 1.3, the same as the PC.

| Client on minime | Dutchie GraphQL (`dutchie.com/graphql`) | Dutchie page (`dutchie.com/cities`) | Jane search (`search.iheartjane.com`) |
|---|---|---|---|
| curl 8.18 (OpenSSL), also with `--http1.1` | 403 challenge | 403 challenge | 200 JSON |
| GNU Wget 1.25 | 403 | 403 | 200 JSON |
| Python 3.14 `urllib` | 403 challenge | 403 challenge | 200 JSON |
| Python `requests` 2.32 | 403 challenge | 403 challenge | 200 JSON |
| Perl `LWP::UserAgent` 6.81 | **200 JSON** | **200, real page** | 200 JSON |
| Perl `HTTP::Tiny` 0.088 | **200 JSON** (store search returned Miami Natural Health) | 403 challenge | 200 JSON |

- So on minime, Dutchie's API answers Perl (both clients, IO::Socket::SSL 2.098) and refuses curl, wget and
  Python. On the PC it's the other way round for curl (Windows curl and Git Bash curl get 200).
- Jane's search answers every client on minime. Jane's key was read from the store page during the run and
  not saved.
- These results come from one request each. Cloudflare's decision can change, so a server on minime should
  try the next client when one gets a challenge, and say in the run report which client worked.

### Step 3 checks (2026-10-16, from the PC on the home connection)

Read-only test requests made before building anything, with potHole's User-Agent and a pause between requests.

- **Weedmaps deals feed.** `filter[bounding_radius]` is honored around Miami: 25 mi gave 6 deals, 50 mi 7,
  100 mi 71 (57 stores). `meta.total_deals` gives the count for paging. `listing.id` is the same id potHole
  stores for the Weedmaps store, so deals match stores directly. `expires_in` is seconds to the end of the
  deal's day, so deals are daily. The Miami deals had no `discount` or `price_rule`; the text is in `title`
  and `body` (Flora Farms Joplin had a promo code in `price_rule.codes`).
- **Leafly menu API.** The menu page's own script calls
  `https://consumer-api.leafly.com/api/dispensaries/v1/{slug}/menu_items?skip=N&take=M`. It answers JSON
  from home. `take` 18, 30 and 50 work; 100 and 500 return 400 ("Invalid parameter 'take'"). Ten pages
  3 s apart gave no rate limit. At 50 a page, NFUZE's 1,863 items are 38 pages, about 2 minutes. The HTML
  page's `?page=2` also works (18 items). Items have `variants` (quantity, unit, price, deal), brand,
  category, THC, strain, `medical`, and `stockQuantity`, which was 1 on every NFUZE item (not a real count).
  Menu page deals carry `daysOfWeek`, `endsAt`, `discountType` and `discountAmount`. The page gives
  `dispensary.licenseNumber` (NFUZE `DAAA-C6F0-5PQQ`).
- **Store websites, New Buffalo, MI and Springfield, MO areas.** Weedmaps gave a website for 43 of 52
  stores; one request each. No challenge pages. Two domains don't resolve (`ww.uniqcannabis.com`,
  `refinemi.com`), Levels Niles returned 500. What the sites run on:
  - "Buddy eCommerce" sites (Next.js on Vercel) with `providerSettingsCms.dutchie: true` (10): JARS (both),
    Bloomery, Trap Stars, Gramz, Bowdega, Dispo, Kush E Mart, URB, Trapperz Alley.
  - Dutchie embed, `dutchie.com/api/v2/embedded-menu/{id}.js` (7): Timber, Mint Buchanan, Blow, Mango,
    Cannabis Club, Flora Farms Ozark, Codes Marshfield. The script loads (301 to `api.dutchie.com`, then
    200); the menu it opens is on dutchie.com, which shows the Cloudflare challenge.
  - Built on Dutchie with the menu in the store's own HTML (Dutchie Plus style, 4): House of Dank, King of
    Budz, Cookies (156 prices in the page), DACUT.
  - Mentions Dutchie only (2): Mint New Buffalo (links), PUFF (Dutchie pay-by-bank).
  - Sweed (1): Zen Leaf Buchanan (`media.sweedpos.com`). Weedmaps store (1): HCC (`hcc.wm.store`).
  - No platform seen, WordPress or plain (15): Border Buds, Pure, The Plug, Flower Bowl, Information
    Entropy, High Profile, Vibe (WooCommerce), Elevated Exotics, Primitiv, Good Day Farm (4), Flora Farms
    Springfield, High Society. None used Shopify, Joint Commerce or Hytiva.
- **Jane.** The store page carries its search settings in two JSON blocks, `jane-app-settings`
  (`algoliaAppId` `VFM4X0N23A`, `algoliaUrl` `search.iheartjane.com`) and `jane-app-secrets`
  (`algoliaApiKey`, not copied here). Queries go to `https://search.iheartjane.com/1/indexes/{index}/query`.
  `stores-production` with `aroundLatLng` within 50 mi: Miami, OK has 1 store (The Releaf Center,
  Bentonville, AR); Springfield, MO has 3 (Terrabis, Cassville Dispensary med and rec).
  `menu-products-production` with `filters: store_id = 6908` returned 631 Terrabis products, with
  `price_{half_gram,gram,two_gram,eighth_ounce,quarter_ounce,half_ounce,ounce,each}`, `discounted_price_*`,
  `special_price_*`, `special_title`, brand, kind, `percent_thc`, `lab_results` and `terpenes`.
- **OMMA.** The old "Lists of Licensed Businesses" page now redirects to "OMMA Verify"
  (`https://medportal.omma.ok.gov/s/verify-license-number`), a Salesforce site that builds its page in the
  browser. No downloadable list was found on oklahoma.gov or by web search.
- **OMMA Verify in Chrome (2026-10-16).** The Business tab has one box, "License Number or Business Name",
  with no type filter and no export. Searching `DAAA` (every dispensary license starts with it) lists 4,850
  dispensary licenses, active, expired, cancelled and suspended alike, 20 a page (243 pages): license
  number, business name, type, status, expiration date. Each row's "View" opens License Details: DBA name,
  physical address, phone, email, hours of operation and status. So the whole list is there, but only one
  license at a time.
- **How potHole looks a license up** (`src/ingest/omma.ts`). The page's search is one Salesforce call:
  POST `https://medportal.omma.ok.gov/s/sfsites/aura?r=1&aura.ApexAction.execute=1`, form fields `message`
  (Apex `OMMA_VerifyLicenseNumberController.getBusinessLicenses` with `searchString`, `offsetSize`,
  `pageSize`), `aura.context` (needs `fwuid` and the app version, both read from the page each run),
  `aura.pageURI` and `aura.token: null`. It answers Node with no bot check. Each record has
  `licenseNumber`, `licenseStatus`, `licenseType`, `legalEntityName`, `tradeName`, `physicalAddress`
  (unless `addressDisclosure` is false), `telephoneNumber`, `hoursOfOperation`, `expirationDate` and
  `email` (not saved). The same call with `searchString` `DAAA` and paging would list every dispensary.
- **First check, 2026-10-16:** 143 Oklahoma license numbers: 126 Active, 8 Active - Renewal Pending, 5
  Expired, 3 Suspended (both Bodega Boyz stores among them), 1 not found (RedEye 420). NFUZE is Active
  but its expiry date, 2026-09-27, has passed. A flag can also mean the app lists an old license number.

### Node's fetch and Cloudflare (2026-10-16)

potHole's server and the Windows app fetch with Node's built-in `fetch`. From the home connection,
Cloudflare treats Node differently from curl and Python, so a site that "loads from home" with curl can
still block potHole. Same User-Agent and headers each time; the difference is the client itself.

| Request | curl / Python | Node `fetch` |
|---|---|---|
| Leafly menu page, `leafly.com/dispensary-info/{slug}/menu` | 200, real page | 403, Cloudflare challenge (`cf-mitigated: challenge`) |
| Leafly city pages | 200 | 200 |
| Leafly JSON API, `consumer-api.leafly.com/api/dispensaries/v1/{slug}`, `/deals`, `/menu_items` | 200 | 200 |
| Jane store page, `iheartjane.com/stores/{id}/{slug}` | 200 | 200 |
| Jane homepage and `/dispensaries/...` directory pages | not tried | 403, "Attention Required! \| Cloudflare" |
| Jane search, `search.iheartjane.com/1/indexes/.../query` | 200, JSON | 403, "Attention Required! \| Cloudflare" |
| Dutchie `dutchie.com/cities` and `/dispensary/miami-natural-health` | 200 from the PC (Windows curl; minime's Linux curl got the challenge in Step 2) | 403, "Attention Required! \| Cloudflare" |
| Dutchie GraphQL, `dutchie.com/graphql` and `api.dutchie.com/graphql` | 200, JSON (Git Bash curl and Windows' own curl) | 403, Cloudflare page |

- So potHole reads Leafly through the JSON API only. `/api/dispensaries/v1/{slug}` gives `lastMenuUpdate`,
  `licenseNumber`, `website`, `hasMenuItems`; `/deals` gives the store's deals (`daysOfWeek`, `endsAt`,
  `discountType`, `discountAmount`, `isMedical`, `isRecreational`).
- Dutchie's pages are an app shell; the city list and menus load in the browser from Dutchie's GraphQL.
  potHole reads Dutchie's GraphQL API through curl (2026-10-16; see "Dutchie" above).
- Jane's search can't be used from potHole's server as it is. Not tried: the phone app's CapacitorHttp
  (Android's own HTTP client), and Algolia's own host for Jane's app id.

## Miami, OK price comparison (2026-10-14, 21 stores within 15 mi)

- Menus: 11 stores on Weedmaps, Miami Natural Health also on Dutchie, NFUZE only on Leafly. 9 stores have no
  menu on any app: Alternacare, Frapp House, Full Tilt, The Cheese, Hippie Joint, Speakeasy, Sticky Palace,
  Whole Body Wellness, miTs Farmacy.
- Medians / cheapest (shake, trim and ground left out; flagged prices left out of Weedmaps):

| Item | Weedmaps, 11 stores | Dutchie, Miami Natural Health (shown) | Leafly, NFUZE (stale) |
|---|---|---|---|
| 1g cart | $7.00 / $3.85 | $4.95 / $3.95 | $15 / $7 |
| 2g cart | $17.17 / $11.95 | $12.95 / $11.95 | $30 / $7 |
| 1g disposable | $27.95 / $8.86 | $21.95 / $6.95 | $25 / $16 |
| 2g disposable | $20 / $11.16 | $19 / $14.95 | $25 / $20 |
| Flower 3.5g | $16 / $7.48 | $23.95 / $10 | $20 / $6 |
| Flower 28g | $79.95 / $17.72 | $99.95 / $44.95 | $75 / $25 |
| Live resin 1g | $8.58 / $5 | $6.95 / $6.95 | $12 / $8 |
| Live rosin 1g | $33.95 / $16 | $40.95 / $20.95 | $50 / $50 |
| Diamonds 1g | $10 / $7 | none at 1g | $28 (one) |
| Live resin bulk, per g | $6.85 / $2.86 | $8.56 | $7.14 / $3.57 |
| Live rosin bulk, per g | $30.61 / $20.74 | $27.24 / $21.43 | none |
| Diamonds bulk, per g | $9.70 / $3.21 | $9.70 | $8.57 |

- Miami Natural Health, Dutchie vs Weedmaps: Dutchie hides 724 of 1,425 size options (637 have 1 to 5 in
  stock). Weedmaps lists 1,683 items in these categories against Dutchie's 1,328, so it likely shows
  sold-out items. About 60% of Dutchie's shown items matched a Weedmaps item by name, mostly at the same
  price (Craft Kings 1g carts: $4.95 Dutchie, $2.95 Weedmaps). Medical and recreational prices are the same.

### Deals by app (no deal appeared on two apps)

- **Weedmaps deals feed:** Green Culture (October deals, new patients 10% off), Koli ($10 shake, $45 ounce,
  1G tank $6 or 28/$135, 28g baller jar $42), Humboldt (Dime Deal Friday buy 2 get 1), Bodega Boyz
  (first-time $5 item), SoonerGlue (SGO 1g carts $8, 16/$100, 28/$150; SG 1g live resin $7, 7/$35, 28/$120;
  2g LQD disposables $16 or 14/$210).
- **What potHole's store-text parser gets for those stores:** Koli's veteran, senior and first-time deals, Humboldt's first-time deal,
  SoonerGlue "20% off all non-sale items", Bodega Boyz loyalty noise, nothing for Green Culture.
- **Dutchie (Miami Natural Health):** 15 specials. Mix-and-match flower bundles (Exotic, Top, Plus and Mid
  shelf: 2, 4 or 8 eighths, or 2 half ounces), Cure Injoy 2g disposables 3/$49.95 or 14/$229.95, 15% off
  Oklafornia flower.
- **Leafly (NFUZE):** "Flower Pre rolls 5/$20" and 20% off for new patients.

## Checked on 2026-10-15 and working

- Type check, lint and production build clean; 22 API routes; no browser console errors.
- Schema applies to a fresh database, twice, and upgrades an existing one.
- Bad requests get 400 messages (non-JSON body, two-point polygon, unknown state).
- "1/2 oz", "1/4 oz", "1/8 oz" read as 14, 7 and 3.5 g. Menu saves are batched.
- Search, free-text search, drive-time search, nearest stores, trips in Oklahoma, `/api/v1/search` in
  JSON and CSV, and every GET route returned correct results.
