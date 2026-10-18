# Project-OSRM/osrm-backend

https://github.com/Project-OSRM/osrm-backend · C++20 (Lua profiles, Node wrapper) · BSD-2 · last commit 2026-10-12

A fast self-hosted routing engine on OpenStreetMap data, with an HTTP API, a C++ library and a Node wrapper.

## Features in the README
- **Nearest.** Snap a point to the nearest road.
- **Route.** Fastest route between points.
- **Table.** Drive time or distance between every pair of points.
- **Match.** Snap a noisy GPS track to roads.
- **Trip.** Traveling-salesman order for several stops (greedy).
- **Tile.** Vector tiles with routing data.
- **Two preprocessing pipelines.** Multi-Level Dijkstra (recommended) or Contraction Hierarchies (better for very large tables).
- **Docker images.** Download a state extract from Geofabrik, then run extract, partition, customize and routed. A demo server and an optional web frontend are available.
- **Build from source** with vcpkg and CMake.

## Features found only in the code and docs
- **Profiles in Lua.** Car, bicycle, foot, and foot-area. Car can exclude toll, motorway or ferry roads per request (`exclude=`).
- **Request options.** Bearings, search radius per point, approach side of the road, snapping mode, POST with a JSON body.
- **Table options.**
  - Durations, distances or both.
  - `fallback_speed`: when no route exists, estimate from straight-line distance at a given speed.
  - `scale_factor` to stretch durations (for example for traffic).
- **Route extras.** Per-segment annotations (distance, duration, speed, nodes), turn-by-turn steps with lanes and intersections, alternatives.
- **No isochrone endpoint.** Unlike openrouteservice and Valhalla, OSRM has no isochrones, so a drive-time area would have to be built from Table results.

## What matters for potHole
- **Table service.** Gives real drive minutes from the user's pin to every store in the results in one call, which is a "minutes away" column.
- **Trip service.** "Best order to visit these 3 stores", useful for a multi-store shopping plan.
- **Oklahoma extract.** A Geofabrik Oklahoma extract is small enough to self-host cheaply.
