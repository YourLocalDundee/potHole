# sarmis500-web/cannabis-price-index

https://github.com/sarmis500-web/cannabis-price-index · CSV dataset · CC BY 4.0 · last commit 2026-08-29

The open dataset from WeedBuddy, a working price-comparison app for 1,239 licensed rec dispensaries in MI, AZ, OH, CO, MD, CA and NV (about 1 million live listings). It publishes only state and city medians, no per-store data. It is the closest real product to potHole found in this search.

## Features in the README
- **Monthly snapshots kept forever** under `data/YYYY-MM/`, with a stable `data/latest/` copy.
- **`state_medians.csv`.** Median eighth, median whole-flower ounce, cheapest ounce and the city it was in, stores tracked, sample size, live listings, and `observed_from`/`observed_to` (the actual days prices were seen).
- **`city_medians.csv`.** Median eighth per city, with at least 15 prices.
- **`ounce_grades.csv`.** Ounce medians split by the grade the store itself labels: whole flower, shake/trim, smalls/popcorn, infused bud.
- **Methodology.**
  - Medians, not averages.
  - Plausibility bounds: an eighth must be $8–120 and an ounce $5–500.
  - Minimum samples: 50 per state, 15 per city, 20 for ounces.
  - Flower only, because vapes, edibles and concentrates aren't comparable across states.
  - Prices are before tax.
- **Dated methodology change log.** Each change is logged with its effect on published numbers so method changes can be told apart from market moves. Examples: the ounce-grade split, and a re-collection that paged menus to completion and raised listing counts 5–21%. It also warns that Arizona's ounce prices are "barbell" shaped, so its median is unstable.
- **Headline finding.** An eighth in Ohio costs about 1.9× Michigan's, two hours apart. This kind of cross-border gap is exactly what potHole's state lock is about.
- **About WeedBuddy.** Searches every dispensary at once, ranks by actual price, shows lab (COA) terpene data, and has no pay-to-play placement.

## Features found only in the repo contents
- Same-month folders exist in both `2026-08` and `2026-08-01` forms (the snapshot naming changed mid-stream).
- The README sections are generated (COVERAGE/LATEST/HEADLINE markers), so the README is rebuilt from data on each release.
