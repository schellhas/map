//! The text of the info panel: all data of the selected thing, sums for areas.

use crate::geom::path_length;
use crate::select::{self, Object, Selection};
use crate::world::{Building, Id, Usage, World};
use std::collections::BTreeMap;
use std::fmt::Debug;

/// Lines for the panel. The first line is the title.
pub fn describe(world: &World, selection: &Selection) -> Vec<String> {
    let objects: Vec<Object> = selection.iter().copied().collect();
    match objects[..] {
        [] => Vec::new(),
        [one] => describe_one(world, one),
        _ => describe_many(&objects),
    }
}

/// `LightForest` becomes `light forest`.
fn words(value: impl Debug) -> String {
    let mut out = String::new();
    for c in format!("{value:?}").chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn percent(value: f32) -> String {
    format!("{:.0} %", value * 100.0)
}

fn describe_many(objects: &[Object]) -> Vec<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for object in objects {
        *counts.entry(kind(*object)).or_default() += 1;
    }
    let mut lines = vec![format!("{} things selected", objects.len())];
    lines.extend(counts.into_iter().map(|(kind, n)| format!("{kind}: {n}")));
    lines
}

fn kind(object: Object) -> &'static str {
    match object {
        Object::City(_) => "Cities",
        Object::District(_) => "Districts",
        Object::Ward(_) => "Wards",
        Object::Building(_) => "Buildings",
        Object::Road(_) => "Roads",
        Object::River(_) => "Rivers",
        Object::Lake(_) => "Lakes",
        Object::Rail(_) => "Rails",
        Object::Station(_) => "Stations",
        Object::Green(_) => "Green areas",
    }
}

fn describe_one(world: &World, object: Object) -> Vec<String> {
    let lines = match object {
        Object::City(id) => world.city(id).map(|c| area(world, "City", &c.name, &ward_ids_of_city(world, id))),
        Object::District(id) => world.district(id).map(|d| area(world, &format!("District: {}", words(d.kind)), &d.name, &ward_ids_of_district(world, id))),
        Object::Ward(id) => world.ward(id).map(|w| area(world, "Ward", &w.name, &[id])),
        Object::Building(id) => world.building(id).map(|b| building(world, b)),
        Object::Road(id) => world.road(id).map(|r| {
            vec![
                r.name.clone(),
                format!("Class: {}", words(r.class)),
                format!("Lanes: {}", r.lanes),
                format!("Width: {:.0} m", r.width_m),
                format!("Speed limit: {} km/h", r.speed_limit_kmh),
                format!("One-way: {}", yes_no(r.one_way)),
                format!("Surface: {}", words(r.surface)),
                format!("Sidewalks: {}", yes_no(r.sidewalks)),
                format!("Bike lanes: {}", yes_no(r.bike_lanes)),
                format!("Parking: {}", yes_no(r.parking)),
                format!("Condition: {}", percent(r.condition)),
                format!("Length: {:.0} m", path_length(&r.path)),
            ]
        }),
        Object::River(id) => world.river(id).map(|r| {
            vec![
                r.name.clone(),
                "River".to_string(),
                format!("Flow: {:.0} m3/s", r.flow_m3s),
                format!("Depth: {:.1} m", r.depth_m),
                format!("Width: {:.0} m", r.width_m),
                format!("Navigable: {}", yes_no(r.navigable)),
                format!("Banks: {}", words(r.bank)),
                format!("Water quality: {}", percent(r.water_quality)),
                format!("Length: {:.0} m", path_length(&r.path)),
            ]
        }),
        Object::Lake(id) => world.lake(id).map(|l| {
            vec![
                l.name.clone(),
                "Lake or sea".to_string(),
                format!("Depth: {:.0} m", l.depth_m),
                format!("Navigable: {}", yes_no(l.navigable)),
                format!("Water quality: {}", percent(l.water_quality)),
                format!("Area: {:.0} ha", l.outline.area() / 10_000.0),
            ]
        }),
        Object::Rail(id) => world.rail(id).map(|r| {
            vec![
                "Rail".to_string(),
                format!("Kind: {}", words(r.kind)),
                format!("Tracks: {}", r.tracks),
                format!("Electrified: {}", yes_no(r.electrified)),
                format!("Speed limit: {} km/h", r.speed_limit_kmh),
                format!("Condition: {}", percent(r.condition)),
                format!("Length: {:.0} m", path_length(&r.path)),
            ]
        }),
        Object::Station(id) => world.station(id).map(|s| {
            vec![
                s.name.clone(),
                format!("Station: {}", words(s.kind)),
                format!("Platforms: {}", s.platforms),
                format!("Capacity: {}/h", s.passengers_per_hour),
            ]
        }),
        Object::Green(id) => world.green(id).map(|g| {
            vec![
                format!("Green area: {}", words(g.kind)),
                format!("Buildable: {}", yes_no(g.buildable)),
                format!("Fertility: {}", percent(g.fertility)),
                format!("Wetness: {}", percent(g.wetness)),
                format!("Size: {:.1} ha", g.outline.area() / 10_000.0),
            ]
        }),
    };
    lines.unwrap_or_else(|| vec!["(gone)".to_string()])
}

