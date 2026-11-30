# TODO

Rules for everything below: heavy work runs through `~/.claude/bin/capped`, one job at a time, with
hard time limits on test runs.

## Next (light on RAM, no data rebuild)

- [ ] **Wide roads**: ribbons by class (motorway about 14 m ... footway 2 m; an explicit `width` tag
  wins), drawn above the land and below everything else (water, green, buildings, boundaries, text,
  highlight). `lanes` is tagged on only 5.4 % of the roads (Kanto), so widths come from the class.
  Minimum width on screen about 1 px so roads never vanish when zoomed out.
- [ ] **Info panel** for the selection: name, kind, admin level, area or length computed from the
  geometry. Only data that nearly everything has (95-98 %, see the data principle in the README);
  sparse tags such as population may be shown where present but are never required.
- [x] **Search by name**: type, fly there, select (places, boundaries, bigger roads, water, parks from
  the coarse tiles; a full name index for small streets comes with the builder).
- [x] **Multi-select**: Shift+click toggles, Shift+drag selects everything named in the rectangle.
- [ ] Hover highlight; selecting unnamed things (buildings, unnamed roads) needs object ids in the tiles.
- [ ] **Menu**: sliders (grid strength, label size), language setting, remember settings between runs.
- [ ] **Label quality**: skip road names longer than the road, sea and ocean names, avoid duplicate
  labels for the same street in one view, language fallback by script.
- [ ] **Paper theme**: the horizon looks grainy in tilted globe view (far lines alias).
- [ ] **Bundled font** (free licence) instead of the system Noto CJK; lower case in the pixel UI font.
- [ ] **Real-data tests**: add a small extract at `data/test-extract.osm.pbf` (a few tens of MB) so
  the resume / equivalence tests run again.

## Needs RAM or long builds (do deliberately, one at a time)

- [ ] **Land missing at close zoom**: big filled areas (land, lakes, forests) are stored only in the
  tile of their bbox centre, so zoomed in far from it the land colour is gone. Work in progress on the
  branch `wip/land-clipping` (clip areas into every tile they cover, route them to every shard,
  at most 100 000 tiles per area and level). Open: the sharded tests hang (suspect: memory reservation
  for the bigger spool files); size of the archive and planet cost unmeasured. Alternative if it
  stays hard: clip only down to a middle level.
- [ ] **Rebuild Japan** with the new building levels and names (needs more than the 50 % memory cap
  today: peak 9.7 GB; build in pieces by region or lower the memory budget).
- [ ] **Planet build**: 96 GB, with checkpoints; check the relation phase with boundary relations.
- [ ] Planet-scale size of land, boundary outlines and names.

## Later

- [ ] Transliteration of names (Latin script) and Wikidata labels.
- [ ] Game rules on districts and streets (the point of the interactive map).
- [ ] Outline of the whole selected thing, not only the loaded part (name index).
