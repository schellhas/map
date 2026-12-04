//! Selecting things on the map: hit testing, box selection, the selection set and search by name.

use crate::geom::{distance_to_path, Bounds, Point, Polygon};
use crate::world::{AreaLevel, Building, Id, River, Road, RoadClass, World};

/// A reference to one thing in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    City(Id),
    District(Id),
    Ward(Id),
    Building(Id),
    Road(Id),
    River(Id),
    Lake(Id),
    Rail(Id),
    Station(Id),
    Green(Id),
}

/// The line that is drawn around (or along) a selected thing.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Closed(Vec<Point>),
    Open(Vec<Point>),
    Spot(Point),
}

impl Shape {
    pub fn bounds(&self) -> Bounds {
        match self {
            Self::Closed(points) | Self::Open(points) => Bounds::enclosing(points),
            Self::Spot(p) => Bounds::enclosing(&[*p]),
        }
    }
}

/// The things the player has selected, in the order they were added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection(Vec<Object>);

impl Selection {
    pub fn iter(&self) -> impl Iterator<Item = &Object> {
        self.0.iter()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Selects only `object`.
    pub fn set(&mut self, object: Object) {
        self.0.clear();
        self.0.push(object);
    }

    /// Adds `object`, or removes it when it is already selected.
    pub fn toggle(&mut self, object: Object) {
        match self.0.iter().position(|o| *o == object) {
            Some(i) => {
                self.0.remove(i);
            }
            None => self.0.push(object),
        }
    }

    /// Adds all `objects` that are not selected yet.
    pub fn add_all(&mut self, objects: impl IntoIterator<Item = Object>) {
        for object in objects {
            if !self.0.contains(&object) {
                self.0.push(object);
            }
        }
    }
}

/// The thing at `p`. Small things win over big ones: a station over a building over a road ...
/// over water over the named area (of the given level) under it over the land cover.
/// `tolerance_m` is how far from a line or a point a click still counts.
///
/// Zoomed out (cities and districts) the small things are not worth aiming at: only stations,
/// rails, rivers, the big roads, water and the areas can be picked. Buildings and streets are
/// picked at the ward level.
pub fn pick(world: &World, p: Point, tolerance_m: f32, level: AreaLevel) -> Option<Object> {
    let detail = level == AreaLevel::Ward;
    let station = || world.stations.iter().find(|s| s.position.distance(p) <= tolerance_m).map(|s| Object::Station(s.id));
    let building = || {
        if !detail {
            return None;
        }
        let hit = |b: &&Building| Polygon::new(b.footprint.corners().to_vec()).contains(p);
        world.buildings.iter().find(hit).map(|b| Object::Building(b.id))
    };
    let road = || {
        let reaches = |r: &&Road| distance_to_path(&r.path, p) <= r.width_m / 2.0 + tolerance_m;
        let wanted = |r: &&Road| detail || r.class >= RoadClass::Avenue;
        world.roads.iter().filter(wanted).filter(reaches).max_by_key(|r| r.class).map(|r| Object::Road(r.id))
    };
    let rail = || world.rails.iter().find(|r| distance_to_path(&r.path, p) <= tolerance_m).map(|r| Object::Rail(r.id));
    let river = || {
        let reaches = |r: &&River| distance_to_path(&r.path, p) <= r.width_m / 2.0 + tolerance_m;
        world.rivers.iter().find(reaches).map(|r| Object::River(r.id))
    };
    let lake = || world.lakes.iter().find(|l| l.outline.contains(p)).map(|l| Object::Lake(l.id));
    // The smallest land cover wins: a forest over the plain it lies on.
    let green = || {
        let covering = world.greens.iter().filter(|g| g.outline.contains(p));
        covering.min_by(|a, b| a.outline.area().total_cmp(&b.outline.area())).map(|g| Object::Green(g.id))
    };

    station()
        .or_else(building)
        .or_else(road)
        .or_else(rail)
        .or_else(river)
        .or_else(lake)
        .or_else(|| area_at(world, p, level))
        .or_else(green)
}

fn area_at(world: &World, p: Point, level: AreaLevel) -> Option<Object> {
    match level {
        AreaLevel::City => world.cities.iter().find(|a| a.outline.contains(p)).map(|a| Object::City(a.id)),
        AreaLevel::District => world.districts.iter().find(|a| a.outline.contains(p)).map(|a| Object::District(a.id)),
        AreaLevel::Ward => world.wards.iter().find(|a| a.outline.contains(p)).map(|a| Object::Ward(a.id)),
    }
}

/// Everything that lies completely inside `area`. Named areas only count at the given level.
pub fn pick_in(world: &World, area: Bounds, level: AreaLevel) -> Vec<Object> {
    let inside = |points: &[Point]| area.encloses(&Bounds::enclosing(points));
    let mut found = Vec::new();
    found.extend(world.stations.iter().filter(|s| area.contains(s.position)).map(|s| Object::Station(s.id)));
    found.extend(world.buildings.iter().filter(|b| inside(&b.footprint.corners())).map(|b| Object::Building(b.id)));
    found.extend(world.roads.iter().filter(|r| inside(&r.path)).map(|r| Object::Road(r.id)));
    found.extend(world.rails.iter().filter(|r| inside(&r.path)).map(|r| Object::Rail(r.id)));
    found.extend(world.rivers.iter().filter(|r| inside(&r.path)).map(|r| Object::River(r.id)));
    found.extend(world.lakes.iter().filter(|l| inside(&l.outline.points)).map(|l| Object::Lake(l.id)));
    found.extend(world.greens.iter().filter(|g| inside(&g.outline.points)).map(|g| Object::Green(g.id)));
    match level {
        AreaLevel::City => found.extend(world.cities.iter().filter(|a| inside(&a.outline.points)).map(|a| Object::City(a.id))),
        AreaLevel::District => found.extend(world.districts.iter().filter(|a| inside(&a.outline.points)).map(|a| Object::District(a.id))),
        AreaLevel::Ward => found.extend(world.wards.iter().filter(|a| inside(&a.outline.points)).map(|a| Object::Ward(a.id))),
    }
    found
}

/// The outline of a thing, or `None` when it is not in the world.
pub fn shape(world: &World, object: Object) -> Option<Shape> {
    Some(match object {
        Object::City(id) => Shape::Closed(world.city(id)?.outline.points.clone()),
        Object::District(id) => Shape::Closed(world.district(id)?.outline.points.clone()),
        Object::Ward(id) => Shape::Closed(world.ward(id)?.outline.points.clone()),
        Object::Building(id) => Shape::Closed(world.building(id)?.footprint.corners().to_vec()),
        Object::Green(id) => Shape::Closed(world.green(id)?.outline.points.clone()),
        Object::Road(id) => Shape::Open(world.road(id)?.path.clone()),
        Object::River(id) => Shape::Open(world.river(id)?.path.clone()),
        Object::Lake(id) => Shape::Closed(world.lake(id)?.outline.points.clone()),
        Object::Rail(id) => Shape::Open(world.rail(id)?.path.clone()),
        Object::Station(id) => Shape::Spot(world.station(id)?.position),
    })
}

/// The name of a thing, if it has one.
pub fn name(world: &World, object: Object) -> Option<&str> {
    Some(match object {
        Object::City(id) => &world.city(id)?.name,
        Object::District(id) => &world.district(id)?.name,
        Object::Ward(id) => &world.ward(id)?.name,
        Object::Road(id) => &world.road(id)?.name,
        Object::River(id) => &world.river(id)?.name,
        Object::Lake(id) => &world.lake(id)?.name,
        Object::Station(id) => &world.station(id)?.name,
        Object::Building(_) | Object::Rail(_) | Object::Green(_) => return None,
    })
}

/// All named things whose name contains `query` (ignoring case), cities first, then smaller ones.
/// Alleys are left out: there are too many and they are named after their ward.
pub fn search(world: &World, query: &str) -> Vec<Object> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let named: Vec<Object> = world
        .cities
        .iter()
        .map(|o| Object::City(o.id))
        .chain(world.districts.iter().map(|o| Object::District(o.id)))
        .chain(world.wards.iter().map(|o| Object::Ward(o.id)))
        .chain(world.rivers.iter().map(|o| Object::River(o.id)))
        .chain(world.lakes.iter().map(|o| Object::Lake(o.id)))
        .chain(world.stations.iter().map(|o| Object::Station(o.id)))
        .chain(
            world
                .roads
                .iter()
                .filter(|r| r.class != RoadClass::Alley)
                .map(|o| Object::Road(o.id)),
        )
        .collect();
    named
        .into_iter()
        .filter(|&o| name(world, o).is_some_and(|n| n.to_lowercase().contains(&query)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::generate;
    use crate::world::RoadClass;

    fn world() -> World {
        generate(7)
    }

    #[test]
    fn selection_set_toggle_and_add_all() {
        let (a, b) = (Object::Building(Id(1)), Object::Building(Id(2)));
        let mut s = Selection::default();
        s.set(a);
        s.toggle(b);
        assert_eq!(s.len(), 2);
        s.toggle(a);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), vec![b]);
        s.add_all([a, b]);
        assert_eq!(s.len(), 2);
        s.clear();
        assert!(s.is_empty());
    }

