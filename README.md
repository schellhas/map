# Light

A small, fast, fully playable city game on a flat 2D map. Every object in the world carries game
data (a road has lanes and a width, a river has a flow, a building has a use), the whole world is
made for the game instead of imported from the real one, and the program stays light on purpose:
small code, few dependencies, quick to build, quick to start, cheap to run.

This branch (`light`) starts fresh. The branch `main` holds the earlier project: a globe with real
OpenStreetMap data from the whole planet. It taught us what we want to keep (below) and what we want
to leave behind (the weight).

## Why a new start

| | `main`: real-world globe | `light`: game world |
|---|---|---|
| Data | OpenStreetMap, 100 GB for the planet, hours of building, 95-98 % rule for tags | made for the game, a few hundred KB, no build step |
| Map | globe + Web Mercator, tilt, a graticule, tile streaming | one flat 2D map, no projection, no tiles |
| Information per object | whatever OSM has (roads: lanes on 5 %, width on 0.4 %) | everything, always: lanes, width, depth, use, flow ... |
| Playability | read-only map | every object can be selected, inspected and (later) changed |
| Dev loop | minutes to build data, GBs of RAM | edit the data, run, see it |
| Weight | wgpu, GPU streaming, disk builders | tiny: a 2D draw list, a few thousand objects |

