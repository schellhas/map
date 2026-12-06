# Attributes of the world objects, and where their values come from

Every object of the world (`src/world/`) carries numbers that mean something in the game. For the
**generated** worlds and the **creator** all of them are made by code. For a world made from
**OpenStreetMap (OSM)** (`docs/OSM_IMPORT.md`) many are in the data, some can be worked out from it,
and some are not in it at all and have to be **guessed**. This list says which is which, so that a
player or a developer knows what is real and what is made up.

Legend of the column *OSM import*:
- **direct**: taken from OSM as it is (geometry, names, tags that say it);
- **derived**: worked out from tags or geometry by a rule; right when the tag is there, a fallback
  rule when it is not (the fallback is a guess, the share of guesses is stated where known);
- **guessed**: not in OSM; a constant or a rule decides. Not real, but plausible, and the same on every
  import (no randomness unless it says so).

Numbers about how much of the data has a tag were counted on the piece of Tokyo that the importer cuts
(Marunouchi and Nihonbashi, 2 x 1.5 km): of 2592 street ways 34 % had `lanes`, 22 % `maxspeed`, 0.7 %
`width`, 39 % an English name.

## Road (a street from one junction to the next)

| Attribute | Meaning | OSM import | Rule |
|---|---|---|---|
| `name` | name of the street | direct (when named) | `name:en`, else `ref`, else "Unnamed street" etc. A street that runs on over several ways keeps one name |
| `class` | Alley / Street / Avenue / Highway | derived | from `highway=`: motorway = Highway; trunk, primary, secondary = Avenue; tertiary, residential, unclassified, living_street = Street; service (not parking aisles) = Alley. Footways, paths, tunnels are left out |
| `lanes` | lanes, both directions together | derived (34 %) / guessed | the `lanes` tag, rounded up to an even number; otherwise by class: Highway and Avenue 4, Street 2, Alley 1. Neighbouring ways of one street get the widest value (no bulges) |
| `width_m` | width incl. pavement | guessed | always computed with the game's `RoadClass::width_with_lanes`: the width of the class (Alley 4, Street 8, Avenue 24, Highway 36 m) plus 3.5 m for every lane more than the class has (or minus for fewer). The `width` tag (0.7 %) is not used. **Afterwards every street is narrowed so that no building touches it** (`tools/import/src/fit.rs`): its width becomes twice the distance to the nearest building, at least 2 m; lanes are reduced if their lines no longer fit. In the piece of Tokyo this narrowed 774 of 1844 streets (162 down to the 2 m minimum) |
| `speed_limit_kmh` | speed limit | derived (22 %) / guessed | `maxspeed`, else the class default (20 / 30 / 50 / 100) |
| `one_way` | one direction only | direct | `oneway=yes` |
| `surface` | asphalt, cobble, dirt | guessed | always asphalt |
| `sidewalks` | has pavements | guessed | by class (Street, Avenue yes) |
| `bike_lanes` | has bike lanes | guessed | always no (OSM has `cycleway=` for some; not read yet) |
| `parking` | street parking | guessed | always no |
| `condition` | 0 ruined to 1 new | guessed | constant 0.8 |
| `path` | the line | direct | the way, cut at junctions and at the edge of the map |

## Junction (where three or more roads meet)

| Attribute | OSM import | Rule |
|---|---|---|
| `position`, `roads` | direct | the node that three or more road ends share (shared OSM node) |
| `radius_m` | derived | half the widest road + 2 m |

## Building