    #[test]
    fn clicking_a_building_picks_it() {
        let w = world();
        let b = &w.buildings[10];
        assert_eq!(pick(&w, b.footprint.center(), 1.0, AreaLevel::Ward), Some(Object::Building(b.id)));
    }

    /// A point beyond the edge of the map: nothing is there.
    fn off_the_map() -> Point {
        Point::new(-50.0, -50.0)
    }

    /// A point on open land: nothing but the plain lies under it.
    fn open_land(w: &World) -> Point {
        (0..30)
            .flat_map(|x| (0..22).map(move |y| Point::new(60.0 + x as f32 * 130.0, 60.0 + y as f32 * 130.0)))
            .find(|&p| matches!(pick(w, p, 1.0, AreaLevel::Ward), Some(Object::Green(id)) if w.green(id).unwrap().kind == crate::world::GreenKind::Plain))
            .expect("a map has open land")
    }

    #[test]
    fn clicking_a_road_near_its_line_picks_it() {
        let w = world();
        let ring = w.roads.iter().find(|r| r.class == RoadClass::Highway).unwrap();
        let on_line = ring.path[ring.path.len() / 3];
        let picked = pick(&w, on_line, 1.0, AreaLevel::Ward);
        assert!(matches!(picked, Some(Object::Road(_))), "{picked:?}");
        assert_eq!(pick(&w, on_line, 1.0, AreaLevel::City), picked, "big roads can be picked zoomed out too");
    }

