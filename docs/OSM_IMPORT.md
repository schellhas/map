# Making a map from OpenStreetMap (OSM)

## Why this exists, and what it is not

The game is meant to need no big data files. But a real city is a far better start than anything a
random generator makes (the player judged the generated and the random-graph cities to look
artificial), so a **one-off, offline tool** cuts a small piece out of an OSM extract and writes it as
a Light map file (`src/world/format.rs`). The game itself never reads OSM: it loads the small text file
(about 0.6 MB for 2 x 1.5 km), embedded in the program as an example map. The tool is a **separate Cargo
workspace** (`tools/import`), so the game keeps its few dependencies.

History: this tool was built once before and then deleted (the file `tools/import` was never
committed). It is rebuilt here, step by step, **committed**, and documented. The data it needs
(`data/kanto.osm.pbf`, 500 MB) is local only and ignored by git.

## Licence

OSM data is under the Open Database Licence (ODbL): the map must say "(c) OpenStreetMap contributors",
and the derived map file stays open under the same licence. The README says so; do not drop it.

## The piece

Marunouchi and Nihonbashi, centre 35.6840 N, 139.7700 E, 2000 x 1500 m: Tokyo Station, the moat of the
Imperial Palace, the elevated motorway over the river, old streets. Change `AREA` in
`tools/import/src/main.rs` for another piece.

## How to run

```bash
cd tools/import && cargo run --release -- ../../data/kanto.osm.pbf ../../assets/tokyo.map
```

About 15 s for the extract of Kanto. The output file is committed (`assets/tokyo.map`). Another piece:
`... -- <extract> <out.map> <lat> <lon> <width_m> <height_m>` (centre in degrees, size in metres).

## Method (what the code does)

One pass over the extract (nodes, ways and relations come in this order): keep nodes near the map
(with a margin of 600 m so shapes can be cut cleanly), ways that touch them, multipolygon and boundary
relations whose ways are kept. Then build the world in this order (every list ends up sorted by id,
which the lookups need): areas, buildings, roads and junctions, rivers, lakes, rails, stations,
greens. Roads are cut at every node that two ways share, so each road runs from junction to junction
and each junction is a node of the network.

## Attributes

Which attributes come from OSM, which are worked out and which are guessed: **`docs/ATTRIBUTES.md`**.

## Plan and state

| Step | What | State |
|---|---|---|
| S0 | this file and `docs/ATTRIBUTES.md` | done |
| S1 | tool skeleton: projection, clipping, reading the extract | done |
| S2 | geometry helpers, roads (with junctions), buildings | done |
| S3 | water, green, rail and stations, areas; `main`; writes `assets/tokyo.map` | done |
| S4 | Tokyo as an entry of the map picker (embedded), README, licence | done |
| S5 | better guessing: usage from shop points and `landuse`, `quality` | done (PLATEAU not checked) |
| S6 | check whether PLATEAU covers the piece and fits our licence; if so, read building use and height from it | todo |

Rules for every step: code + tests, `cargo test` and `cargo clippy --all-targets` green in both the
game and the tool, this file's table updated, one commit, `git push`.

## Log

