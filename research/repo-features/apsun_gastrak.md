# apsun/gastrak

https://github.com/apsun/gastrak · Go + plain JavaScript (Leaflet, uPlot) · WTFPL · last commit 2025-02-21

Scrapes Costco gas prices near a set location on a schedule and shows them on a map with a price history chart.

## Features in the README
- **Scrape Costco gas prices** around a latitude/longitude set in `config`.
- **Run on cron.**
- **Map** using OpenStreetMap.

## Features found only in the code
- **Source.** Costco's own warehouse lookup (`costco.com/AjaxWarehouseBrowseLookupView`). Saves regular, premium and diesel prices plus warehouse name, id and coordinates. 0 means the grade isn't sold there.
- **Several search points.** `LOCATIONS` in `config` can hold more than one lat/lng, and results are combined.
- **Snapshots.** Every run is saved as a dated CSV (`history/YYYY/YYYYMMDD_HHMMSS.csv`). `current.csv` points to the newest one, and every run is also added to a SQLite history table.
- **History endpoint** (`/history`). Filter by station name and grade. Output as CSV, JSON, a time series, or a transposed time series for charting.
- **Map pins** with the regular price. Clicking the price opens a history chart (uPlot) for that station.
- **Navigation link per pin** that opens the phone's own maps app (Google Navigation on Android, Apple Maps on iPhone, Google Maps elsewhere).

## What matters for potHole
- **Price history chart per product at a store,** opened from the map or results.
- **"Navigate" link** that opens the phone's own maps app.
- **Keep every snapshot with its time,** and a current pointer.
