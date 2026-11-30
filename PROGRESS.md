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

1. `cargo clippy --all-targets` (not run after the generator rewrite; expect a few warnings, e.g.
   `too_many_arguments` in `landscape::place`, unused `Graph::degrees` and `MINOR_STREET_SUFFIXES`).
2. Look at several seeds with `--screenshot` and fix flaws step by step (known: some blocks stay
   empty, motorway may touch the lake, no bridges drawn over the river, no street names on the map).
3. README: describe the new generator in "The starting world" (still mentions rings and spokes and a town).
4. Menu: Continue / Settings / Quit; settings: fullscreen toggle, resolution, fps limiter with
   "unlimited", stored in a small text settings file.
5. Later: bridges, ramps for the motorway, one-way streets, crosswalks and signals.
