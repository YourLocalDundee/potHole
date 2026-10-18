# Leaflet/Leaflet.draw

https://github.com/Leaflet/Leaflet.draw · JavaScript (Leaflet plugin) · MIT · last commit 2024-07-09

The standard drawing and editing toolbar for Leaflet maps.

## Features in the README
- **Drawing tools.** Polyline, polygon, rectangle, circle, circle marker and marker.
- **Edit toolbar.** Edit and delete shapes in a feature group.
- **Polygon options.** Block self-crossing polygons (`allowIntersection: false`) with an error color and message.
- **Per-tool settings.** Style each tool, turn tools off, use custom marker icons, and change options later with `setDrawingOptions`.
- **Text.** All text is in `L.drawLocal`, so it can be translated.
- **Events.** For example `draw:created`.

## Features found only in the code
- **Measurements while drawing.** Line length and polygon area are shown in tooltips, in metric, imperial feet/yards or nautical miles, with set precision. Circles show their radius.
- **Drawing helpers.** Dashed guide lines toward the cursor. `deleteLastVertex` (undo one point), `completeShape`, and `repeatMode` to keep drawing the same kind of shape.
- **Self-crossing checks.** `LineUtil.Intersect`, `Polyline.Intersect` and `Polygon.Intersect`.
- **Geometry helpers.** Geodesic area and readable distance and area strings.
- **Touch support** for drawing on phones.
- **Edit handlers** for every shape type, including resizing circles and rectangles.
- **Comparison with potHole.** potHole uses terra-draw on MapLibre instead. The ideas worth copying are blocking self-crossing shapes, showing area and radius while drawing, and undoing the last point.
