# jdula02/gassaver

https://github.com/jdula02/gassaver · TypeScript (Next.js 16, Leaflet) · MIT · last commit 2026-07-26

A map of nearby gas stations colored by price, where every price says where it came from and how old it is.

## Features in the README
- **Map.** Full-screen Leaflet + OpenStreetMap map centered on the user's location, or a fallback city if location is declined.
- **Station locations** pulled live from OpenStreetMap's Overpass API.
- **Pins colored green to red** by price for the selected fuel grade.
- **Grade selector.** Regular, Midgrade, Premium or Diesel. Changing it recolors the pins and re-sorts the list.
- **Cheapest-first list,** a price legend and a popup per station.
- **Crowd price reports.** A user reports the pump price they see and it becomes the shown price right away.
- **Regional averages** from the U.S. EIA so prices vary by location.
- **Double-check links.** GasBuddy and Google Maps links per station, plus a source and freshness badge on every number.
- **Labeled "waterfall" of price sources.** Fresh crowd report, then live (Zyla API, on demand), then EIA regional average, then a seeded estimate. Each layer has its own badge.
- **Works with no API keys.** Prices fall back to "Estimated". Adding free keys turns the better layers on.
- **Roadmap.** ZIP-from-location to switch on live prices, caching and a mirror for Overpass, a "cheapest nearby" alert, Redis or SQLite instead of a JSON file, and dimming low-trust prices.

## Features found only in the code
- **Confidence score on every price.** Fresh crowd report 0.95, live 0.85, stale crowd report 0.50, regional 0.40, estimate 0.20. A crowd report counts as fresh for 24 hours.
- **Report validation.** Reported prices must be between $0.50 and $15. Live prices outside that range are thrown away.
- **Station search limits.** `GET /api/stations` takes lat, lng, `radiusMiles` (default 5, clamped to 1–25) and a fuel filter, and returns at most 60 stations.
- **Caching.** EIA averages cached about a week, live prices about 4 hours, with a 15-second fetch timeout. If a source fails, a stale cached value is served instead of nothing.
- **Location to price region without a geocoder.** Nearest of 10 metro centers within about 35 miles, then state bounding boxes, then broad regions, then the national average. The code admits the rectangle boxes can pick the wrong state near a border.
- **Seeded estimates.** Fake but stable prices per station from a hash of its id (midgrade about +$0.35, premium about +$0.70, diesel at about 60% of stations).
- **"2m ago" freshness labels** that tick forward on a timer without refetching.
- **Price updates in place.** A crowd report or a live check updates one station's price and badge without reloading the list.
- **Gray pin** for stations with no price for the chosen grade.

## What matters for potHole
- **Source and age on every price.** Show where each price came from (Weedmaps, Leafly, store site, user report) and when it was fetched.
- **Green-to-red pins** by price per gram for the current filter.
- **User price reports** that override a stale menu price until it ages out.
- **A confidence score** that ranks sources when two disagree.
- **A "check it yourself" link** to the store's real menu page next to every price.
