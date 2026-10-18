# postgis/postgis

https://github.com/postgis/postgis · C (PostgreSQL extension) · GPL-2.0 · last commit 2026-10-13 (3.7.0 in progress)

The spatial extension potHole's database already runs on (the Docker image is postgis/postgis:16-3.4).

## Features in the README
- **Simple-feature geometry types** with R-tree (GiST) indexing and many spatial functions.
- **Loaders.** `shp2pgsql` and `pgsql2shp` to move shapefiles in and out.
- **Extensions.** Raster, topology, and SFCGAL (3D and advanced geometry).
- **Requirements.** PostgreSQL 14+ with GEOS, PROJ, GDAL, JSON-C, protobuf-c, libxml2.
- **Docs, translations, chat** and the official repository on OSGeo.

## Features found only in the code and NEWS (3.7.0)
- **Removed from the main repo.** The address standardizer and TIGER geocoder are now separate projects.
- **Faster `ST_DWithin`** (cached prepared distance). potHole uses this for store matching within 1 mile.
- **New functions.**
  - `ST_IsSimpleDetail` (where a shape crosses itself).
  - `ST_CatmullSmoothing` (smooth a line and keep its original points).
  - `ST_CoverageEdges`, `ST_MinimumSpanningTree`, `ST_MMin`/`ST_MMax`.
  - Single-geometry `ST_MaxDistance`/`ST_LongestLine`.
  - Size helpers (`ST_XSize` etc.).
- **Loader changes.** `shp2pgsql` can make unlogged tables, choose the id column, emit DROP TABLE, and use `--if-not-exists`.
- **`ST_AsGeoJSON`** warns about duplicate property keys.
- **Breaking changes.** PostgreSQL 12/13 and GEOS < 3.10 are dropped. Topology tolerance 0 now means exactly 0.

## What matters for potHole
- **Fix bad blobs on the server.** `ST_MakeValid` (existing) or `ST_IsSimpleDetail` (new) handle self-crossing drawn shapes before buffering.
- **Smoother freehand areas** with `ST_CatmullSmoothing`.
- **Pin clustering on the server** with `ST_ClusterDBSCAN` and `ST_ClusterKMeans` (existing) when zoomed out.
- **Nearest stores first** with the KNN distance operator `<->` (existing), for "closest N stores" without a radius.
- **`shp2pgsql`** could replace potHole's Node shapefile loader for the Census state outlines.
- **Staying on 3.4 is fine.** Upgrading to 3.7 later is optional.
