# The manual map creator: design and work log

## Why this file is so detailed

The work on this was done under a usage limit: a session can stop at any time and a later session
(possibly another one, with no memory of this one) has to carry on. So this file says **what is
wanted** (the player's own words, kept close), **what was decided and why**, **what is done**, and
**exactly what to do next**. Every small step below is committed and pushed on its own, even when
the game does not run at that moment, so no work is ever lost. Read this file first, then
`PROGRESS.md` (the general state) and `README.md` (what the game is).

Language: the player talks German to the developer; everything in the game and in the code is English.

## What the player asked for (the specification)

A **manual** creator: the street network is built by hand. Filling the blocks between the streets
with buildings stays automatic (the code for that exists: `src/creator/fill.rs`).

Graph view, not the in-game look: the player sees **nodes and edges**, not junctions and roads.

Mouse:
- Left click on empty space: **add a node**.
- Drag from node A to node B: **create an edge** (a street). Dragging the same pair again **removes**
  the edge again (it is a toggle).
- Left click on a node: **removes the node** (and its edges) -- see "Open question 1" below.
- Left click on a node or an edge: **opens its properties** -- see "Open question 1".
- **Several edges can be selected** and then all get the same properties at once.

Edge properties (a few basics): lanes, highway or not, one-way, ... (see below for the list).

Grid:
- A grid is shown. Its size can be chosen from **1, 2, 4, 8, 10, 16, 20, 30, 32, 40, 50, 60, 64, 70,
  80, 90, 100, 128, 256, 512 m**.
- **Grid snap** can be switched on or off. On: nodes (and so edges) lie only on grid points of the
  chosen size. Off: anywhere.

No curved edges for now ("will come some day").

Fields (the blocks between the streets):
- Click into one to select it (the same selection as before in the game).
- **Shift + left click** selects several; they can then all be given the same attributes.
- Filling them with buildings is automatic (manual filling comes later).

## Creator direction

There is one Map Creator entry in the main menu, and it opens this graph editor directly. The graph
is built by hand; enclosed fields can then be filled automatically in the Fields page. Auto and
Hybrid are not separate player-facing modes. The older automatic network editor remains in the code
for now but is no longer reachable through the application UI. Saved maps can be played, renamed and
deleted from the editor's My maps page; editing a saved world is not offered because the saved format
does not retain the editable source graph.

## Decisions, assumptions and open questions

**Open question 1 (conflict in the spec).** The player wrote both "click a node: removes it" and
"click a node or an edge: opens properties". Both cannot be a plain click. **Decision (change it if
the player says otherwise):**
- a plain left click on a node or an edge **selects it and shows its properties**;
- a **double click** on a node **removes** it, and so does the **Delete** key on a selected node or
  edge (an edge is removed with Delete too, besides the drag toggle);
- **Shift + click** adds to / removes from the selection.

**Decision 2: dragging onto empty space** does nothing (the edge is only made between two existing
nodes, as asked). It would be natural to create a node there and the edge to it; not done because it
was not asked for. Easy to add later.

**Decision 3: edges must not cross.** The block finder (`generate::graph`) needs a planar graph. An
edge that would cross another edge is **refused** (with a short message in the panel). Alternative for
later: split both edges and put a node at the crossing.

**Decision 4: no loops, no double edges.** An edge from a node to itself is refused; two nodes have at
most one edge between them (dragging again removes it).

**Decision 5: nodes closer than a minimum** (0.5 m) are refused when snap is off, so two nodes are
never on top of each other. With snap on the grid point is the place; a node already on it is selected
instead of a second one being made.

**Decision 6: the graph view is its own drawing**, not the game's `draw_world`: grid lines, nodes as
dots, edges as lines (thicker for bigger roads, dashed for one-way arrows later), selection in red. It
has its own camera (`view::View`: pan with the middle mouse button or right drag, zoom with the wheel).

**Decision 7: the map has a fixed size**, chosen when the editor opens (Small 1 x 0.75 km, Medium
2 x 1.5 km, Large 4 x 3 km, like Auto). The ward layout and the plain tile that rectangle; nodes outside
it are refused.

**Edge properties (basics)**
- `class`: Alley / Street / Avenue / Highway (decides width, speed, look in the game);
- `lanes`: 1 to 8 (both directions together; 1 = a single lane);
- `one_way`: yes / no;
- later: speed limit, sidewalks, bike lane, parking (the `Road` struct already has them; they follow
  the class by default).
A new edge starts as a Street with 2 lanes, two-way.

**Field (block) attributes (basics, step S7):** the zone (Living, Commercial, Office, Industry,
Services, Culture, or Empty/Park). Fields without a choice take the zones of the automatic filling.

## Architecture (where the code goes)

Pure logic first, tested, then the screen (the project rule: everything but the backends is
testable without a window).

| Piece | File | What |
|---|---|---|
| grid sizes and snapping | `src/creator/grid.rs` | the list of sizes, `snap(point, size)`, the lines to draw |
| the editable graph | `src/creator/edit_graph.rs` | nodes, edges, properties, add / remove / toggle, hit tests, crossing check |
| graph to world | `src/creator/fill.rs` (extended) | street classes, lanes, one-way from the properties, then blocks and buildings as before |
| the screen | `src/pages/manual.rs` | `ManualEditor` page: graph view, mouse, panel |
| wiring | `src/pages/creator.rs` | the "Manual" entry opens the page |

Ids: elements of the edit graph have stable ids (`NodeId`, `EdgeId`, plain `u32` counters) so the
selection survives other changes. Indices into vectors are not used as identity.

## Step list and state

Each step: code + tests + this file updated + `cargo test` + `cargo clippy --all-targets` green
(or, if not possible, say so here) + one commit + `git push`.

| Step | What | State |
|---|---|---|
| S0 | commit and push everything done before; this design file | done |
| S1 | grid sizes and snapping (`creator/grid.rs`) | done |
| S2 | edit graph model (`creator/edit_graph.rs`) | done |
| S3 | edit graph to world conversion (props to roads) | done |
| S4 | `ManualEditor` page: graph view (grid, nodes, edges, camera) + "Manual" menu entry | done |
| S5 | mouse: add node, drag edge, toggle, double click removes | done |
| S6 | selection (click, shift) and edge properties panel | done |
| S7a | fields found from the graph (`creator/blocks.rs`) | done |
| S7b | zone per field in the automatic filling (`fill.rs` overrides) | done |
| S7c | fields page: select (click, Shift), set zone, density / building size / wealth, game-style preview, fill, save (`pages/fields.rs`) | done |

## How to continue (for a later session)

1. `git pull`, read this file, look at the table above for the first step that is not done.
2. `cargo test` and `cargo clippy --all-targets` must be green before you start.
3. Do that one step, update the table, commit with a message that names the step, push.
4. Never mark a step done that has no tests.
5. The game cannot be tried in a window by the developer tool (headless): screenshots of pages are
   made with the `--screenshot-*` options of the binary (`light --help` style usage text in
   `src/main.rs`). Add one for the manual editor in S4.

## Log

- S7c: `pages/fields.rs` (`FieldsEditor`), opened by the button "Fields >" of the graph editor (it gets a
  copy of the graph; Back returns with the graph as it was). Fields are drawn as polygons: dim if they
  follow the automatic zone layout, in the colour of their zone if the player chose one, dark if
  chosen empty. A click selects a field, Shift adds / takes out, empty space lets go; the Zone list
  (Automatic, the six zones, Empty) applies to all selected fields; Density and Wealth sliders (with
  words) as in Auto; "Fill buildings" shows the buildings (gone again when a setting changes); "Save
  map" fills if needed and opens the name dialog (`NameDialog::save`). 12 tests + 1 shell test.

## State at the end of the planned steps

All steps S0 to S7c are done. The main menu now opens this unified editor directly; edge previews
redraw as the cursor moves, and each edge has a length label in metres (kilometres from 1 km). The
editor also provides a My maps button. In Fields, Map appearance toggles a faded game-style map,
including roads, under the grid and field controls. Density controls occupancy while Building size
independently sets typical plot area (about 16 to 6,400 m²). Buildings require a full side facing a
nearby street; acute corners may receive triangular footprints. Saved worlds use format version 2
for polygonal footprints while version 1 rectangular saves remain readable. Possible next work (nothing of it asked for yet): curved edges (the
player said they will come); creating a node and an edge when an edge is dragged onto empty space; a
confirmation before leaving with unsaved work; loading a saved map back into the manual editor (the
map file holds the world, not the graph, so this needs the graph to be stored too -- e.g. a `graph`
section in the map file); undo / redo; moving a node by dragging; more edge properties (speed limit,
sidewalks, bike lane, parking: `Road` has them).

- S7b: `creator/fill.rs`: `BlockChoice` {Zone(z), Empty}, `BlockOverride {at, choice}` (a field is found
  by its middle within 1 m), `build_manual(graph, bounds, fill, overrides, seed)`. A chosen zone uses
  the zone's style (density / wealth of the fill settings still apply); Empty builds nothing (no park
  either). Fields without a choice follow the automatic zone layout.

