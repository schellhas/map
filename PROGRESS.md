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
   window yet (only headless screenshots and tests). Next: the map editor.
5. Later: bridges, ramps for the motorway, one-way streets, crosswalks and signals.

## Map creator

Built and tested: `src/creator/` (`mix` sliders that add up to 100, `points`, `delaunay`, `network` =
the graph randomizer, `fill` = streets / districts / wards / automatic buildings with zone mix,
density and wealth, `store` = save / load / list / rename / delete), the page architecture
(`src/pages/`: main menu, settings, map picker, my maps, map actions, name dialog, confirm, notice,
creator menu, the auto editor with preview and street selection, "coming soon") and the shell as a
stack of pages. `Building` has a `quality` field (shabby to posh).

Next: the **Manual** and **Hybrid** creators (they exist as menu entries and say "Coming soon"; Edit
of a saved map goes to Hybrid). Ideas: curved streets and a "curviness" setting, water and land cover
in the creator, edge editing (class, delete) by the click that already selects a street, node
dragging, undo, a bigger font for the preview panel, scrolling lists instead of pages.

## Manual map creator (started)

The player decided to build the street network by hand (the random graph of Auto looked like a spider
web). The full specification, the decisions, the architecture and the step list with its state are in
**docs/MANUAL_CREATOR.md**. Work goes in small steps, each committed and pushed on its own.