| Attribute | Meaning | OSM import | Rule |
|---|---|---|---|
| `footprint` | shape on the ground | derived | 3 corners: that triangle; 4 corners and convex: that quadrilateral; otherwise (concave, 5 or more corners): the smallest enclosing rectangle, shrunk to the area of the footprint if it fills less than 75 % of it |
| `usage` | housing, office, commerce, industry, education, health, civic, culture | derived / guessed | in this order: the tags of the building (`building=`, `amenity`, `shop`, `office`); a shop or institution point inside its footprint (the most common one); the land-use area it lies in; at last the height (8+ floors office, 4+ commerce, else housing). **The most guessed attribute**: in the piece of Tokyo 15 % come from tags, 14 % from points inside, 0 % from land use (OSM has hardly any land-use areas in the centre), **71 % from the height** |
| `floors` | number of floors | derived / guessed | `building:levels`, else `height` / 3.2 m, else by footprint area (2000 m2 = 6, 600 m2 = 4, else 2) |
| `capacity` | people at a time | derived | floor area x floors x 0.8 / area per person of the usage |
| `age_years` | age | derived / guessed | from `start_date`, else 30 |
| `condition` | 0 ruin to 1 new | guessed | constant 0.8 |
| `quality` | 0 shabby to 1 posh (shop prices, rents) | guessed | by use and height: offices 0.65, civic and culture 0.6, commerce, education, health 0.55, housing 0.5, industry 0.3, plus 0.004 per floor (up to 30). Not in OSM |
| `ward` | the ward it stands in | derived | the smallest ward polygon that contains its middle, else the nearest |

## Water, green, rail

| Object / attribute | OSM import | Rule |
|---|---|---|
| Lake: `outline`, `name` | direct | `natural=water`, `waterway=riverbank`, reservoirs; multipolygons with holes (islands) are cut properly |
| Lake: `navigable` | derived | true for river banks |
| Lake: `depth_m`, `water_quality` | guessed | 3 m, 0.6 |
| River: `path`, `name` | direct | `waterway=river` / `canal` |
| River: `width_m` | derived / guessed | `width` tag, else 30 m (river) / 12 m (canal) |
| River: `flow_m3s`, `depth_m`, `water_quality`, `bank` | guessed | flow 40 (river) / 5 (canal), depth 3, quality 0.6, embanked |
| Green: `outline` | direct | parks, gardens, woods, grass, cemeteries |
| Green: `kind` | derived | from the tags (park, forest, meadow, farmland) |
| Green: `fertility`, `wetness`, `buildable` | guessed | defaults of the kind |
| Rail: `path` | direct | `railway=rail / light_rail / tram / narrow_gauge` on the surface (subways and tunnels are left out) |
| Rail: `tracks` | guessed | 1: OSM draws double track as two ways, each is one rail |
| Rail: `electrified` | derived | `electrified` tag, else yes |
| Rail: `kind`, `speed_limit_kmh`, `condition` | derived / guessed | tram or regional by tag; 80 km/h; 0.8 |
| Station: `name`, `position` | direct | `railway=station / halt` nodes with an English name, near a rail |
| Station: `platforms`, `passengers_per_hour`, `kind` | guessed | 2, 3000, regional |

## Names and areas

| Object | OSM import | Rule |
|---|---|---|
| City | guessed | one city for the piece of map; its name is typed in the importer ("Tokyo") |
| District | direct | the towns (administrative level 9) whose outline is whole inside the extract |
| Ward | direct | the blocks (chome, level 10); a town without blocks is one ward itself |
| District `kind` | derived | from what stands in it, by floor area: 40 % offices = Centre, 50 % offices and shops = Commerce, 25 % industry = Industry, 20 % public = Government, else Housing |

The ku (special wards of Tokyo, level 7) are not used: their outlines reach far beyond the piece and
are not whole in it.

## What is guessed most (and how to do better)

1. **`usage` of buildings** (71 % guessed by height in the piece of Tokyo, see above). In central
   Tokyo most buildings are only `building=yes`, and OSM has almost no land-use areas there, so the
   evidence of step S5 (points inside, land use) helps for 14 % only. The better source is the
   Japanese government's open 3D city model **PLATEAU**, which (as far as is known; **not checked yet**
   whether it covers the piece, and under which licence) has the use of every building for much of
   Tokyo. It would replace the guess for most buildings.
2. **`floors`** for the same buildings: OSM has levels or height for only part of them.
3. **`lanes` and `width_m`** of streets without a tag (about two thirds).
4. **`condition`, `quality`, `age_years`, `surface`, `parking`, `bike_lanes`**: not in OSM, constants
   or rules.

Randomness: the importer uses none. A rule decides, so the same import gives the same map.

## Generated and creator worlds

For worlds made by `generate` and by the map creator, **every** attribute above is made by code from
the seed and the settings (the creator: zone mix, density, wealth; per street: class, lanes, one-way
by the player). Nothing is "real"; it is all plausible by construction.