- Size measurements (importer with a given piece, then the game: load and paint of a 1600 x 1200 picture,
  release build): **6 x 4.5 km**: 19 s, 48k buildings, 16k roads, 9.0 MB; load 0.05 s; whole map in view
  221 ms (about 4 fps), zoomed to a district 39 ms, to a street 7 ms. **12 x 9 km**: 45 s, 227k buildings,
  55k roads, 37.8 MB; load 0.20 s; whole map 421 ms (2 fps), district 100 ms, street 48 ms. So the
  game takes such maps; what is slow is the picture when the whole map is in view (every building of
  the map is painted, 300k items): it needs level of detail (not drawing small buildings when zoomed
  out). All 23 wards would be about 1000 km2, several million buildings and over 150 MB: not a thing
  for the repository (see the plan in the log of the player's request "all of Tokyo").

- S7 (asked for by the player): `fit.rs`: after buildings and roads are made, every street is narrowed so
  that no building touches it (the same as making it a little thinner while a building touches it,
  until none does, done in one step): the width becomes 2 x (distance to the nearest building - 0.1 m),
  never below 2 m; lanes are reduced when their lines no longer fit; junction radii follow. Streets
  that are narrowed per edge can show a step at a junction; the junction disc covers it. Result: 774 of
  1844 streets narrowed, 162 of them at the minimum (buildings that stand on the street line), 2409 m
  of width taken in all. A test in `src/examples.rs` checks that no building corner lies on a street
  wider than the minimum. `assets/tokyo.map` made again. 8 tests in the tool.

- S5: `evidence.rs`: the use of a building without a tag comes from points of interest inside its
  footprint (shops, schools, clinics, offices ...), then from the land-use area around it, then from
  the height; `Source` says which, and the tool prints the shares. `quality` is derived from use and
  height. Result for the piece of Tokyo: tags 15 %, points inside 14 %, land use 0 %, height (guess)
  71 %. `assets/tokyo.map` was made again. 46 tests in the tool. Open: PLATEAU (S6).

- S4: `src/examples.rs` (`tokyo()`, embedded with `include_str!`), an entry "Tokyo (Marunouchi)" in the
  map picker (Singleplayer and Sandbox), 5 tests on the shipped map (loads, parents exist, junctions at
  road ends, on the map, uses and classes present), `light --screenshot-tokyo f.png [x y scale]`,
  README section with the ODbL notice. **Known limitation:** about 19 % of the building pairs near each
  other overlap (OSM draws towers on bases and parts of complexes; rectangles can reach over a
  neighbour); the test only guards against it getting worse (25 %). A later step could drop
  buildings that lie inside bigger ones or keep the real polygon.

- S3: `nature.rs` (rivers, lakes with holes, greens with the plain under them), `transit.rs` (surface
  rails, stations), `areas.rs` (city, districts = towns, wards = blocks, `WardIndex`, district kinds from
  the buildings), `main.rs` wired in the right order. 39 tests in the tool. Output: `assets/tokyo.map`,
  698 KB: 24 districts, 51 wards, 2855 buildings, 1844 roads, 927 junctions, 11 rivers, 17 lakes, 214
  rails, 5 stations, 119 greens (the same city as the first version).

- S2: `geometry.rs` (way lines, outlines, multipolygon areas with holes by a seam, ring joining),
  `context.rs`, `roads.rs` (class and lanes from the tags, edges cut at shared nodes, junctions from
  three or more road ends, the width of a street that goes on harmonised), `buildings.rs` (footprint:
  a triangle or convex quadrilateral is kept as it is, else the enclosing rectangle shrunk to the
  area; floors, usage, age; `quality` 0.5). Road width now uses the game's `RoadClass::width_with_lanes`
  (not a separate formula). 21 more tests (33 in the tool). Not wired into `main` yet (S3).

- S1: `tools/import` (own workspace, depends on `light` by path and on `osmpbf`): `project.rs` (flat
  projection around the centre, `Area`), `clip.rs` (cut lines and polygons at the map edge),
  `extract.rs` (one pass over the `.osm.pbf`: nodes within 600 m of the map, ways that touch them,
  multipolygon / boundary relations, station nodes; `Tags` with `name()`), `main.rs` (prints counts for
  now). 12 tests. Checked on `data/kanto.osm.pbf`: 117929 nodes, 25922 ways, 382 relations, 20
  stations (the same as in the first version). Clippy warns about unused clip functions until S2/S3
  use them.

- S0: documents written. Note: since the first version of the tool, `Building.footprint` became an
  enum (rectangle, quadrilateral, triangle) and buildings have a `quality` field; the map format is
  version 2. The new importer uses the shapes directly where the outline has 3 or 4 corners.
