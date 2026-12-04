//! The rules every generated world must obey.

use light::generate;
use light::geom::{distance_to_path, Point, Polygon};
use light::world::{DistrictKind, GreenKind, Id, RoadClass, World};
use std::collections::HashSet;

const SEED: u64 = 42;

fn world() -> World {
    generate(SEED)
}

fn area_sum<'a>(outlines: impl Iterator<Item = &'a Polygon>) -> f32 {
    outlines.map(Polygon::area).sum()
}

fn assert_close(a: f32, b: f32) {
    assert!((a - b).abs() <= b.abs() * 1e-3, "{a} is not close to {b}");
}

#[test]
fn the_world_has_everything() {
    let w = world();
    assert_eq!(w.cities.len(), 1);
    assert!(w.districts.len() >= 5, "only {} districts", w.districts.len());
    assert!(w.wards.len() >= 12, "only {} wards", w.wards.len());
    assert!(w.buildings.len() > 1000, "only {} buildings", w.buildings.len());
    assert_eq!(w.stations.len(), 2);
    assert!(w.lakes.len() >= 2 && !w.rivers.is_empty() && !w.rails.is_empty() && !w.greens.is_empty());
}

#[test]
fn same_seed_same_world_different_seed_different_world() {
    assert_eq!(generate(SEED), generate(SEED));
    assert_ne!(generate(SEED), generate(SEED + 1));
}

#[test]
fn many_seeds_give_valid_worlds() {
    for seed in 1..=12 {
        let w = generate(seed);
        assert!(w.buildings.len() > 700, "seed {seed}: {} buildings", w.buildings.len());
        assert!(w.rivers[0].path.iter().all(|p| w.bounds.contains(*p)), "seed {seed}: the river leaves the map");
        assert!(w.roads.iter().flat_map(|r| &r.path).all(|p| w.bounds.contains(*p)), "seed {seed}: a road leaves the map");
    }
}

#[test]
fn ids_are_unique_across_all_objects() {
    let w = world();
    let ids: Vec<Id> = [
        w.cities.iter().map(|o| o.id).collect::<Vec<_>>(),
        w.districts.iter().map(|o| o.id).collect(),
        w.wards.iter().map(|o| o.id).collect(),
        w.buildings.iter().map(|o| o.id).collect(),
        w.roads.iter().map(|o| o.id).collect(),
        w.junctions.iter().map(|o| o.id).collect(),
        w.rivers.iter().map(|o| o.id).collect(),
        w.lakes.iter().map(|o| o.id).collect(),
        w.rails.iter().map(|o| o.id).collect(),
        w.stations.iter().map(|o| o.id).collect(),
        w.greens.iter().map(|o| o.id).collect(),
    ]
    .concat();
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
}

#[test]
fn names_are_unique() {
    let w = world();
    let names: Vec<&str> = w
        .cities
        .iter()
        .map(|o| o.name.as_str())
        .chain(w.districts.iter().map(|o| o.name.as_str()))
        .chain(w.wards.iter().map(|o| o.name.as_str()))
        .chain(w.rivers.iter().map(|o| o.name.as_str()))
        .chain(w.lakes.iter().map(|o| o.name.as_str()))
        .chain(w.stations.iter().map(|o| o.name.as_str()))
        .collect();
    let unique: HashSet<_> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "a name is used twice");
    assert!(names.iter().all(|n| !n.is_empty()));
}

#[test]
fn the_edges_of_one_street_share_its_name_and_other_streets_have_other_names() {
    let w = world();
    // Every street is cut into edges that carry its name; names of different classes never clash.
    for class in [RoadClass::Street, RoadClass::Avenue] {
        let names: HashSet<&str> = w.roads.iter().filter(|r| r.class == class).map(|r| r.name.as_str()).collect();
        let other: HashSet<&str> = w.roads.iter().filter(|r| r.class != class).map(|r| r.name.as_str()).collect();
        assert!(names.len() > 5 && names.is_disjoint(&other), "{class:?}");
    }
}

