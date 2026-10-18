# traffordDataLab/leaflet.reachability

https://github.com/traffordDataLab/leaflet.reachability · JavaScript (Leaflet plugin) · last commit 2026-08-13

A Leaflet control that draws "how far can I get" areas by travel time or road distance, using the openrouteservice isochrones API.

## Features in the README
- **Click to measure.** Click the map to get the area reachable within a time (minutes) or distance (m, km or miles) by road.
- **Travel modes.** Car, cycling, walking and wheelchair on four buttons. Each button can map to any openrouteservice profile: driving-car, driving-hgv, cycling (regular/road/mountain/electric), foot-walking, foot-hiking or wheelchair.
- **Ranges.** A preset max and interval, or a custom list of up to 10 values. An "intervals" checkbox draws nested rings for each step up to the chosen value.
- **Extra data per area.** Optional area size, "reach factor" (the reachable area compared with a straight-line circle) and an estimated population inside it.
- **Smoothing** to simplify the shapes (0–100).
- **Several areas at once.** Draw multiple areas, delete them, and show origin markers.
- **Customization.** Full styling and icon options, and hooks for click, hover and style.
- **Events.** Draw, delete, API call start/end, displayed, no data and error.
- **Results available to code.** `isolinesGroup` (all areas) and `latestIsolines` (the newest).
- **Requirements.** A free openrouteservice API key. Versions before 2.0.2 stop working on 24 Aug 2026.
- **Articles.** The authors explain why road-network distance beats straight-line distance for reachability.

## Features found only in the code
- **Size.** A single-file plugin (`leaflet.reachability.js`) plus CSS.
- **Built-in limit.** The control enforces openrouteservice's 10-isochrones-per-call limit, so a range list longer than 10 errors out.
- **For potHole.** This is the "drive time instead of miles" feature. The same openrouteservice API (or a self-hosted openrouteservice, Valhalla or OSRM) would return the polygon to use as the search area.
