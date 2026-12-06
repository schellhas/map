# Progress (branch `light`)

State at the end of the last session. Everything below is committed and pushed; all tests pass
(`cargo test`: 176 unit tests, 25 world tests).

## Done

- Game: window (winit + softbuffer), tiny-skia raster, headless PNG (`light [seed] --screenshot f.png [x y scale]`),
  pan/zoom, selection, box select, info panel, search, labels, fps counter.
- Rendering: road lanes and dashed markings, rail tracks, junction discs (painted per road class),
  everything beyond the map edge covered.
- World: road graph with junctions (roads run from junction to junction), save format
  `src/world/format.rs` (text, round-trip tested; meant for saved games).
- **Procedural city generator, by seed** (`light 7` plays seed 7): replaced the old rings-and-spokes
  generator and the dropped Tokyo/OSM import (removed completely).
  - `site.rs`: seed decides river, city centre and size, lake, street angle, motorway side.
  - `field.rs`: tensor field (grid + radial + along the river), after Chen et al. 2008.
  - `streamlines.rs`: evenly spaced streamlines (Jobard/Lefer) = avenues and streets, both directions.
  - `graph.rs`: streets cut at crossings, dead ends pruned, faces = blocks.
  - `districts.rs`: Voronoi districts and wards, kinds by distance from the centre and the rail.
  - `lots.rs`: block inset, recursive lot subdivision, building footprints, keep clear of water/rail/motorway.
  - `city.rs`: wires it together; `network.rs`: rail, stations, motorway.

## Next (in this order)

1. ~~clippy~~ (clean).
2. Look at several seeds with `--screenshot` and fix flaws step by step (known: some blocks stay
   empty, motorway may touch the lake, no bridges drawn over the river, no street names on the map).
3. README: describe the new generator in "The starting world" (still mentions rings and spokes and a town).
4. ~~Main menu~~ done (`src/menu.rs`, `src/shell.rs`): "Oberbefehlshaber" with Singleplayer, Multiplayer,
   Sandbox, Map Creator, Settings, Quit. Singleplayer and Sandbox both start the generated world for
   now; Multiplayer, Map Creator and Settings show a "Coming soon" page. Settings done too
   (`src/settings.rs`, `src/form.rs` = switch / drop-down / slider widgets, `src/pacing.rs`,
   `src/list.rs`, `src/backend/ttf.rs`): font (pixel / DejaVu Sans Mono) and resolution as
   drop-downs, fps limit as a slider with an Unlimited switch, fullscreen and show fps as switches;
   saved to a text file. Not checked in a real
   window yet (only headless screenshots and tests).
5. Later: bridges, ramps for the motorway, one-way streets, crosswalks and signals.

## Map creator

Built and tested: `src/creator/` (`mix` sliders that add up to 100, `points`, `delaunay`, `network` =
the graph randomizer, `fill` = streets / districts / wards / automatic buildings with zone mix,
density and wealth, `store` = save / load / list / rename / delete), the page architecture
(`src/pages/`: main menu, settings, map picker, my maps, map actions, name dialog, confirm, notice,
creator editor and legacy auto editor) and the shell as a stack of pages. `Building` has a `quality` field (shabby to posh).

The Map Creator now opens the single graph editor directly; Auto, Manual and Hybrid are no longer
separate player-facing modes. The editor combines hand-built streets with automatic field filling,
shows a live edge-drag preview and labels every edge with its length. Saved maps can be played,
renamed and deleted through My maps; editing saved maps is not offered because the saved world format
does not retain the editable source graph. Possible later improvements: curved streets, water and
land cover, node dragging, undo, a bigger preview-panel font, and scrolling lists.

## Unified map creator

The full specification, decisions, architecture and work log are in **docs/MANUAL_CREATOR.md**.
The main-menu Map Creator entry opens the graph editor directly; its Fields page provides automatic
zoning/building fill. Edge previews update while dragging, and committed edges show their length.
Building placement includes viable lots from 8 m², supports 4 x 4 m lots with an 8 m² footprint,
and requires a full building side to face a nearby street. Density controls occupancy while a separate
size slider controls typical lot area (about 16 to 6,400 m²). Triangles can fit acute corners, and
skewed quadrilaterals vary the building shapes. The Fields page's Map appearance switch shows the
street-visible game map faded beneath its grid and controls. Saved maps use format version 2 for
polygonal footprints; version 1 rectangle maps remain readable.

## Tokyo from OpenStreetMap (rebuilt)

The OSM import tool (`tools/import`, own Cargo workspace) was rebuilt and committed; it makes
`assets/tokyo.map` (Marunouchi and Nihonbashi), which the game embeds and offers as "Tokyo
(Marunouchi)" in the map picker. Documents: `docs/OSM_IMPORT.md` (method, steps S0-S6, how to run,
known limitation: overlapping buildings) and `docs/ATTRIBUTES.md` (every attribute with its source:
direct / derived / guessed, with measured shares; 71 % of the building uses are guessed by height).
Next: S6 in `docs/OSM_IMPORT.md` (check PLATEAU as a source for building use and height).