    #[test]
    fn streets_and_buildings_are_picked_close_up_only() {
        let w = world();
        let b = &w.buildings[10];
        assert_eq!(pick(&w, b.footprint.center(), 1.0, AreaLevel::Ward), Some(Object::Building(b.id)));
        let zoomed_out = pick(&w, b.footprint.center(), 1.0, AreaLevel::District);
        assert!(matches!(zoomed_out, Some(Object::District(_))), "{zoomed_out:?}");
    }

    #[test]
    fn clicking_free_ground_in_a_city_picks_the_area_of_the_level() {
        let w = world();
        let city = &w.cities[0];
        let bounds = Bounds::enclosing(&city.outline.points);
        let found = (0..60).flat_map(|x| (0..60).map(move |y| (x, y))).find_map(|(x, y)| {
            let p = Point::new(bounds.min.x + x as f32 * bounds.width() / 60.0, bounds.min.y + y as f32 * bounds.height() / 60.0);
            match (pick(&w, p, 0.5, AreaLevel::Ward), pick(&w, p, 0.5, AreaLevel::District), pick(&w, p, 0.5, AreaLevel::City)) {
                (Some(Object::Ward(ward)), Some(Object::District(district)), Some(Object::City(c))) => Some((ward, district, c)),
                _ => None,
            }
        });
        let (ward, district, c) = found.expect("some free ground exists inside a city");
        assert_eq!(w.ward(ward).unwrap().district, district);
        assert_eq!(w.district(district).unwrap().city, c);
    }