- S7a: `creator/blocks.rs`: `blocks(&EditGraph)` finds the closed fields (faces of the planar graph, via
  `generate::graph`), `Block {ring, centroid, area}`, `block_at(blocks, point)` (smallest field that
  contains it). A field has no stable id: it is found again by its centroid after the graph changed
  (S7b uses that for the zone choices).

- S6: selection in `pages/manual.rs`. A click on a node or a street selects it; Shift adds / takes out;
  a click on empty space lets go (and adds a node). Selected things are red and bigger. The panel has a
  "Selection" section: how many ("2 streets, 1 node", "(mixed)" if their properties differ), Class
  (Alley / Street / Avenue / Highway), Lanes (1 to 8), One-way, Delete selected. A change applies only
  *that* property to *all* selected streets (the others keep their own values); the rows are dimmed
  unless a street is selected and show the first street's values. Backspace and Delete (the window maps
  Delete to Backspace) remove the selection; Escape lets go of the selection before it leaves the page.
  Ids that vanished are dropped from the selection. 9 more tests.

- S5: mouse tools in `pages/manual.rs`. Left press on empty space adds a node (snapped if snap is on;
  refused outside the map, or where a node is). Left press on a node starts a drag; letting go on
  another node toggles the edge (`EditGraph::toggle_edge`, default props), on empty space does
  nothing, on the same node counts as a click: a second click within 450 ms removes the node (Decision
  1). A yellow draft line follows the mouse while dragging and points at a node that is near. The panel
  shows the last message ("street added", "streets must not cross", ...). The map size row locks
  once the graph is not empty. 11 tests. NOT yet: selection of nodes/edges, properties (S6).
  Note: a single click on a node does nothing yet; in S6 it selects the node and opens its properties.

