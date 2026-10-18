# skeate/Leaflet.buffer

https://github.com/skeate/Leaflet.buffer · JavaScript (Leaflet.draw plugin, JSTS geometry) · last commit 2025-08-05

Adds an "expand" tool to Leaflet.draw: click a drawn shape and drag to grow or shrink it.

## Features in the README
- **Buffer button.** Added to the Leaflet.draw edit toolbar.
- **Lines become areas.** Buffering a line turns it into a polygon, replacing the line or drawn on top of it (`replacePolylines`).
- **Copy or change.** Buffer the shape itself, or make a separate buffered copy and keep the original (`separateBuffer`).
- **Styling.** Separate style for buffer shapes (`bufferStyle`).
- **Live demo**, installable from npm.

## Features found only in the code
- **Drag to size.** The buffer distance comes from how far the mouse is dragged from the shape. Map panning is turned off while dragging, and a tooltip says "Click and drag to expand or contract a shape".
- **Geometry engine.** Uses JSTS (the JavaScript port of the JTS geometry library) through GeoJSON reader/writer. It measures in map degrees, not miles.
- **Save, cancel and revert.** Fires `draw:bufferstart`, `draw:bufferstop`, `draw:buffered`, `draw:created` and `draw:deleted` events so the app can react.
- **Tests and Travis CI config.**
- **For potHole.** This is a visual way to set "how far I'll travel" by dragging. Distances would need converting to real miles, which potHole already does in PostGIS.