#[test]
fn wards_tile_their_district_and_districts_tile_their_city() {
    let w = world();
    for district in &w.districts {
        assert_close(area_sum(w.wards_of(district.id).map(|ward| &ward.outline)), district.outline.area());
    }
    for city in &w.cities {
        assert_close(area_sum(w.districts_of(city.id).map(|d| &d.outline)), city.outline.area());
    }
}

#[test]
fn every_parent_exists() {
    let w = world();
    let cities: HashSet<Id> = w.cities.iter().map(|c| c.id).collect();
    let districts: HashSet<Id> = w.districts.iter().map(|d| d.id).collect();
    let wards: HashSet<Id> = w.wards.iter().map(|d| d.id).collect();
    assert!(w.districts.iter().all(|d| cities.contains(&d.city)));
    assert!(w.wards.iter().all(|x| districts.contains(&x.district)));
    assert!(w.buildings.iter().all(|b| wards.contains(&b.ward)));
    assert!(w.stations.iter().all(|s| w.rail(s.rail).is_some()));
}

#[test]
fn every_building_stands_in_or_next_to_its_ward() {
    let w = world();
    for b in &w.buildings {
        let ward = w.ward(b.ward).expect("ward exists");
        // A building belongs to the ward it stands in; at the rim of the city, to the nearest.
        assert!(ward.outline.contains(b.footprint.center()) || ward.outline.distance_to_boundary(b.footprint.center()) < 100.0, "building {:?}", b.id);
        assert!(b.floors >= 1 && b.capacity > 0 && b.height_m() > 0.0);
        assert!((0.0..=1.0).contains(&b.condition));
    }
}

#[test]
fn buildings_do_not_overlap() {
    let w = world();
    let mut by_x: Vec<_> = w.buildings.iter().collect();
    by_x.sort_by(|a, b| a.footprint.center().x.total_cmp(&b.footprint.center().x));
    for (i, a) in by_x.iter().enumerate() {
        for b in by_x[i + 1..].iter().take_while(|b| b.footprint.center().x - a.footprint.center().x < 150.0) {
            if a.footprint.center().distance(b.footprint.center()) < 150.0 {
                assert!(!a.footprint.overlaps(b.footprint), "{:?} overlaps {:?}", a.id, b.id);
            }
        }
    }
}

#[test]
fn every_building_has_a_side_facing_a_nearby_street() {
    let w = world();
    for building in &w.buildings {
        let points = building.footprint.points();
        let fronts_a_road = (0..points.len()).any(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            let midpoint = a.lerp(b, 0.5);
            w.roads.iter().any(|road| {
                let reach = road.width_m / 2.0 + 9.0;
                [a, midpoint, b].iter().all(|&p| distance_to_path(&road.path, p) <= reach)
            })
        });
        assert!(fronts_a_road, "building {:?} has no street-facing side", building.id);
    }
}

#[test]
fn buildings_keep_clear_of_streets_water_and_rails() {
    let w = world();
    for b in &w.buildings {
        for corner in b.footprint.corners() {
            for road in &w.roads {
                let clearance = road.width_m / 2.0 - 0.5;
                assert!(distance_to_path(&road.path, corner) >= clearance, "{:?} is on {}", b.id, road.name);
            }
            for river in &w.rivers {
                assert!(distance_to_path(&river.path, corner) > river.width_m / 2.0, "{:?} is in the river", b.id);
            }
            assert!(w.rails.iter().all(|r| distance_to_path(&r.path, corner) > 6.0), "{:?} is on the rail", b.id);
        }
        assert!(w.lakes.iter().all(|l| !l.outline.contains(b.footprint.center())), "{:?} is in the water", b.id);
    }
}

#[test]
fn nothing_is_built_in_a_park() {
    let w = world();
    for park in w.greens.iter().filter(|g| g.kind == GreenKind::Park) {
        assert!(w.buildings.iter().all(|b| !park.outline.contains(b.footprint.center())));
    }
}

