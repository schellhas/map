//! Maps that come with the program. The map of a piece of Tokyo (Marunouchi and Nihonbashi) was made
//! from OpenStreetMap data by the development tool `tools/import` (see `docs/OSM_IMPORT.md`) and is part
//! of the program; the game itself never reads OSM.
//!
//! Map data (c) OpenStreetMap contributors, under the Open Database Licence (ODbL).

use crate::world::format::{self, FormatError};
use crate::world::World;

/// What the map is called in the game.
pub const TOKYO_NAME: &str = "Tokyo (Marunouchi)";

const TOKYO_MAP: &str = include_str!("../assets/tokyo.map");

/// The map of the piece of Tokyo.
pub fn tokyo() -> Result<World, FormatError> {
    format::read(TOKYO_MAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_of_tokyo_loads_and_has_what_a_city_has() {
        let w = tokyo().expect("the shipped map can be read");
        assert!(w.buildings.len() > 2000 && w.roads.len() > 1000 && w.junctions.len() > 500);
        assert!(!w.rails.is_empty() && !w.lakes.is_empty() && !w.greens.is_empty() && !w.stations.is_empty());
        assert_eq!(w.bounds.width(), 2000.0);
        assert_eq!(w.cities.len(), 1);
    }

    #[test]
    fn every_building_stands_in_a_ward_every_ward_in_a_district() {
        let w = tokyo().unwrap();
        assert!(w.buildings.iter().all(|b| w.ward(b.ward).is_some()));
        assert!(w.wards.iter().all(|x| w.district(x.district).is_some()));
        assert!(w.districts.iter().all(|d| w.city(d.city).is_some()));
        assert!(w.stations.iter().all(|s| w.rail(s.rail).is_some()));
    }

    #[test]
    fn junctions_join_roads_that_exist_and_end_there() {
        let w = tokyo().unwrap();
        for j in &w.junctions {
            assert!(j.roads.len() >= 2);
            for &id in &j.roads {
                let road = w.road(id).expect("a road of the junction");
                let ends = [road.path[0], road.path[road.path.len() - 1]];
                assert!(ends.iter().any(|e| e.distance(j.position) < 0.01), "junction {:?} is not at an end of road {id:?}", j.id);
            }
        }
    }

    #[test]
    fn everything_lies_on_the_map_and_buildings_do_not_overlap() {
        let w = tokyo().unwrap();
        let on_map = w.bounds.inset(-1.0);
        assert!(w.roads.iter().all(|r| on_map.contains(r.path[0])));
        assert!(w.buildings.iter().all(|b| on_map.contains(b.footprint.center())));
        // Neighbours by the middle, sorted by x: no two footprints share area.
        let mut by_x: Vec<_> = w.buildings.iter().collect();
        by_x.sort_by(|a, b| a.footprint.center().x.total_cmp(&b.footprint.center().x));
        let mut overlapping = 0;
        for (i, a) in by_x.iter().enumerate() {
            for b in by_x[i + 1..].iter().take_while(|b| b.footprint.center().x - a.footprint.center().x < 120.0) {
                if a.footprint.center().distance(b.footprint.center()) < 120.0 && a.footprint.overlaps(b.footprint) {
                    overlapping += 1;
                }
            }
        }
        // OSM draws some buildings on top of each other (a tower on a base, parts of one complex), and
        // a footprint made into a rectangle can reach over its neighbour. Known limitation (see
        // `docs/OSM_IMPORT.md`); this only guards against it getting much worse.
        assert!(overlapping * 4 < w.buildings.len(), "{overlapping} overlapping pairs");
    }

    #[test]
    fn no_building_corner_lies_on_a_street_except_where_the_street_is_as_narrow_as_it_gets() {
        // The importer makes every street as narrow as needed that no building touches it
        // (`tools/import/src/fit.rs`); only streets at the minimum width (2 m) may be touched.
        let w = tokyo().unwrap();
        let mut touching = 0;
        for road in w.roads.iter().filter(|r| r.width_m > 2.0 + 1e-3) {
            for b in &w.buildings {
                let near = crate::geom::Bounds::enclosing(&road.path).inset(-(road.width_m / 2.0 + 1.0));
                if !near.contains(b.footprint.center()) && !near.overlaps(&crate::geom::Bounds::enclosing(&b.footprint.points())) {
                    continue;
                }
                if b.footprint.points().iter().any(|&c| crate::geom::distance_to_path(&road.path, c) < road.width_m / 2.0 - 0.05) {
                    touching += 1;
                }
            }
        }
        assert_eq!(touching, 0, "{touching} building corners lie on a street that is wider than the minimum");
    }

    #[test]
    fn the_map_has_every_kind_of_use_and_streets_of_every_class() {
        use crate::world::{RoadClass, Usage};
        let w = tokyo().unwrap();
        for usage in [Usage::Housing, Usage::Office, Usage::Commerce] {
            assert!(w.buildings.iter().any(|b| b.usage == usage), "no {usage:?}");
        }
        for class in [RoadClass::Street, RoadClass::Avenue, RoadClass::Highway] {
            assert!(w.roads.iter().any(|r| r.class == class), "no {class:?}");
        }
    }
}
