# valhalla/valhalla

https://github.com/valhalla/valhalla · C++ (Python and Node bindings) · MIT · last commit 2026-10-13

An open-source routing engine on OpenStreetMap data with routes, travel-time matrices, isochrones, elevation, map matching and trip optimization.

## Features in the README
- **Services.** Routing, time + distance matrix, isochrones, elevation sampling, map matching, tour optimization (traveling salesman).
- **Tiled road data.** Small memory use, offline routing, regional extracts and partial updates.
- **Costing at request time** through plugins, which allows custom costs and alternate routes.
- **Multi-modal and time-based routes** (car, walk, bike, transit, arrive-by time).
- **Directions text** that can be customized by region and language.
- **Public demo server** (full planet, FOSSGIS) with a fair-use rate limit. Apps for end users are asked to send an `X-Client-Id` header and announce themselves.
- **Install.** Docker images, the Python package `pyvalhalla` (includes the command-line tools), and the Node package `@valhallajs/valhallajs`.
- **Modules.** Midgard, Baldr, Sif, Skadi, Mjolnir, Loki, Meili, Thor, Odin, Tyr.
- **Rules for AI-assisted pull requests.**

## Features found only in the code and docs
- **API endpoints.** route, optimized route, matrix, isochrone, expansion, locate, map matching (trace), elevation, status, tile, plus OpenAPI and protobuf output.
- **Isochrone options.**
  - Up to 4 contours by minutes or km, each with a color.
  - Return polygons instead of lines.
  - `denoise` drops small islands.
  - `generalize` simplifies the shape (in meters).
  - `show_locations`.
  - `reverse`: the area from which people can reach a point within X minutes.
  - `date_time` for departure or arrival.
- **Matrix options.**
  - `matrix_locations` returns only the closest N of the targets.
  - `expansion_max_distance` marks pairs beyond a distance as unreachable.
  - Shape output and verbose/compact formats.
- **Route options.**
  - `exclude_polygons`: avoid roads crossing given areas.
  - Search filters: exclude tunnels, bridges, tolls, ferries, ramps, closures, and min/max road class.
  - `country_crossing_penalty` and `country_crossing_cost`.
  - Many penalties and factors per costing.
- **Costing types.** auto, bicycle, pedestrian, motor_scooter, motorcycle, truck, bus, taxi, multimodal and more.

## What matters for potHole
- **Isochrones for "drive time" search areas.**
  - `denoise=1` keeps one clean polygon.
  - `generalize` keeps it small before the PostGIS intersection with the state.
  - `reverse` isn't needed, since the user is driving out.
- **Matrix with `matrix_locations`** gives drive minutes to the closest N stores in one call.
- **`exclude_polygons`** can keep routes inside the locked state, like openrouteservice's `avoid_polygons`.
- **Free demo server for testing** (with the client-id header). Self-host an Oklahoma extract in Docker for real use.
