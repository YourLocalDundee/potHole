# Turfjs/turf

https://github.com/Turfjs/turf · TypeScript/JavaScript · MIT · last commit 2026-09-30

A modular spatial-analysis library for GeoJSON that runs in the browser or in Node.

## Features in the README
- **Spatial operations, GeoJSON helper functions, and data classification and statistics.**
- **Runs client-side or server-side.** Node is supported, Deno and Bun are not official. There's a browser bundle.
- **Docs and examples** at turfjs.org.

## Features found only in the code (115 packages)
- **Measuring.** Distance, length, area, bearing, rhumb distance/bearing, destination point, midpoint, along a line, angle.
- **Shapes.** Circle, ellipse, sector, line arc, bbox polygon, square, envelope, convex hull, concave hull.
- **Buffer** (grow a shape by a distance).
- **Overlay.** Union, intersect, difference, dissolve, mask, bbox clip.
- **True/false tests.** Point in polygon, contains, within, intersects, crosses, overlaps, touches, disjoint, equal, valid, clockwise, concave.
- **Fixes.** Kinks (find self-crossings), unkink polygon, clean coords, rewind, truncate, simplify, polygon smooth.
- **Nearest.** Nearest point, nearest point on a line, point-to-line distance, point-to-polygon distance, points within a polygon.
- **Grids and clustering.** Hex, square, point and triangle grids, DBSCAN and k-means clusters, TIN, Voronoi.
- **Center and statistics.** Center, centroid, center of mass, center mean/median, standard deviational ellipse, Moran's I, nearest neighbor analysis, quadrat analysis.
- **Interpolation.** Interpolate, isolines, isobands.
- **Lines.** Great circle, bezier spline, line offset, line slice, line split, line chunk, line intersect, line overlap, shortest path, polygonize, polygon to line, line to polygon.
- **Transforms.** Rotate, scale, translate, flip, projection (WGS84 / web mercator).
- **Helpers.** Tag points with polygon properties, collect, combine, explode, flatten, sample, random, an R-tree spatial index (`geojson-rbush`).

## What matters for potHole
- **Show the buffered search area on the map while the user drags the travel slider,** without a server round trip (`buffer`, then `intersect` with the state outline). PostGIS stays the source of truth for the actual search.
- **Check the drawn blob for self-crossings** (`kinks`, `unkink-polygon`) before sending it.
- **Clustering** to group store pins when zoomed out.