fn building(world: &World, b: &Building) -> Vec<String> {
    let ward = world.ward(b.ward).map_or("?", |w| w.name.as_str());
    let size = b.footprint.rectangle().map_or_else(|| {
        let shape = match b.footprint {
            crate::world::Footprint::Triangle(_) => "Triangle",
            crate::world::Footprint::Quadrilateral(_) => "Irregular",
            crate::world::Footprint::Rectangle(_) => unreachable!(),
        };
        format!("{shape}, {:.0} m²", b.footprint.area())
    }, |r| format!("{:.0} x {:.0} m", r.length, r.depth));
    vec![
        format!("Building: {}", words(b.usage)),
        format!("Floors: {} ({:.1} m)", b.floors, b.height_m()),
        format!("Size: {size}"),
        format!("Capacity: {} people", b.capacity),
        format!("Age: {} years", b.age_years),
        format!("Condition: {}", percent(b.condition)),
        format!("Ward: {ward}"),
    ]
}

fn ward_ids_of_district(world: &World, district: Id) -> Vec<Id> {
    world.wards_of(district).map(|w| w.id).collect()
}

fn ward_ids_of_city(world: &World, city: Id) -> Vec<Id> {
    world.districts_of(city).flat_map(|d| ward_ids_of_district(world, d.id)).collect()
}

/// An area with the sums of everything inside its wards.
fn area(world: &World, level: &str, name: &str, wards: &[Id]) -> Vec<String> {
    let buildings: Vec<&Building> = world.buildings.iter().filter(|b| wards.contains(&b.ward)).collect();
    let people = |housing: bool| -> u32 {
        buildings.iter().filter(|b| (b.usage == Usage::Housing) == housing).map(|b| b.capacity).sum()
    };
    let mut by_usage: BTreeMap<String, usize> = BTreeMap::new();
    for b in &buildings {
        *by_usage.entry(words(b.usage)).or_default() += 1;
    }
    let mut lines = vec![
        name.to_string(),
        level.to_string(),
        format!("Wards: {}", wards.len()),
        format!("Buildings: {}", buildings.len()),
        format!("Residents: {}", people(true)),
        format!("Jobs and visitors: {}", people(false)),
    ];
    lines.extend(by_usage.into_iter().map(|(usage, n)| format!("  {usage}: {n}")));
    lines
}

/// The name of the thing, for lists (search results).
pub fn title(world: &World, object: Object) -> String {
    select::name(world, object).map_or_else(|| kind(object).to_string(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::generate;

    fn selected(object: Object) -> Selection {
        let mut s = Selection::default();
        s.set(object);
        s
    }

    #[test]
    fn nothing_selected_has_no_text() {
        assert!(describe(&generate(1), &Selection::default()).is_empty());
    }

    #[test]
    fn words_splits_camel_case() {
        assert_eq!(words(crate::world::GreenKind::LightForest), "light forest");
        assert_eq!(words(Usage::Housing), "housing");
    }

    #[test]
    fn a_building_shows_its_data() {
        let w = generate(1);
        let b = &w.buildings[0];
        let lines = describe(&w, &selected(Object::Building(b.id)));
        assert!(lines[0].starts_with("Building: "));
        assert!(lines.iter().any(|l| l.starts_with("Capacity: ")));
        assert!(lines.iter().any(|l| l.starts_with("Ward: ") && !l.contains('?')));
    }

    #[test]
    fn a_city_sums_up_its_buildings() {
        let w = generate(1);
        let city = &w.cities[0];
        let lines = describe(&w, &selected(Object::City(city.id)));
        assert_eq!(lines[0], city.name);
        let wards: usize = w.districts_of(city.id).map(|d| w.wards_of(d.id).count()).sum();
        assert!(lines.contains(&format!("Wards: {wards}")));
        let in_city: usize = w.districts_of(city.id).flat_map(|d| w.wards_of(d.id)).map(|ward| w.buildings_in(ward.id).count()).sum();
        assert!(lines.contains(&format!("Buildings: {in_city}")));
    }

    #[test]
    fn every_kind_of_object_has_a_title_line() {
        let w = generate(1);
        let objects = [
            Object::District(w.districts[0].id),
            Object::Ward(w.wards[0].id),
            Object::Road(w.roads[0].id),
            Object::River(w.rivers[0].id),
            Object::Rail(w.rails[0].id),
            Object::Station(w.stations[0].id),
            Object::Green(w.greens[0].id),
        ];
        for object in objects {
            assert!(describe(&w, &selected(object)).len() >= 4, "{object:?}");
        }
    }

    #[test]
    fn several_things_are_counted_by_kind() {
        let w = generate(1);
        let mut s = Selection::default();
        s.add_all([Object::Building(w.buildings[0].id), Object::Building(w.buildings[1].id), Object::River(w.rivers[0].id)]);
        let lines = describe(&w, &s);
        assert_eq!(lines[0], "3 things selected");
        assert!(lines.contains(&"Buildings: 2".to_string()));
        assert!(lines.contains(&"Rivers: 1".to_string()));
    }

    #[test]
    fn a_missing_thing_is_reported() {
        let w = generate(1);
        assert_eq!(describe(&w, &selected(Object::Building(Id(u32::MAX)))), vec!["(gone)".to_string()]);
    }

    #[test]
    fn lines_fit_the_panel() {
        let w = generate(1);
        for b in w.buildings.iter().take(50) {
            assert!(describe(&w, &selected(Object::Building(b.id))).iter().all(|l| l.len() <= 33));
        }
    }
}
