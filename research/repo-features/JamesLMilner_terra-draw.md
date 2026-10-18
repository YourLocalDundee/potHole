# JamesLMilner/terra-draw

https://github.com/JamesLMilner/terra-draw · TypeScript · MIT · last commit 2026-10-06 (terra-draw 1.37.0, the version potHole uses)

The map drawing library potHole already uses. One set of drawing tools that works across several map libraries through adapters.

## Features in the README
- **Drawing logic in one place,** with built-in modes and support for custom modes.
- **Adapters** for Leaflet v1, OpenLayers v10, MapLibre GL v4/5, Google Maps v3, Mapbox GL v3 and ArcGIS v4.
- **Guides, API docs and changelogs** per package.

## Features found only in the code and guides
- **Drawing modes.** Point, marker (with icons), linestring, polyline, polygon, freehand, freehand linestring, rectangle, angled rectangle, circle, ellipse, sector, sensor, plus select, render (display only) and static.
- **Freehand options.** `minDistance` between points (default 20 px), `smoothing`, `autoClose` with a timeout, stop points near the start, show coordinate points, Escape to cancel and Enter to finish.
- **Validation.** A per-mode `validation` function with ready-made checks:
  - Minimum area in m².
  - Maximum area in m².
  - Not self-intersecting.
  - The checks can run only on finish/commit so they don't block drawing mid-shape.
- **Snapping** to other shapes' points or edges (polygon, linestring, select), plus degree snapping.
- **Select mode editing.** Drag whole shapes, drag/add (midpoints)/delete points, resize from center or opposite corner, rotate, scale.
- **Geodesic circles** (`projection: 'globe'`) as well as flat web-mercator circles. Great-circle lines.
- **Click-move-click or click-and-drag** for rectangles and circles.
- **Undo/redo.** Per mode or per session, with stack size limits, keyboard shortcuts, and a `history` event to drive Undo/Redo buttons.
- **Store.** Add, get, update and remove features by id, restore saved data, and find features at a pointer event or a lat/lng.
- **Styling** per mode, changeable at runtime.
- **Touch device support,** pointer distance settings, and filtering pointer events.
- **Storybook and end-to-end tests,** plus benchmarks.

## What matters for potHole
- **Block self-crossing blobs** with `ValidateNotSelfIntersecting`. A self-crossing polygon can make the PostGIS buffer fail or come out wrong.
- **Cap blob size** with `ValidateMaxAreaSquareMeters`.
- **Freehand smoothing and auto-close** for cleaner blobs.
- **Edit the drawn area afterward** (select mode: drag points, resize) instead of redrawing.
- **Undo/redo buttons** for drawing.
- **Geodesic circle mode** as a visual "draw my travel radius" tool.