#[test]
fn everything_lies_inside_the_map() {
    let w = world();
    let inside = |p: &Point| w.bounds.contains(*p);
    assert!(w.roads.iter().flat_map(|r| &r.path).all(inside));
    assert!(w.rivers.iter().flat_map(|r| &r.path).all(inside));
    assert!(w.rails.iter().flat_map(|r| &r.path).all(inside));
    assert!(w.greens.iter().flat_map(|g| &g.outline.points).all(inside));
    assert!(w.lakes.iter().flat_map(|l| &l.outline.points).all(inside));
    assert!(w.cities.iter().flat_map(|c| &c.outline.points).all(inside));
    assert!(w.buildings.iter().flat_map(|b| b.footprint.corners()).all(|p| w.bounds.contains(p)));
}

#[test]
fn stations_sit_on_their_rail() {
    let w = world();
    for s in &w.stations {
        let rail = w.rail(s.rail).expect("rail exists");
        assert!(distance_to_path(&rail.path, s.position) < 0.01);
    }
}

#[test]
fn the_river_runs_from_the_north_edge_into_the_sea() {
    let w = world();
    let river = &w.rivers[0];
    assert_eq!(river.path[0].y, 0.0);
    let sea = w.lakes.iter().find(|l| l.name.contains("Sea")).expect("a sea");
    assert!(sea.outline.contains(*river.path.last().unwrap()), "the river ends before the sea");
    assert!(river.path.windows(2).all(|p| p[1].y > p[0].y), "the river flows south");
}

#[test]
fn the_river_flows_through_the_city() {
    for seed in 1..=8 {
        let w = generate(seed);
        let inside = w.rivers[0].path.iter().filter(|p| w.cities[0].outline.contains(**p)).count();
        assert!(inside > 10, "seed {seed}: only {inside} river points inside the city");
    }
}

#[test]
fn every_spot_of_the_map_is_land_or_water() {
    let w = world();
    let plain = w.greens.iter().find(|g| g.kind == GreenKind::Plain).expect("a plain");
    assert_close(plain.outline.area(), w.bounds.width() * w.bounds.height());
    let kinds: HashSet<_> = w.greens.iter().map(|g| format!("{:?}", g.kind)).collect();
    assert!(kinds.len() >= 7, "only {kinds:?}");
}

#[test]
fn the_city_has_one_centre_shops_and_a_rim_for_every_seed() {
    for seed in 1..=12 {
        let w = generate(seed);
        let count = |kind: DistrictKind| w.districts.iter().filter(|d| d.kind == kind).count();
        assert_eq!(count(DistrictKind::Centre), 1, "seed {seed}");
        assert!(count(DistrictKind::Commerce) >= 1, "seed {seed}");
        assert!(count(DistrictKind::Housing) + count(DistrictKind::Suburb) >= 2, "seed {seed}");
    }
}

#[test]
fn the_centre_is_tall_and_dense_and_the_edge_is_low_and_loose() {
    let w = world();
    // Average floors, and the floor area built per square metre of ground (the density of use).
    let stats = |kind: DistrictKind| {
        let (mut floors, mut floor_area, mut ground) = (Vec::new(), 0.0, 0.0);
        for d in w.districts.iter().filter(|d| d.kind == kind) {
            ground += d.outline.area();
            for b in w.wards_of(d.id).flat_map(|ward| w.buildings_in(ward.id)) {
                floors.push(f32::from(b.floors));
                floor_area += b.footprint.area() * f32::from(b.floors);
            }
        }
        (floors.iter().sum::<f32>() / floors.len().max(1) as f32, floor_area / ground)
    };
    let ((centre_floors, centre_density), (housing_floors, housing_density)) = (stats(DistrictKind::Centre), stats(DistrictKind::Housing));
    assert!(centre_floors > 1.8 * housing_floors, "{centre_floors} vs {housing_floors} floors");
    assert!(centre_density > 1.5 * housing_density, "{centre_density} vs {housing_density} m2 of floor per m2 of ground");
}

