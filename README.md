# Map

A real-world map engine and game foundation in Rust (wgpu on Vulkan). Zoom from a
full-globe view down to roughly 2 m above the ground, switch to a flat map at any
time, and see roads, buildings, green areas and water built from OpenStreetMap data.

## Vision: the operations room

The game should feel like the **operations room of an intelligence agency that
monitors the world**: a large, dim hall with many desks, every operator facing one
enormous wall monitor that shows the live state of the planet. The map *is* that
wall monitor.

Design principles that follow from this:

- **Black is the canvas.** The background is pure black; information is light on dark.
- **Restrained, technical linework.** Thin grey lines and a graticule overlay
  instead of decorative terrain. Colour is rare and means something.
- **Data first.** No photoreal surfaces. Roads, water, green areas and building
  blocks are drawn as clean, legible layers.
- **Calm, serious tone.** Monitoring, not spectacle: steady motion, no gimmicks.
- **Scalable view.** The same wall shows the whole globe or a single street, so
  every effect must hold up at every zoom level.

## Getting map data

All data is free OpenStreetMap data in `.osm.pbf` format. Put downloads into `data/`
(git-ignored, as are `*.osm.pbf` and `*.mtiles`).

| Source | What | Size (checked Nov 2026) |
|---|---|---|
| [Geofabrik](https://download.geofabrik.de) | Daily extracts by continent, country and state, e.g. `europe/germany-latest.osm.pbf` | Germany 4.9 GB, Europe 35.5 GB, Japan about 2-3 GB, Kanto region 0.5 GB |
| [planet.openstreetmap.org](https://planet.openstreetmap.org/pbf/) | The whole world (`planet-latest.osm.pbf`), mirrors and torrents listed on the page | 95.9 GB |
| [BBBike extracts](https://extract.bbbike.org/) | Custom city or rectangle extracts on request | small |
| [OSM land polygons](https://osmdata.openstreetmap.de/data/land-polygons.html) | Land outlines for the sea/land layer (`land-polygons-split-4326.zip`) | 0.93 GB |
| [openstreetmap.fr extracts](https://download.openstreetmap.fr/extracts/) | Country and region extracts | varies |

Current development extract (Kanto region of Japan, Tokyo and surroundings, 0.5 GB):

```bash
mkdir -p data && curl -L -o data/kanto.osm.pbf https://download.geofabrik.de/asia/japan/kanto-latest.osm.pbf
```

The real-data tests look for a small extract (a few tens of MB) at `data/test-extract.osm.pbf` and
skip themselves when it is missing.

## Build tiles and run

The game streams a tile archive (`.mtiles`) built offline from an OSM extract:

```bash
cargo run --release -p tilebuilder -- build data/kanto.osm.pbf data/kanto.mtiles --land data/land-polygons-split-4326.zip
cargo run --release -p game -- data/kanto.mtiles
```

`tilebuilder build` accepts `--bbox MIN_LON,MIN_LAT,MAX_LON,MAX_LAT` to keep only a region, and
`tilebuilder stats <file.osm.pbf>` prints per-layer statistics.

Small extracts (up to 256 MiB) are built in memory; bigger ones, up to the whole planet, with the
disk-based builder, which keeps node coordinates and per-region feature buckets in a scratch
directory (default `<output>.work/`, deleted afterwards) and builds one region at a time:

```bash
cargo run --release -p tilebuilder -- build data/planet.osm.pbf data/planet.mtiles \
    --work-dir /big/disk/planet.work --threads 12 --memory-gb 6
```

The sea/land layer comes from the OSM land polygons (see the download table above): add
`--land data/land-polygons-split-4326.zip` and the builder reads the shapefile straight from the zip.
Land is drawn as a very dark fill; the sea stays black.

A disk build can be stopped at any time (Ctrl+C, kill, closing the terminal, power loss) and
continued later: it saves a checkpoint after every finished step (each way group, the relations,
the land layer, then each tile shard) and, inside the long steps, every 15 minutes
(`--checkpoint-minutes N` changes that). `--resume` picks up from the last one. At most the
minutes since the last checkpoint are redone, plus a quick re-scan of the ways of the interrupted
way group (a few minutes up to half an hour on the planet).
The build prints a progress line per minute for every long pass (percent, items done, estimated
time left) and a `checkpoint saved` line whenever it saves.
The work directory is kept on any failure and deleted only after a successful build; rerunning
without `--resume` refuses to touch it, and `--resume` refuses if the input or options changed.
To keep a build alive when the terminal closes, start it with `nohup ... &` or inside `tmux`.

Options: `--in-memory` / `--on-disk` force a builder, `--partitions N` splits the ways into N groups
(less scratch disk, more passes; default one per 24 GiB of input), `--shard-level L` sets the tile
level of the work units (default 7). For the planet expect roughly 45 GB of scratch disk.

### Controls

| Input | Action |
|---|---|
| Mouse wheel | Zoom |
| Left drag | Pan |
| `/` or `Ctrl+F` | Search a name (places, boundaries, bigger roads, rivers, lakes, parks): type, Up/Down, Enter flies there and selects it, Esc closes. Japanese input works. |
| Shift + click | Add a name to the selection (or remove it again) |
| Shift + drag | Select everything named inside the rectangle |
| Click a name | Select it: the thing is outlined with a 1 px red line (a street or river as a line, Tokyo or Shibuya as its boundary) |
| Click the map | Clear the selection |
| Right drag | Tilt and rotate (globe only) |
| `Tab` | Open / close the menu (rows are clickable) |
| `R` | Reset tilt and rotation |
| `M` | Switch globe / flat map (instant) |
| `T` | Next theme |
| `N` | Place names: local, English, off |
| `G` | Grid style: grid colour at 50 % opacity, or opaque and inverted against what is behind it |
| `B` | Buildings: extruded (3D) or strictly top-down (flat footprints, no walls) |
| `H` | Jump to the loaded data |
| `Esc` | Close the menu, then quit |

The bottom-left **scale bar** shows a round length (1, 2 or 5 times a power of ten, from mm to
thousands of km) and what it is on the ground below the camera. On the flat map the east-west
stretch of the Mercator projection (1 / cos latitude) is divided out, so the bar is true at the screen centre.

### Themes

| Theme | Look |
|---|---|
| `COMMAND` (default) | Operations room: pure black, 128 grey grid, cool blues |
| `SOFT` | Like Command but dark grey (16 16 16) instead of black, gentler colours: easier on the eyes |
| `ATLAS` | Familiar map colours (beige land, blue water, green parks, orange roads) on a soft slate background, no pure black or white |
| `PAPER` | Light and quiet: near-white land, grey roads |
| `SATELLITE` | Satellite-photo colours as flat fills: dark green nature, grey roads, deep blue water |

Meshes store a *role* per vertex (land, water, road class, ...), never a colour; a theme is a
palette over those roles (`game/src/theme.rs`), so switching is instant and needs no rebuild.

The flat map uses **Web Mercator**, the projection of OpenStreetMap and most web maps: local shapes and
angles are right (streets meet at true angles, buildings look like themselves), at the price of
growing area towards the poles. The map is a square cut at about 85.05 degrees. (An earlier
version used Equal Earth, which keeps areas but shears shapes at mid latitudes; it looked
distorted at city scale.)

### Pictures without a window

`--screenshot FILE.png [--size WxH]` renders one frame headlessly (no window opens) and exits.
Together with `--view`, `--map`, `--tilt`, `--heading`, `--theme NAME`, `--top-down`, `--menu` and
`--negative-grid` it makes every view reproducible:

```bash
cargo run --release -p game -- data/kanto.mtiles --map --theme atlas --view 35.66,139.75,1500 --screenshot tokyo.png
```

## Data principle

The game only builds on data that is **widely available: 95-98 % of the world** (or of the things
of its kind). Whatever is sparse in OpenStreetMap may be shown where it exists but never be needed:
no game rule, no required UI field and no selection depends on it. Measured examples (Kanto):
`lanes` is on 5 % of the roads and `width` on 0.4 %, `name:en` on about 7 % of the names,
population only on bigger places. So: road widths come from the road class, the information about a
selection uses what every object has (name where there is one, kind, geometry: length, area), and
English names fall back to the local name.

## Vision: an interactive map

The map is the game board, so everything on it must be something you can *act on*, not just look
at. The first step is selection: every name is clickable and outlines what it stands for.

| You click | What is outlined |
|---|---|
| A place (Tokyo, Shibuya, ...) | The administrative boundary of that name |
| A street | Every piece of the street in view (one street is many OSM ways) |
| A river or canal | The whole waterway in view |
| A lake or park | Its shore / its edge |

Boundaries come from OSM `type=boundary` relations (admin levels 2-8), which carry the name and the
full outline. A place is matched to its boundary by name (the local name first, then the English
one); places without a boundary of their own just get a border around their label. Selecting several things (Shift+click, Shift+drag) and searching by name work. Next steps on the
same path: an information panel for the selection (what every object has: name, kind, length or
area), selecting unnamed things such as buildings (needs object ids in the tiles), and then game
rules that work on districts and streets.

Search reads the names from the coarse tiles (zoom levels 0-11) when the game starts, in the
background: places, boundaries and the bigger roads, rivers, lakes and parks are found; small
streets are not (they need a name index in the archive). A result flies to the thing and outlines
it even when its tiles are not loaded yet.

Limits today: the outline of a click or a box selection shows what is loaded for the current view (a long street or a big
prefecture is outlined only where its tiles are drawn); matching is by name, so two different
things with the same name are both outlined.

## Architecture

A Cargo workspace; the engine core has no GPU dependency and is unit-tested.

| Crate | Responsibility |
|---|---|
| `crates/mapcore` | Spherical Earth, Web Mercator projection, camera (all `f64`), grid anchoring |
| `crates/mapdata` | OSM tag classification (roads, buildings, green, water, borders), multipolygon assembly, `.pbf` reader |
| `crates/maptiles` | The `.mtiles` tile archive: tile ids, level-of-detail rules, simplification, compact codec, builder |
| `crates/mapstream` | Pure streaming logic: which tiles to show for a view, culling, what to keep in memory |
| `crates/mapmesh` | Geometry: triangulation with holes, building extrusion, line strips, per-tile chunks |
| `crates/tilebuilder` | Offline CLI: `build` an archive from an OSM extract, `stats` of an extract |
| `game` | Window, input, settings, tile streaming workers, wgpu renderer and shaders |

Key techniques:

- **Precision from orbit to 2 m.** The camera is `f64`; the GPU only sees
  camera-relative `f32`. Chunk vertices are stored relative to their chunk centre.
  The lat/lon grid is computed differentially so its lines stay fixed to the ground.
- **One mesh, two views.** Every vertex carries both its globe position and its
  flat-map position, so switching views needs no rebuild.
- **Reversed-Z depth, infinite far plane**, so close-up buildings and the whole globe
  share one depth buffer.

## Data and licensing

Map data comes from [OpenStreetMap](https://www.openstreetmap.org/copyright) and is
available under the ODbL. Any build that shows it must credit
**© OpenStreetMap contributors**. Processed map data derived from OSM is itself ODbL.

## Planned: languages

**Themes.** Done: three themes (see above), selectable at runtime. Line weights are not themed yet.

**Map language.** Two modes are planned for everything with a name (places, streets, ...):

1. **Local**: names exactly as written on site: German in Germany, Devanagari/Tamil/Bengali and the
   other Indian scripts in India, Arabic, Chinese, Japanese and so on.
2. **English**: everything in English.

*Is the data available? Local: yes. English: partially, so it needs fallbacks.* Counts from
[taginfo](https://taginfo.openstreetmap.org) (Nov 2026), objects carrying the tag:

| Tag | Objects | Meaning |
|---|---|---|
| `name` | 116.9 M | Name as used locally: present almost everywhere |
| `name:en` | 7.7 M (about 6.6 % of `name`) | English name: well covered for countries, large cities and landmarks, sparse for villages and streets |
| `int_name` | 0.9 M | International name, often Latin script |
| `name:de` / `name:hi` / `name:ja` / `name:ar` | 0.6 M / 0.08 M / 1.4 M / 1.2 M | Other languages: very uneven, Hindi is nearly absent |

Plan for English mode: `name:en`, then `int_name`, then a transliteration of `name` into Latin
script, then `name` itself. The coverage gap is why English mode needs transliteration (or Wikidata
labels via the `wikidata` tag, a large separate download) for the long tail.

Open technical work: bundled open fonts covering all needed scripts (the Noto families are
OFL-licensed; CJK and Indic fonts are large), text shaping for complex scripts (Devanagari, Tamil,
Arabic need real shaping, not just glyph lookup), label placement and collision handling, and
storing names compactly in the tile archive (selected languages only, not every `name:*` tag).
Road widths are a separate, still open decision.

## Status

Working: globe and flat map, zoom to 2 m, precise grid, level-of-detail tile archive, streaming of
tiles on worker threads, OSM roads, water (including multipolygon lakes), green areas, administrative
borders and extruded buildings. Road widths are not guessed: roads are plain lines until the data
or a decision says otherwise.

Known limits and next steps:

- The disk-based tile builder is designed for the planet (bounded memory, scratch disk about half the
  input size) but has only been run on small extracts so far.
- Land (and so the coasts) needs the `--land` zip when building; it has only been tested with synthetic
  data so far, and land costs several near-full-resolution copies per piece in the archive.
- Names exist for places (countries down to hamlets), roads, rivers and canals, lakes and other
  water, parks and other green areas, and administrative boundaries (selectable, no text of their
  own). Buildings have no names on purpose. Road and river names run along the line. English mode
  shows `name:en` (else `int_name`), else the local name; there is no transliteration yet.
- Names are stored only at the zoom levels where they can be read (big roads early, side streets
  only up close), because a name is repeated in every level's copy of a feature. Boundary relations
  add the full outline of every admin level 2-8 to the archive; for the whole planet that makes the
  relation phase of the disk builder bigger, which has not been tried.
- Map labels use the system font (Noto Sans CJK, which covers Japanese, from `/usr/share/fonts`);
  without it names are off. Bundling a font is still open. The menu and scale bar use a small
  built-in pixel font (upper case only).
- The menu has no sliders or language setting yet.
- Buildings appear by footprint size: big ones from tile level 10, towers (50 m and more) earlier,
  houses of 10 m from level 13, sheds only at level 14 (`maptiles/src/lod.rs`). That makes the
  Kanto archive about 28 % bigger.
- **Land is missing at close zoom.** Features are stored once per level in the tile holding their
  bounding-box centre, without clipping. A big land piece therefore exists only in its own centre
  tile, so zoomed in far from that tile the land colour is gone and the background shows through.
  Big water and green areas have the same problem. The fix is to clip big areas to every tile they
  cover (and route them to every shard they touch).
- Road widths: only 0.4 % of the roads in the Kanto data carry a `width` tag (0.2-1.4 % per class),
  so wide roads cannot come from explicit data alone; see `Kind::Road::width_m`.
