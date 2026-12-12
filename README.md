# potHole

potHole compares dispensary menu prices across an area you pick on a map. You drop a pin or draw any shape, set how far you're willing to drive, and lock the search to one state so nothing across a state line shows up. It pulls menus from Dutchie, Weedmaps, Jane and Leafly into one place, shows the cheapest prices and deals, and plans a trip to the stores with drive times.

It's a personal project I started because I travel a lot and have to buy in whatever state I'm in. It only compares prices. It never takes orders or payments.

It runs on my home server at [pothole.minijoe.dev](https://pothole.minijoe.dev).

## How it's built

The core is written in Rust. My home server runs the Rust services that fetch and store the menus, and the Android app runs the same Rust search code on the phone.

| Part | Language | What it does |
|---|---|---|
| `rs/crates/` | Rust | The shared core: data model, menu normalizing, the four menu sources, networking, the LMDB store, packed state files, search, trips and routing, and the FFI layer the phone calls |
| `rs/bins/fetcherd` | Rust | The server's refresh schedule, daily backups, daily accuracy checks against stores' own websites, and the daily price trend |
| `rs/bins/packd` | Rust | Packs each state's menus into a zstd-compressed file, plus small delta files so phones only download what changed |
| `rs/bins/webd` | Rust | A browser version for phones that can't install the Android app, running the app's own search on the same state files |
| `rs/bins/pothole-cli` | Rust | Command-line tools for single refreshes, checks and rebuilds |
| `rs/android/` | Kotlin | The Android app, which loads the Rust core as `libpothole.so` |
| `src/` | TypeScript | The original Next.js web app and server, written before the Rust rewrite |
| `ios/` | Swift | An iOS app, started |
| `desktop/` | Electron | A desktop wrapper |

By the numbers, there are about 33,600 lines of Rust, 16,800 of TypeScript, 5,200 of Kotlin and 700 of Swift.

## Features

- **Pick any area.** Drop a pin, draw a shape corner by corner or freehand, or search a city, address or ZIP code.
- **Drive distance and state lock.** Set how far out to look and keep results inside one state.
- **Every result, not a page of them.** A search returns every matching item in the area, even a whole state.
- **Fast on the phone.** A 25-mile search around Tulsa takes about 25 to 50 milliseconds in my emulator tests.
- **Works offline.** Areas can be kept on the phone for trips with no signal, and if the server is down the phone fetches menus itself.
- **Trips.** Add items from several stores, plan the route, and track what each trip cost and saved.
- **Saved searches and price alerts**, with daily or weekly digests.
- **Reports.** A daily price trend by category for the whole US or one state, compared with an open price dataset, plus typical prices by state and city.
- **Accuracy checks.** Menus are checked daily against stores' own websites, and the results show on the Data screen.
- **Private profiles.** There are no accounts. Each phone or browser keeps its own saved searches, cart and trips on the device.

## Data sources

- Menus come from Dutchie, Weedmaps, Jane and Leafly.
- Maps come from OpenFreeMap.
- Place search uses Photon (komoot) and Zippopotam.us.
- Drive times and routes come from Valhalla.

## Docs

- [HANDOFF.md](HANDOFF.md) has the full history, the plans (including the Rust rewrite plan) and research notes on other projects.
- [NEXT-STEPS.md](NEXT-STEPS.md) lists what's waiting on a decision.

## Author

Joseph Medeiros, [github.com/YourLocalDundee](https://github.com/YourLocalDundee)