#[test]
fn industry_has_the_biggest_buildings() {
    let w = world();
    let mean_area = |kind: DistrictKind| {
        let areas: Vec<f32> = w
            .districts
            .iter()
            .filter(|d| d.kind == kind)
            .flat_map(|d| w.wards_of(d.id))
            .flat_map(|ward| w.buildings_in(ward.id))
            .map(|b| b.footprint.area())
            .collect();
        areas.iter().sum::<f32>() / areas.len().max(1) as f32
    };
    assert!(mean_area(DistrictKind::Industry) > 2.0 * mean_area(DistrictKind::Housing));
}

#[test]
fn the_world_has_streets_avenues_and_a_motorway() {
    let w = world();
    for class in [RoadClass::Street, RoadClass::Avenue, RoadClass::Highway] {
        assert!(w.roads.iter().any(|r| r.class == class), "no {class:?}");
    }
    let motorway = w.roads.iter().find(|r| r.class == RoadClass::Highway).unwrap();
    let (first, last) = (motorway.path[0], motorway.path[motorway.path.len() - 1]);
    assert_eq!((first.x, last.x), (0.0, w.bounds.max.x), "the motorway runs from edge to edge");
    // A street winds: most are not straight.
    let winding = w.roads.iter().filter(|r| r.class == RoadClass::Street && r.path.len() > 6).filter(|r| {
        let (a, b) = (r.path[0], r.path[r.path.len() - 1]);
        let length: f32 = r.path.windows(2).map(|p| p[0].distance(p[1])).sum();
        length > a.distance(b) * 1.001
    });
    assert!(winding.count() > 20);
}

#[test]
fn lists_are_sorted_by_id_so_lookups_work() {
    let w = world();
    assert!(w.cities.iter().all(|o| w.city(o.id) == Some(o)));
    assert!(w.districts.iter().all(|o| w.district(o.id) == Some(o)));
    assert!(w.wards.iter().all(|o| w.ward(o.id) == Some(o)));
    assert!(w.buildings.iter().all(|o| w.building(o.id) == Some(o)));
    assert!(w.roads.iter().all(|o| w.road(o.id) == Some(o)));
    assert!(w.junctions.iter().all(|o| w.junction(o.id) == Some(o)));
    assert!(w.rivers.iter().all(|o| w.river(o.id) == Some(o)));
    assert!(w.lakes.iter().all(|o| w.lake(o.id) == Some(o)));
    assert!(w.rails.iter().all(|o| w.rail(o.id) == Some(o)));
    assert!(w.stations.iter().all(|o| w.station(o.id) == Some(o)));
    assert!(w.greens.iter().all(|o| w.green(o.id) == Some(o)));
}

#[test]
fn junctions_join_roads_that_end_there() {
    for seed in [42, 5] {
        let w = generate(seed);
        assert!(w.junctions.len() > 100, "seed {seed}: only {} junctions", w.junctions.len());
        for j in &w.junctions {
            assert!(j.roads.len() >= 3, "a junction needs three roads");
            for &id in &j.roads {
                let road = w.road(id).expect("the road exists");
                let ends = [road.path[0], road.path[road.path.len() - 1]];
                assert!(ends.iter().any(|e| e.distance(j.position) < 0.5), "{:?} is not at an end of {}", j.id, road.name);
                assert!(j.radius_m >= road.width_m / 2.0);
            }
        }
    }
}

#[test]
fn avenues_and_streets_meet() {
    let w = world();
    let class_of = |id| w.road(id).map(|r| r.class);
    let mixed = w.junctions.iter().filter(|j| j.roads.iter().any(|&r| class_of(r) == Some(RoadClass::Avenue)) && j.roads.iter().any(|&r| class_of(r) == Some(RoadClass::Street))).count();
    assert!(mixed > 10, "only {mixed} junctions of avenues and streets");
}

#[test]
fn a_junction_is_listed_once() {
    let w = world();
    for (i, a) in w.junctions.iter().enumerate() {
        assert!(w.junctions[i + 1..].iter().all(|b| a.position.distance(b.position) > 2.0));
    }
}
