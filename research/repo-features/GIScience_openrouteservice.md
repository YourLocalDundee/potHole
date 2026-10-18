# GIScience/openrouteservice

https://github.com/GIScience/openrouteservice · Java (forked GraphHopper 4.0) · GPL-3.0 · last commit 2026-10-14

A routing server on OpenStreetMap data from HeiGIT (Heidelberg). Use it through the free hosted API with a key, or run it yourself in Docker.

## Features in the README
- **Directions** for several travel modes.
- **Isochrones.** Areas you can reach within a time or distance from one or more points.
- **Matrix.** Travel time and distance tables, one-to-many, many-to-one or many-to-many.
- **Snapping** coordinates to the road network.
- **Graph export.**
- **Health and status endpoints,** only on a self-hosted instance.
- **The hosted API also offers** a POI service, an elevation service, a Pelias geocoder and VROOM route optimization (separate projects).
- **Demo map site and API playground.** Sign up for a free key.
- **Docker install.** Create data folders, download the release docker-compose, `docker compose up -d`. It starts with a Heidelberg test map. Endpoints are under `localhost:8080/ors/v2/…`.
- **Translations** of turn-by-turn instructions.

## Features found only in the code and docs
- **Profiles.** driving-car, driving-hgv (trucks), cycling-regular/road/mountain/electric, foot-walking, foot-hiking, wheelchair.
- **Isochrone options.** A set interval or an exact list of ranges, by time or distance. Takes the same profile options as directions. Returns GeoJSON polygons.
- **Routing options.**
  - `avoid_features` (ferries, tollways, steps, …).
  - `avoid_polygons`: never route through a given area.
  - `avoid_borders` (all, or only controlled borders) and `avoid_countries`.
  - Round trip, vehicle type, and profile weightings/restrictions.
- **Directions extras.** Custom models, extra info per road segment (surface, road type, steepness, tollways), route attributes, instruction types, encoded geometry.
- **Engine configuration.** Graph builds and storage, tag filtering, travel speeds per road type, country list, CORS, logging, and a graph repository client to download pre-built graphs.
- **API benchmarks and integration tests.**

## What matters for potHole
- **"Travel distance by drive time" (in potHole's FEATURES.md as Not started).** The isochrones endpoint returns the drive-time polygon to use as the search area in place of the straight-line buffer. potHole would then intersect it with the state as it does now.
- **Matrix endpoint** to show real drive minutes to each store in the results, instead of straight-line miles.
- **`avoid_polygons`** could keep a route from leaving the state, using everything outside the locked state as the avoid area. This matters for the "don't cross state lines" rule (for example on a route between two in-state stores).
- **Self-host for no per-call cost,** or use the free hosted key (rate limited) to start.
