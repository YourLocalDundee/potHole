# TheoV823/cannabis-price-index

https://github.com/TheoV823/cannabis-price-index · SQL (BigQuery) + docs · MIT · last commit 2026-04-07

The method behind CannabisDealsUS's weekly Cannabis Price Index: how prices in each product subcategory move compared with a fixed starting week.

## Features in the README and docs
- **Collect.** A weekly snapshot of online retailer products: name, category, regular price, sale price and effective price.
- **Aggregate.** Grouped by (category, subcategory): product count, average effective price, average regular price, average sale price, discount rate (share of products on sale) and discount depth (average % off among sale items).
- **Index.** index = this week's average price ÷ the baseline week's average × 100, with a fixed baseline of 2025-12-08. 100 means unchanged.
- **Exclusions.** Hemp, wellness, uncategorized and $0 items are left out.
- **Stated limits.** Online prices only, not transactions, no state breakdown, and survivorship bias.
- **Sample data.** A sample week CSV and SQL that ports to Postgres or DuckDB. The full data is on Zenodo and the site.
- **Chart.** A suggested line chart per subcategory over time.

## Features found only in the code
- **One SQL file, three steps.** Temp weekly aggregate, then the baseline, then a join to compute the index. It uses conditional aggregates such as `COUNTIF(discount_pct > 0)`.
- **Scope.** The methodology says it covers the "online cannabis accessories and CBD market". So this is mostly not state-licensed dispensary menus, despite the name.
