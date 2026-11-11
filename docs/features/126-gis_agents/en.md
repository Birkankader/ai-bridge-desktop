# Agents for GIS work come with the app

The built-in agent can start a task as a named agent with its own instructions ([Agents as files](../093-agents_as_files/en.md)). Until now every such agent was one you wrote yourself. AI Bridge now ships seven agents for GIS development, so a fresh install can hand a CRS review, a PostGIS query or an imagery pipeline to a specialist without any setup.

## The agents

| Agent | What it does |
|------|------|
| `gis-crs-reviewer` | Reviews code and data for coordinate reference system mistakes: EPSG codes, datums and PROJ pipelines, axis order, degrees where metres are meant, geodesic versus planar maths, Web Mercator, UTM and MGRS, the antimeridian, precision. It reports each finding with file, line, the size of the error and a fix, and changes nothing (it runs read-only, in plan mode). |
| `gis-data-engineer` | Builds and fixes spatial data pipelines with GDAL/OGR, Fiona, Shapely, GeoPandas and pyogrio, across GeoPackage, Shapefile, GeoJSON, FlatGeobuf, GeoParquet, KML, GML and CSV, including geometry validity, encodings and large files. |
| `postgis-specialist` | Designs and tunes PostGIS schemas, indexes and queries (geometry or geography, typmods, GiST and friends, `ST_DWithin` rather than `ST_Distance`, `ST_Subdivide`, `EXPLAIN ANALYZE`) and writes migrations that say what they lock. |
| `gis-spatial-analyst` | Runs overlays, buffers, spatial joins, terrain and line of sight, network analysis and interpolation in a suitable projected CRS, as scripts that can be run again, with results checked against known values. |
| `gis-web-mapping` | Works on OpenLayers, MapLibre GL JS, Leaflet and CesiumJS clients and the services behind them: WMS, WMTS, WFS, OGC API Features, GeoServer, MapServer, MVT and PMTiles, tile matrix sets, and large layers. |
| `gis-remote-sensing` | Processes rasters and imagery with GDAL, rasterio, NumPy and xarray: Cloud Optimized GeoTIFF, overviews, nodata, resampling, band math and indices, reprojection, mosaics and tiling of large scenes. |
| `qgis-plugin-developer` | Writes and fixes QGIS plugins and Processing algorithms in PyQGIS: `metadata.txt`, resources, `QgsTask` threading, Processing providers, layers and CRS handling. |

Each one says what to check first, the conventions and traps of its field, how to verify the result, and what to report back. Their instructions are in English; the agent still answers in your language.

## Acme-J

A chat opened in a `acme-j` or `Acme-J` checkout, or a Maven checkout containing both
`desk-core/pom.xml` and `desk-app/pom.xml`, also offers three specialists. This works
from a subdirectory of the checkout. Their instructions are in Turkish.

| Agent | Focus |
|------|------|
| `acme-j-rendering` | Map2D and Map3D, JOGL precision, projection changes and zoom regressions |
| `acme-j-symbology` | Symbol catalogs, tactical graphics, mode-specific palettes and rendering |
| `acme-j-build` | Maven module builds, native dependencies, executed tests and desktop packaging |

The global Agents page lists these specialists so you can manage them before opening the project.

## What you see

- **The model sees them as named choices** when it starts a task, after your own agents and your plugins' agents. It picks one when the task fits, or you can ask for one by name ("have the CRS reviewer look at the import code").
- **Settings › Commands & skills › Agents** lists them with a line saying they come with the app, and a switch for each.

## What to keep in mind

- **They add no authority.** None of them narrows or widens the tools a child has; each edit, command and MCP call goes through the same approval as any other task's (none in bypass mode, the [default](../127-new_defaults/en.md)), and the CRS reviewer cannot change anything at all.
- **Your own file wins.** Put `~/.ai-bridge/agents/gis-crs-reviewer.md` (or any of the other names) in your folder and it replaces the one that ships, everywhere.
- **Turning one off writes nothing into your agents folder.** The choice goes to `~/.ai-bridge/native-agents.json`, like the switch of your own agents. A model is never told about an agent that is off.
- **They count toward the list sent with every request,** about 1.7 KiB of the 8 KiB of names and descriptions. Your own agents come first: when the list is full, the app's agents are the ones left out, and the chat says which.
- **Every chat on the built-in agent now offers agents** on its task tool, even with no files of your own. Turn all of them off to send the plain tool again.