- S4: `pages/manual.rs` (`ManualEditor`): graph view with its own drawing (map area, grid lines at the
  chosen size via `grid::draw_step`, edges as lines whose thickness follows the class, nodes as
  orange squares), camera (wheel zooms at the mouse, middle button pans), side panel with Map size
  (only while the graph is empty), Grid size (list of the 20 sizes), Grid snap (switch), counts, Back.
  Menu: Map Creator > Manual opens it. New theme roles `MapArea`, `GridLine`, `GraphEdge`. Screenshot:
  `light --screenshot-manual f.png`. NOT yet: any mouse tool (S5), selection (S6), fields (S7).
  `ManualEditor::with_graph` exists for tests.

- S4a (preparation for S4): `View::fit_in(bounds, region, fill)` (the camera fits a map into a part of the
  screen; `Game::fit_to` uses it), and `pages::side_panel` / `pages::preview_area` (the layout that
  the Auto editor had, shared now with the manual editor).

- S3: `creator/fill.rs`: `network_from_graph`, `build_manual(graph, bounds, fill, seed)` (streets with the
  chosen class / lanes / one-way, then the usual areas and automatic filling). `RoadClass::
  width_with_lanes` (class width plus one lane's width per extra lane). The map has a fixed size
  (`bounds`) chosen at the start (Decision 7: nodes outside it are refused; default Medium 2 x 1.5 km).

- S2: `creator/edit_graph.rs`: `EditGraph` with `add_node` (refuses nodes closer than 0.5 m, the error
  names the existing one), `remove_node` (takes its edges along), `add_edge` / `toggle_edge` (refuses
  loops, double edges, crossings, running through a node, overlapping an edge), `remove_edge`,
  `node_at` / `edge_at` (hit tests with a tolerance), `change_props` (several edges at once),
  `EdgeProps` {class, lanes 1..=8, one_way}. Ids are never reused. 11 tests.

- S1: `creator/grid.rs`: `SIZES_M` (the 20 sizes), `snap`, `draw_step` (which grid lines to draw at a
  zoom: a power of two times the size, never closer than 8 px), `lines`. Default size 20 m.

- S0: everything before this (settings, menus as pages, auto creator, map store) committed as
  `94617c9`. This file written.
