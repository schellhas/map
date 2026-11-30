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
    assert_eq!(w.cities.len(), 2);
    assert_eq!(w.districts.len(), 13);
    assert!(w.wards.len() >= 30, "only {} wards", w.wards.len());
    assert!(w.buildings.len() > 1500, "only {} buildings", w.buildings.len());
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
    for seed in 1..=6 {
        let w = generate(seed);
        assert!(w.buildings.len() > 1000, "seed {seed}: {} buildings", w.buildings.len());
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
        .chain(w.roads.iter().map(|o| o.name.as_str()))
        .chain(w.rivers.iter().map(|o| o.name.as_str()))
        .chain(w.lakes.iter().map(|o| o.name.as_str()))
        .chain(w.stations.iter().map(|o| o.name.as_str()))
        .collect();
    let unique: HashSet<_> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "a name is used twice");
    assert!(names.iter().all(|n| !n.is_empty()));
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
fn every_building_stands_inside_its_ward() {
    let w = world();
    for b in &w.buildings {
        let ward = w.ward(b.ward).expect("ward exists");
        assert!(b.footprint.corners().iter().all(|&c| ward.outline.contains(c)), "building {:?}", b.id);
        assert!(b.floors >= 1 && b.capacity > 0 && b.height_m() > 0.0);
        assert!((0.0..=1.0).contains(&b.condition));
    }
}

#[test]
fn buildings_do_not_overlap() {
    let w = world();
    let mut by_x: Vec<_> = w.buildings.iter().collect();
    by_x.sort_by(|a, b| a.footprint.center.x.total_cmp(&b.footprint.center.x));
    for (i, a) in by_x.iter().enumerate() {
        for b in by_x[i + 1..].iter().take_while(|b| b.footprint.center.x - a.footprint.center.x < 150.0) {
            if a.footprint.center.distance(b.footprint.center) < 150.0 {
                assert!(!a.footprint.overlaps(&b.footprint), "{:?} overlaps {:?}", a.id, b.id);
            }
        }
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
        assert!(w.lakes.iter().all(|l| !l.outline.contains(b.footprint.center)), "{:?} is in the water", b.id);
    }
}

#[test]
fn nothing_is_built_in_a_park() {
    let w = world();
    for park in w.greens.iter().filter(|g| g.kind == GreenKind::Park) {
        assert!(w.buildings.iter().all(|b| !park.outline.contains(b.footprint.center)));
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
fn the_river_flows_through_the_big_city() {
    let w = world();
    let big = w.cities.iter().max_by(|a, b| a.outline.area().total_cmp(&b.outline.area())).unwrap();
    let inside = w.rivers[0].path.iter().filter(|p| big.outline.contains(**p)).count();
    assert!(inside > 20, "only {inside} river points inside the big city");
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
fn the_cities_have_districts_of_every_kind() {
    let w = world();
    let big = w.cities.iter().max_by(|a, b| a.outline.area().total_cmp(&b.outline.area())).unwrap();
    let kinds: HashSet<_> = w.districts_of(big.id).map(|d| format!("{:?}", d.kind)).collect();
    for kind in [DistrictKind::Centre, DistrictKind::Commerce, DistrictKind::Government, DistrictKind::OldTown, DistrictKind::Housing, DistrictKind::Industry, DistrictKind::Suburb] {
        assert!(kinds.contains(&format!("{kind:?}")), "no {kind:?} district");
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
    let ((centre_floors, centre_density), (suburb_floors, suburb_density)) = (stats(DistrictKind::Centre), stats(DistrictKind::Suburb));
    assert!(centre_floors > 3.0 * suburb_floors, "{centre_floors} vs {suburb_floors} floors");
    assert!(centre_density > 5.0 * suburb_density, "{centre_density} vs {suburb_density} m2 of floor per m2 of ground");
    let (industry_floors, _) = stats(DistrictKind::Industry);
    assert!(industry_floors < 4.0);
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
fn the_world_has_streets_avenues_and_motorways_that_wind() {
    let w = world();
    for class in [RoadClass::Street, RoadClass::Avenue, RoadClass::Highway] {
        assert!(w.roads.iter().any(|r| r.class == class), "no {class:?}");
    }
    let widest = w.roads.iter().map(|r| r.width_m).fold(0.0, f32::max);
    assert!(widest >= 20.0);
    // A ring road is long and curved: its length is more than the distance across.
    let ring = w.roads.iter().find(|r| r.class == RoadClass::Highway && r.path.len() > 50).expect("a ring motorway");
    let (first, last) = (ring.path[0], ring.path[ring.path.len() - 1]);
    assert!(first.distance(last) < 1.0, "the ring closes");
}

#[test]
fn lists_are_sorted_by_id_so_lookups_work() {
    let w = world();
    assert!(w.cities.iter().all(|o| w.city(o.id) == Some(o)));
    assert!(w.districts.iter().all(|o| w.district(o.id) == Some(o)));
    assert!(w.wards.iter().all(|o| w.ward(o.id) == Some(o)));
    assert!(w.buildings.iter().all(|o| w.building(o.id) == Some(o)));
    assert!(w.roads.iter().all(|o| w.road(o.id) == Some(o)));
    assert!(w.rivers.iter().all(|o| w.river(o.id) == Some(o)));
    assert!(w.lakes.iter().all(|o| w.lake(o.id) == Some(o)));
    assert!(w.rails.iter().all(|o| w.rail(o.id) == Some(o)));
    assert!(w.stations.iter().all(|o| w.station(o.id) == Some(o)));
    assert!(w.greens.iter().all(|o| w.green(o.id) == Some(o)));
}
