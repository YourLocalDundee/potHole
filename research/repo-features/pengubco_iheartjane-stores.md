# pengubco/iheartjane-stores

https://github.com/pengubco/iheartjane-stores · Node.js + Playwright · last commit 2025-07-07

Enumerates every Jane store by numeric ID and reports how many are active, by state.

## Features in the README
- **Store download.** Fetches Jane store records by ID range (1 to 6000) with Playwright driving Brave.
- **Parallel runs.** Chunks of IDs run as separate processes (`--chunk-size`, `--max-concurrent`).
- **Single-store or range mode.** `--store`, or `--start`/`--end`.
- **Output.** Saves JSON, plus optional HTML (`--save-html`) and PNG screenshots (`--save-png`), into an output folder of your choice.
- **Analysis report.** Counts inactive stores (0 products), active rec stores, active medical stores and active stores by state.
- **July 2025 results.** 5,927 store IDs: 2,656 active, 1,416 rec, 1,240 medical, across 41 states and provinces. California is the largest. Oklahoma shows only 10 active Jane stores and Missouri 33.

## Features found only in the code
- **Endpoint.** It reads `iheartjane.com/api/v1/stores/<id>`, which returns JSON for one store.
- **Skipping bad results.** 404s are not saved, and empty or non-JSON responses are rejected before saving.
- **Run statistics.** Per-chunk progress with percent done and elapsed time, plus a tally of HTTP status codes and lists of successful and failed IDs at the end.
- **Fields used in the analysis.** id, name, city, state, product_count, recreational and medical flags.
