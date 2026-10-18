# Wildhoney/Leaflet.FreeDraw

https://github.com/Wildhoney/Leaflet.FreeDraw · JavaScript (Leaflet plugin, Clipper) · MIT · last commit 2025-05-08

Freehand "draw a blob" search areas for Leaflet maps, like the draw-your-own-area search on property sites.

## Features in the README
- **Drawing.** Draw shapes freehand with the mouse or touch.
- **Shape cleanup.** Concave-hull fitting, merging of overlapping shapes, and simplifying.
- **Editing.** Add edges and drag existing shapes.
- **Modes as flags.** CREATE, EDIT, DELETE, APPEND, ALL or NONE, combinable (e.g. `CREATE | EDIT`) and changeable at any time.
- **Options.**
  - `smoothFactor`, `simplifyFactor` and `elbowDistance` (when a drag adds or removes an edge).
  - `mergePolygons` and `concavePolygon`.
  - `maximumPolygons`, which is useful for "one search area at a time".
  - `leaveModeAfterCreate` and `notifyAfterEditExit`.
  - `strokeWidth`.
- **Event with the shape's points.** A `markers` event fires with the lat/lng list and the event type (create, edit, ...) so the app can run its search.
- **Mode CSS classes.** `mode-create`, `mode-edit`, ... are set on the map so the cursor can change.
- **Methods.** `create` (from coordinates), `remove`, `clear`, `mode`, `cancel` (e.g. on Escape), `size` and `all`.
- **Install.** npm and Bower packages, plus a JSFiddle.

## Features found only in the code
- **Helper modules.** Concave hull, edges, mode flags, layer, merge, polygon and simplify, using the Clipper library for clean polygons.
- **Programmatic shapes.** Shapes made with `create` skip the concave step by default.
- **Comparison with potHole.** potHole's map (MapLibre + terra-draw) already has a freehand mode. FreeDraw's extras are merging overlapping blobs into one area, smoothing a jagged freehand line, and editing the blob afterward.