Being light is a main feature, not an optimisation to do later: see [Lightness rules](#lightness-rules).

## The world

One map, measured in metres (about 4 km x 3 km to start), origin top left, x right, y down. There is
no projection and no globe. Everything is plain 2D geometry: points, polylines, polygons, rectangles.
All text in the game is English.

### Objects and their data

> **How to read this table.** It is a statement of *style and intent*, not a specification. It lists
> the kind of data we want, not the final fields: real coordinates, ids, units, exact types and many
> more attributes are still missing and will be decided while implementing. The goal is a world that
> is **light and clean** (few concepts, plain numbers, no clutter) and at the same time **complete
> and rich enough to be fun to play**: every object should answer "what is it, how big, how good, what
> is it for". The list of object *types* is open too (airports, lakes, harbours, power and water networks, terrain, zones ... are only the start). Extend it freely where it helps gameplay: more kinds of green area, more useful facts
> about roads, and so on. When in doubt: add the data that makes a decision interesting, and leave
> out what is only realism.

| Object | Geometry | Data |
|---|---|---|
| **Road** | polyline | name, lanes (per direction or total), width in m, class (alley, street, avenue, highway), speed limit, one-way, surface (dirt, asphalt, cobble), sidewalks and bike lanes, parking, condition, (traffic load, noise) |
| **River** | polyline, source to mouth | name, flow in m3/s, direction (from the path), depth in m, width in m, navigable (and boat size), bank type, flood level, water quality, (bridges and fords on it) |
| **Building** | rectangle: centre, length, depth, angle | height in m (floors), use: housing, health, office, education, commerce, industry, culture, civic ..., capacity (people or jobs), age and condition, (energy, water and waste needs) |
| **Junction** | point | the roads that meet or cross there, how far it reaches (the nodes of the road network; lane markings stop at them) |
| **Rail** | polyline | tracks (how many run side by side), electrified, speed limit, gauge or kind (tram, regional, freight), condition, (capacity per hour) |
| **Station** | point on a rail | name, platforms, kind (halt, regional, terminus, freight), capacity (passengers per hour), (rails it serves) |
| **Green area** | polygon | kind: meadow, light forest, dense forest, swamp, (park, farmland, orchard, scrub, heath, beach, rocky ground ...), buildable or protected, fertility or wood yield, wetness, (wildlife, fire risk) |
| **Lake / sea** | polygon | name, depth, area, water quality, fish, shore type, navigable, (tides, ice) |
| **Airport** | polygons and points: runways, terminals | name, runways (length, count), terminals, capacity (flights per hour), noise zone, (cargo, ground links) |
| **Harbour / port** | quay lines and a basin on a river or lake | name, berths, depth, crane capacity, (ferries, cargo) |
| **Bridge, tunnel** | segments of a road or rail (see the ideas below) | length, clearance, load class, level |
| **Power, water, waste** | points and lines: plants, pylons, pipes, plants | output or capacity, coverage, load (the utility networks that buildings need) |
| **Parking, plaza, sports ground, cemetery** | polygons | name, capacity, (use) |
| **Hill, ridge, cliff** | contour lines or polygons | height, slope (what can be built, where tunnels pay off) |
| **Border, zone, landmark** | polygons and points | zoning (residential, industrial ...), protected areas, monuments with a name and a story |
| **Ward, District, City** | polygons, nested | name, (population and statistics from the buildings inside) |

Everything has an id, a name where it makes sense, and numbers that mean something in the game (a
two-lane road of 7 m is different from a six-lane avenue of 24 m; a swamp cannot be built on; a
river with a high flow floods when it rains).

### The starting world

Everything on the map is something: where nothing else is, there is plain, so there are no holes.
The world is generated from a seed (`light 7` plays seed 7; the same seed gives the same world).
The generator (`generate`) builds, from the seed:

- **Sea and river**: the sea lies along the south edge. A river runs from the north edge, winds
  through the big city and ends in the sea (with a swamp in its delta). A lake lies in the east.
- **A big city and a town**: cities are rings and spokes bent by noise (so streets wind and the
  outline is not round). The outer ring of the big city is a motorway, the district borders are
  avenues, the rest are streets. Rails and motorways link the cities and run to the map edges.
- **Districts with a purpose**, from the middle outwards: *Centre* (the tallest buildings), then
  *Commerce*, *Government* and *Old Town*, then *Housing* and *Industry* (south, towards the river
  mouth), then loose *Suburbs*. Each kind decides density, height, plot size (the old town is
  small and tight, industry has big halls, the suburbs have small houses with gardens), age and
  the mix of uses. Some blocks are parks.
- **Land cover**: forests, meadows, farmland (around the cities), scrub, rock and swamp.

The colours of the default theme are flat and look like a satellite photo.

### The name hierarchy: City > District > Ward

Every city has three levels, from big to small, each with its own name and its own outline:

1. **City**: the whole settlement ("Brightwater").
2. **District**: a large part of the city ("Old Harbour", "North Heights").
3. **Ward**: the smallest named area, a few blocks ("Mill Row", "Kettle Lane"). "Ward" is the
   replacement for the German *Kreis*: it is short, English, and means exactly a small, named,
   self-governed part of a city (alternatives considered: borough, precinct, parish, quarter).

Wards tile their district without gaps, districts tile their city. A building belongs to exactly one
ward. Rivers, roads and rails cross the borders; they belong to the map, not to an area.

## Interaction: the map is the user interface

The point of the game is to act on what is on the map, so selection is the base of everything:

- **Click a name** (or the thing itself) to select it. The selected thing gets a **1 px red outline**:
  a city, a district or a ward shows its border; a road or river shows its line; a building its
  footprint; a green area its edge. (Colours come from a theme later; red is the default.)
- **Shift + click** adds or removes a thing. **Shift + drag** selects everything inside the rectangle.
  Click on empty ground clears the selection.
- **Info panel** for the selection: all data of the thing, and for areas the sums of what is inside
  (buildings by use, people, road length ...).
- **Search** by name (`/`): finds cities, districts, wards, roads, rivers, stations; Enter flies there
  and selects.
- **Pan** with the left mouse button on empty ground or the middle button, **zoom** with the wheel
  (towards the cursor). Names appear by zoom level: cities far out, districts closer, wards and
  streets close, building details closest.

### The menus and the maps (as implemented)

Main menu: **Singleplayer**, **Multiplayer** (not yet), **Sandbox**, **Map Creator**, **Settings**, **Quit**.
Singleplayer and Sandbox let you pick a map to play: a *new random world* (from the seed) or one of
your own maps. Every screen is a page in `src/pages`; the shell keeps a stack of them (Escape goes
back one page).

Your maps live in `~/.local/share/oberbefehlshaber/maps` (or under `$XDG_DATA_HOME`), one text file
per map (`src/world/format.rs`). **Map Creator > My maps** lists them and lets you play, rename and
delete them (deleting asks first). Names may hold letters, digits, spaces and `- _ . ( )`.

### The map creator

Three ways to make a map: **Manual** (by hand), **Auto** (by settings) and **Hybrid** (automatic and
then by hand). Auto is built; Manual and Hybrid show "Coming soon", and so does *Edit* of a saved map
(that is the hybrid creator's job).

**Manual** builds the street network by hand, in a graph view (nodes and edges, not the look of the
game); the full spec, the decisions and the work log are in `docs/MANUAL_CREATOR.md`. Left click on
empty space adds a node; dragging from a node to another makes the street (again: removes it); a click
selects a node or street (Shift adds); a quick second click on a node, or Backspace / Delete, removes
the selection. The panel sets the grid (1 m to 512 m, snap on or off), and the class (alley, street,
avenue, highway), lanes (1 to 8) and one-way of all selected streets at once. "Fields >" shows the
fields the streets enclose: select them, give them a zone or leave them empty, set density and wealth,
fill the rest automatically, and save.

**Auto** has two steps, with the settings on the left and the map on the right (zoom with the wheel,
drag to move, click a street to select it):

1. *Network*: the streets as a graph, nodes are junctions and edges are streets.
   - **Map size** and **density** (junctions per km2).
   - **Roads per junction**: how many percent of the junctions have 1, 2, 3, 4, 5 or 6+ roads. The
     six sliders always add up to 100 %: moving one moves the others in proportion.
   - **Right angles**: how many percent of the junctions with two to four roads have a right angle
     between two of their streets.
   - The panel shows what the network is really like (junctions, right angles, roads) next to what
     was asked for: very high shares of right angles reach a limit of the geometry (about 80 %).
   - Method: Poisson-disk points, Delaunay edges (they never cross), the shortest connection of all
     points, edges added until the junctions have their roads, then junctions are moved so that the
     wanted share has a right angle (`src/creator/network.rs`).
2. *Buildings*: the blocks between the streets are filled automatically.
   - **Zones**: Living, Commercial, Office, Industry, Services, Culture, as shares that add up to
     100 % of the area (clusters of wards, balanced to the shares).
   - **Density** from very scarce (open country) to super dense (the tightest city), and **Wealth**
     from run down to posh: one setting each; it decides condition, age, parks and the `quality` of
     the buildings (what shops cost).
   - *New fill* makes another arrangement; *< Network* goes back to the streets.

*Save map* asks for a name (the next free one is suggested). The streets are the same with and
without the buildings, so you can go back and forth.

### Settings (as implemented)

Main menu > Settings, in two sections. Every change takes effect at once. Escape (or Back) returns;
while a list is open, Escape closes it first. The settings are kept in a small text file,
`~/.config/oberbefehlshaber/settings.txt` (or under `$XDG_CONFIG_HOME`).

| Section | Setting | Control | Values |
|---|---|---|---|
| General | Font | drop-down list | Pixel (built in, 5 x 7), DejaVu Sans Mono (vector font in `assets/fonts`, with its licence) |
| Video | Fullscreen | switch | on (borderless, desktop resolution) / off |
| Video | Resolution | drop-down list | window size 1024 x 640 ... 2560 x 1440; dimmed in full screen |
| Video | FPS limit | slider | 30 to 360 in steps of 10; dimmed while unlimited |
| Video | Unlimited FPS | switch | on / off (the slider keeps its number) |
| Video | Show FPS | switch | on / off |

Mouse: click a switch or a list, click an option, click or drag on a slider. Keyboard: Up/Down
move between rows (dimmed rows are skipped), Left/Right change a switch, a slider or a list,
Enter opens a list or flips a switch. Both fonts use the same character grid, so text takes the
same room in either of them.

### Controls (as implemented)

| Input | Does |
|---|---|
| Left click | select the thing under the cursor (station, building, road, rail, river, lake, the named area of the current zoom level, green area) |
| Shift + click | add or remove a thing |
| Shift + drag | select everything completely inside the box |
| Drag with the left or middle button | pan |
| Mouse wheel | zoom towards the cursor |
| `/` | search by name (cities, districts, wards, streets, the river, lakes, stations), `Enter` flies there and selects, `Esc` cancels |
| `Esc` | clear the selection |

Which named areas are shown and picked depends on the zoom: cities far out, districts closer,
wards close up. Zoomed out, only the big things can be picked (areas, big roads, rails, water,
stations); buildings and small streets are picked at the ward level. The open plain can be picked like any land cover; a click beyond the edge of the map (or `Esc`)
clears the selection. Lane lines, the motorway divider and the single tracks of a rail show once you are close enough. The frame rate is shown top right. Run `cargo run` to play, `cargo run -- --screenshot map.png` for a picture without a window.

Not in the first version: themes, tilt/rotation, sound, saving. The first version is only: the
world, drawing it, selecting things, the info panel.

## Technical plan

Rust, as before. Small and boring.

- **Crate layout**: one library crate `light` with a thin binary.
  - `world`: the data types above and the nesting of areas. Plain structs, no behaviour that needs
    a window.
  - `generate`: builds the starting world from a seed, deterministic (a small xorshift random
    generator, no `rand`). Later the world can be loaded from a file instead (RON or JSON).
  - `select`: hit testing (point in polygon, near a polyline), selection set, box selection, search.
  - `view`: the 2D camera: pan, zoom, world <-> screen.
  - `draw`: turns the world, the view and the selection into a **draw list** (lines, polygons,
    rectangles, text). Pure code, unit tested, knows nothing about windows or GPUs.
  - `backend`: draws the draw list. One for the window (a light 2D library such as `macroquad`, or a
    `winit` window with a software rasteriser), one for **headless PNG export** (a software
    rasteriser such as `tiny-skia`) so the picture can be checked in tests and screenshots without
    opening a window.
- **No GPU pipeline of our own, no async, no threads at first.** A few thousand objects need none.
- **Culling by view and level of detail** in the draw list (skip what is smaller than a pixel, show
  names by zoom level).
- **Tests**: world invariants (wards tile districts, every building is in a ward, names unique),
  hit testing, selection, view maths, the draw list, a golden PNG for a fixed seed.

### Lightness rules

1. Every dependency must earn its place; prefer none. Target: a clean build in well under a minute
   and a binary of a few MB.
2. No data files bigger than a few hundred KB; no build step for the world.
3. Startup under a second, idle CPU close to zero (draw only when something changed).
4. Memory in the tens of MB. A few thousand objects, never millions.
5. If a feature needs heavy machinery (streaming, threads, a database), the design is wrong:
   simplify the feature, not the rule.

## Ideas to think through (not implemented): sewers, tunnels and bridges

These cross other things, so they need a clear rule for *what is on top of what*. The proposal is
to stop treating the map as one flat layer and to give every linear object a **level**:

- **Levels**: `-1` underground, `0` ground, `+1` elevated. Roads, rails and rivers get a level per
  *segment*, so one road can be ground, then a bridge, then ground again. Buildings stand on level 0.
- **Crossing rule**: two objects only interact (intersect, connect, collide) when they are on the
  same level. A bridge at `+1` over a river at `0` simply does not touch it. Connections between
  levels happen at explicit **ramps** and **portals**.

### Bridges

- **Realisation**: a bridge is a road or rail segment with level `+1`, a start and an end ramp, a
  length, a clearance height and a load class. It keeps the name of its road and is drawn on top with
  a casing and shadow.
- **Gameplay**: a river with traffic needs a minimum clearance; a bridge that is too low blocks
  boats; a bridge costs by length and width, not by crossing; it is a choke point (it can fail, be
  closed, be upgraded from two to four lanes). Floods rise against the deck; old bridges need
  maintenance.

### Tunnels

- **Realisation**: a road or rail segment with level `-1`, portals at both ends, a depth, a length.
  Drawn dashed or faded when the underground view is off, solid in the underground view.
- **Gameplay**: tunnels get past hills, rivers, built-up areas and protected green areas. They cost
  much more per metre than bridges, but they leave the surface free and keep noise and traffic
  underground. Ventilation, flooding (a tunnel under a river with a high flow), and a limit of the
  number of levels under one place (they must not cross each other at the same depth).

### Sewers

- **Realisation**: a separate **network** at level `-1`, not made of roads: pipes (polyline, diameter
  in mm, slope, material, flow capacity), manholes and junctions, pumping stations, treatment
  plants, and outfalls into rivers. Every building has a connection point on its nearest pipe.
- **Gameplay**: each building produces waste water by its use and size; rain adds storm water by
  the sealed surface around it (roads, roofs). A pipe has a capacity: if the flow exceeds it, the
  sewer backs up and the street floods. The player lays and upgrades pipes, places pumps and plants,
  and watches the river downstream (an outfall raises pollution; a river with a low flow suffers
  more). The underground view shows the pipes and their load (green to red).
- **Why a separate network**: it has its own rules (gravity flow, capacity) that roads and rails
  do not share. It needs only the level, the data model of a polyline with numbers, and the same
  selection and info panel.

All three need: the `level` on segments, an **underground view** toggle, ramps/portals as points, and
the crossing rule above. None of that exists yet.

## Roadmap

1. **World**: data types, the nesting City > District > Ward, a generated starting world with two
   cities, a river, rails with two stations, roads with lanes and widths, buildings with uses,
   greens of every kind. Invariant tests.
2. **Draw**: the 2D camera and the draw list; names by zoom level; headless PNG for checks.
3. **Select**: click, Shift+click, box, the red outline; the info panel; search.
4. **Play**: first actions on the selection (build, upgrade, demolish), a clock, simple statistics
   per ward.
5. **Later**: themes, saving and loading, sewers, tunnels, bridges, traffic, rain and rivers.

## What we take over from `main`

- Selection as the heart of the interface: red 1 px outline, Shift+click and Shift+drag, an info
  panel, search by name.
- Names along roads and rivers, drawn with a plate that fits the text exactly (1 px more than the ink).
- The habit of checking pictures headlessly (a PNG, no window) and of testing pure logic.
- The rule that one decision lives in one place (themes will be a palette over *roles*, not colours
  scattered in the drawing code).

## Working rules

See `CLAUDE.md` and `AGENTS.md` (identical): clean, small, modular, KISS, DRY, tested. Keep it
light: when in doubt, remove code instead of adding it.
