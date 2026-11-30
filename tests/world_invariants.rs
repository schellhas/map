//! The rules every generated world must obey.

use light::generate;
use light::geom::{distance_to_path, Polygon};
use light::world::{Id, World};
use std::collections::HashSet;

const SEED: u64 = 42;

fn world() -> World {
    generate(SEED)
}

fn area_sum<'a>(outlines: impl Iterator<Item = &'a Polygon>) -> f32 {
    outlines.map(Polygon::area).sum()
}

fn assert_close(a: f32, b: f32) {
    assert!((a - b).abs() <= b.abs() * 1e-4, "{a} is not close to {b}");
}

#[test]
fn the_world_is_not_empty() {
    let w = world();
    assert_eq!(w.cities.len(), 2);
    assert_eq!(w.districts.len(), 4);
    assert_eq!(w.wards.len(), 24);
    assert!(w.buildings.len() > 1000, "only {} buildings", w.buildings.len());
    assert_eq!(w.stations.len(), 2);
    assert!(!w.rivers.is_empty() && !w.rails.is_empty() && !w.greens.is_empty());
}

#[test]
fn same_seed_same_world_different_seed_different_world() {
    assert_eq!(generate(SEED), generate(SEED));
    assert_ne!(generate(SEED), generate(SEED + 1));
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
        .chain(w.stations.iter().map(|o| o.name.as_str()))
        .collect();
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
    assert!(names.iter().all(|n| !n.is_empty()));
}

#[test]
fn wards_tile_their_district_and_districts_tile_their_city() {
    let w = world();
    for district in &w.districts {
        let wards = w.wards_of(district.id).map(|ward| &ward.outline);
        assert_close(area_sum(wards), district.outline.area());
    }
    for city in &w.cities {
        let districts = w.districts_of(city.id).map(|d| &d.outline);
        assert_close(area_sum(districts), city.outline.area());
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
}

#[test]
fn every_building_stands_inside_its_ward() {
    let w = world();
    for b in &w.buildings {
        let ward = w.wards.iter().find(|x| x.id == b.ward).expect("ward exists");
        assert!(b.footprint.corners().iter().all(|&c| ward.outline.contains(c)), "building {:?}", b.id);
        assert!(b.floors >= 1 && b.capacity > 0 && b.height_m() > 0.0);
        assert!((0.0..=1.0).contains(&b.condition));
    }
}

#[test]
fn buildings_do_not_overlap() {
    let w = world();
    for ward in &w.wards {
        let boxes: Vec<_> = w
            .buildings_in(ward.id)
            .map(|b| {
                let c = b.footprint.corners();
                (c[0].x, c[0].y, c[2].x, c[2].y)
            })
            .collect();
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                let apart = a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1;
                assert!(apart, "overlap in ward {:?}", ward.id);
            }
        }
    }
}

#[test]
fn everything_lies_inside_the_map() {
    let w = world();
    let inside = |p: &light::geom::Point| w.bounds.contains(*p);
    assert!(w.roads.iter().flat_map(|r| &r.path).all(inside));
    assert!(w.rivers.iter().flat_map(|r| &r.path).all(inside));
    assert!(w.rails.iter().flat_map(|r| &r.path).all(inside));
    assert!(w.greens.iter().flat_map(|g| &g.outline.points).all(inside));
    assert!(w.buildings.iter().flat_map(|b| b.footprint.corners()).all(|p| w.bounds.contains(p)));
}

#[test]
fn stations_sit_on_their_rail() {
    let w = world();
    for s in &w.stations {
        let rail = w.rails.iter().find(|r| r.id == s.rail).expect("rail exists");
        assert!(distance_to_path(&rail.path, s.position) < 0.01);
    }
}

#[test]
fn the_river_keeps_clear_of_the_cities() {
    let w = world();
    let river = &w.rivers[0];
    for b in &w.buildings {
        assert!(distance_to_path(&river.path, b.footprint.center) > river.width_m);
    }
}

#[test]
fn the_world_covers_all_green_kinds_and_road_classes() {
    use light::world::{GreenKind, RoadClass};
    let w = world();
    let kinds: HashSet<_> = w.greens.iter().map(|g| format!("{:?}", g.kind)).collect();
    assert_eq!(kinds.len(), 6);
    for class in [RoadClass::Alley, RoadClass::Street, RoadClass::Avenue, RoadClass::Highway] {
        assert!(w.roads.iter().any(|r| r.class == class), "no {class:?}");
    }
    assert!(w.greens.iter().any(|g| g.kind == GreenKind::Swamp && !g.buildable));
}