    #[test]
    fn clicking_the_open_plain_picks_the_plain_but_beyond_the_map_nothing() {
        let w = world();
        let p = open_land(&w);
        assert!(matches!(pick(&w, p, 1.0, AreaLevel::Ward), Some(Object::Green(_))));
        assert_eq!(pick(&w, off_the_map(), 1.0, AreaLevel::Ward), None);
    }

    #[test]
    fn clicking_the_sea_or_a_forest_picks_it() {
        use crate::world::GreenKind;
        let w = world();
        assert!(matches!(pick(&w, Point::new(5.0, 2995.0), 1.0, AreaLevel::Ward), Some(Object::Lake(_))));
        let forest = w.greens.iter().find(|g| g.kind == GreenKind::DenseForest).unwrap();
        let inside = forest.outline.centroid();
        // Another patch may lie on top; whatever is picked is a green area that contains the point.
        let Some(Object::Green(id)) = pick(&w, inside, 1.0, AreaLevel::Ward) else { panic!("no green area picked") };
        assert!(w.green(id).unwrap().outline.contains(inside));
    }

    #[test]
    fn a_station_wins_over_what_lies_under_it() {
        let w = world();
        let s = &w.stations[0];
        assert_eq!(pick(&w, s.position, 5.0, AreaLevel::Ward), Some(Object::Station(s.id)));
    }

    #[test]
    fn a_box_selects_what_is_completely_inside() {
        let w = world();
        let ward = &w.wards[0];
        let area = Bounds::enclosing(&ward.outline.points);
        let found = pick_in(&w, area, AreaLevel::Ward);
        let buildings: Vec<_> = found.iter().filter_map(|o| if let Object::Building(id) = o { Some(*id) } else { None }).collect();
        let inside: Vec<_> = w.buildings.iter().filter(|b| area.encloses(&Bounds::enclosing(&b.footprint.corners()))).collect();
        assert!(!inside.is_empty());
        assert!(inside.iter().all(|b| buildings.contains(&b.id)));
        assert!(buildings.iter().all(|id| w.building(*id).is_some_and(|b| area.encloses(&Bounds::enclosing(&b.footprint.corners())))));
        assert!(found.contains(&Object::Ward(ward.id)));
        assert!(!found.contains(&Object::City(w.cities[0].id)));
    }

    #[test]
    fn an_empty_box_selects_nothing() {
        let w = world();
        // A small box on open land holds nothing completely: the plain is bigger than the box.
        let p = open_land(&w);
        assert!(pick_in(&w, Bounds::new(p.x - 5.0, p.y - 5.0, 10.0, 10.0), AreaLevel::Ward).is_empty());
    }

    #[test]
    fn every_object_has_a_shape() {
        let w = world();
        let ids = [
            Object::City(w.cities[0].id),
            Object::District(w.districts[0].id),
            Object::Ward(w.wards[0].id),
            Object::Building(w.buildings[0].id),
            Object::Road(w.roads[0].id),
            Object::River(w.rivers[0].id),
            Object::Lake(w.lakes[0].id),
            Object::Rail(w.rails[0].id),
            Object::Station(w.stations[0].id),
            Object::Green(w.greens[0].id),
        ];
        assert!(ids.iter().all(|&o| shape(&w, o).is_some()));
        assert!(shape(&w, Object::Building(Id(u32::MAX))).is_none());
    }

    #[test]
    fn search_finds_names_ignoring_case() {
        let w = world();
        let city = &w.cities[0].name;
        let found = search(&w, &city.to_uppercase());
        assert_eq!(found[0], Object::City(w.cities[0].id));
        assert!(search(&w, "").is_empty());
        assert!(search(&w, "zzzz").is_empty());
    }

    #[test]
    fn search_finds_stations_and_rivers_but_not_alleys() {
        let w = world();
        assert!(search(&w, "central").iter().all(|o| matches!(o, Object::Station(_))));
        assert_eq!(search(&w, "silverrun").len(), 1);
        assert!(search(&w, "alley").is_empty());
    }
}
