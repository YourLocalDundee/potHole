# routingpy/routingpy

https://github.com/routingpy/routingpy · Python · Apache-2.0 · last commit 2026-09-01

One Python client for many routing services: directions, reachable-area polygons (isochrones) and travel-time tables.

## Features in the README
- **Services supported.** Mapbox/OSRM, openrouteservice, Google Maps, GraphHopper, OpenTripPlanner v2, local Valhalla, local OSRM and IGN.
- **Three main calls.** `directions` (A to B by car, bike, foot, transit or truck), `isochrones` (area reachable within a time or distance) and `matrix` (N×M travel-time/distance table).
- **Same basic arguments for every service.** Locations, profile, intervals and interval type. Each service's own extra options keep their original names.
- **The README warns that results differ by provider**, because the underlying map data and algorithms differ.
- **Install and support.** pip or uv, tested on Python 3.9–3.14 and PyPy, with Binder example notebooks.

## Features found only in the code
- **Valhalla-only calls.**
  - `raster`: an isochrone image with a max travel time.
  - `expansion`: the road edges explored while computing an isochrone, with distance, duration, cost and status per edge.
  - `trace_attributes`: snap a GPS track to roads and return road attributes.
- **Optimized routes** (`optimized.py`).
- **HTTP client options.** User-Agent, timeout, retry timeout, automatic retry while over the query limit, an option to skip API errors, and pass-through requests options (proxies, headers).
- **Coordinate format conversions.**
- **For potHole.** This is the drop-in way to turn "willing to drive 30 minutes" into a polygon. Call `isochrones` on a self-hosted Valhalla or OSRM (free, no per-call cost) or on openrouteservice (free key, rate limited), and pass the polygon to potHole's search as the area.
