# neostoic/wm-browser

https://github.com/neostoic/wm-browser · PHP (Laravel 5, Elasticsearch client) · last commit 2016-01-05

An unfinished 2016 Laravel app that queried Weedmaps' search server directly for listings in a map box.

## Features in the README
- The README is the default Laravel README. It describes nothing about this app.

## Features found only in the code
- **One endpoint, `POST /api/list`.** Meant to take lat and long. The parameter check is written backwards, so it rejects requests that *do* have them.
- **Query to Weedmaps' Elasticsearch server** at the time (`search-prod.weedmaps.com:9201`, index `weedmaps`).
  - Filter: a fixed map box around San Diego, published listings only.
  - Sort: paid package level first, then featured order, then ranking.
- **Models** for dispensary and delivery listing types (Elasticquent).
- The repo has `vendor/` committed. There are no other features.

## What matters for potHole
- **Weedmaps' own listing order puts paid placement first.** potHole should sort by price or distance only, and could show a "featured/paid" tag if a source provides one.
- The 2016 endpoint is long gone. Nothing else here is usable.
