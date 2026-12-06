//! Roads that fit between the buildings. OSM draws a street as a line, and its width here is a
//! guess (`docs/ATTRIBUTES.md`), so a building can stand on the guessed pavement. Every street is
//! made as narrow as it needs to be so that no building touches it: the same as making it a little
//! thinner again and again while a building touches it, until none does.

use light::geom::{distance_to_path, segment_intersection, Bounds, Point};
use light::world::{Building, Road, World, LANE_WIDTH_M};

/// A street is never narrower than this, in metres, even if a building stands closer.
pub const MIN_WIDTH_M: f32 = 2.0;
/// A building keeps at least this far from the edge of the street, in metres.
const CLEARANCE_M: f32 = 0.1;

/// What was changed, for the report.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub narrowed: usize,
    pub at_the_minimum: usize,
    /// The sum of the metres taken off all streets (width, not per side).
    pub metres_taken: f32,
}

/// The shortest distance between a building's footprint and a line (0 if they touch or cross).
pub fn distance_to_footprint(building: &Building, path: &[Point]) -> f32 {
    let corners = building.footprint.points();
    let n = corners.len();
    let mut best = f32::MAX;
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        for segment in path.windows(2) {
            best = best.min(segment_distance(a, b, segment[0], segment[1]));
        }
    }
    // A line that lies wholly inside the footprint touches the building too.
    if best > 0.0 && path.iter().any(|&p| light::geom::Polygon::new(corners.clone()).contains(p)) {
        return 0.0;
    }
    best
}

/// The distance between two segments.
fn segment_distance(a: Point, b: Point, c: Point, d: Point) -> f32 {
    if segment_intersection(a, b, c, d, 0.0).is_some() {
        return 0.0;
    }
    [distance_to_path(&[c, d], a), distance_to_path(&[c, d], b), distance_to_path(&[a, b], c), distance_to_path(&[a, b], d)].into_iter().fold(f32::MAX, f32::min)
}

/// How many lanes fit into `width_m`: the lanes the street has, fewer if their lines would lie
/// outside it (the markings are drawn lane by lane from the middle).
fn lanes_that_fit(lanes: u8, width_m: f32) -> u8 {
    let mut lanes = lanes;
    while lanes > 1 && f32::from(lanes) * LANE_WIDTH_M > width_m {
        lanes -= if lanes > 2 { 2 } else { 1 };
    }
    lanes
}

/// Narrows the streets (and with them the junctions) so that no building touches one.
pub fn narrow_roads_around_buildings(world: &mut World) -> Report {
    let boxes: Vec<Bounds> = world.buildings.iter().map(|b| Bounds::enclosing(&b.footprint.points())).collect();
    let mut report = Report::default();
    for road in &mut world.roads {
        let nearest = nearest_building_distance(road, &world.buildings, &boxes);
        // Half the width may be as big as the distance, less the clearance.
        let fitting = (2.0 * (nearest - CLEARANCE_M)).max(MIN_WIDTH_M);
        if fitting < road.width_m {
            report.narrowed += 1;
            report.at_the_minimum += usize::from(fitting <= MIN_WIDTH_M);
            report.metres_taken += road.width_m - fitting;
            road.width_m = fitting;
            road.lanes = lanes_that_fit(road.lanes, fitting);
        }
    }
    // A junction reaches a little beyond its widest road: that follows the narrower roads.
    for j in &mut world.junctions {
        let widest = j.roads.iter().filter_map(|&id| world.roads.binary_search_by_key(&id, |r| r.id).ok()).map(|i| world.roads[i].width_m).fold(0.0, f32::max);
        j.radius_m = j.radius_m.min(widest / 2.0 + JUNCTION_MARGIN_M);
    }
    report
}

/// A junction reaches this far beyond the edge of its widest road (as when the junctions are made).
const JUNCTION_MARGIN_M: f32 = 2.0;

/// The distance from a road's line to the nearest building that could limit its width.
fn nearest_building_distance(road: &Road, buildings: &[Building], boxes: &[Bounds]) -> f32 {
    // Only buildings within the road's current half width (plus the clearance) can touch it.
    let reach = road.width_m / 2.0 + CLEARANCE_M;
    let near = Bounds::enclosing(&road.path).inset(-reach);
    buildings.iter().zip(boxes).filter(|(_, b)| b.overlaps(&near)).map(|(b, _)| distance_to_footprint(b, &road.path)).fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use light::geom::Rect;
    use light::world::{Footprint, Id, Junction, RoadClass, Surface, Usage};

    fn road(id: u32, class: RoadClass, from: (f32, f32), to: (f32, f32)) -> Road {
        Road {
            id: Id(id),
            name: "r".into(),
            class,
            lanes: class.lanes(),
            width_m: class.width_m(),
            speed_limit_kmh: 30,
            one_way: false,
            surface: Surface::Asphalt,
            sidewalks: true,
            bike_lanes: false,
            parking: false,
            condition: 1.0,
            path: vec![Point::new(from.0, from.1), Point::new(to.0, to.1)],
        }
    }

    /// A building (a rectangle) whose near edge is `distance` metres from the line y = 0.
    fn building(id: u32, x: f32, distance: f32) -> Building {
        let rect = Rect { center: Point::new(x, distance + 5.0), length: 10.0, depth: 10.0, angle: 0.0 };
        Building { id: Id(id), ward: Id(1), footprint: Footprint::Rectangle(rect), floors: 3, usage: Usage::Housing, capacity: 10, age_years: 10, condition: 0.8, quality: 0.5 }
    }

    fn world(roads: Vec<Road>, buildings: Vec<Building>) -> World {
        World { roads, buildings, ..World::default() }
    }

    #[test]
    fn a_street_with_no_building_near_keeps_its_width() {
        let mut w = world(vec![road(1, RoadClass::Avenue, (0.0, 0.0), (100.0, 0.0))], vec![building(2, 50.0, 30.0)]);
        let report = narrow_roads_around_buildings(&mut w);
        assert_eq!(report, Report::default());
        assert_eq!(w.roads[0].width_m, RoadClass::Avenue.width_m());
    }

    #[test]
    fn a_building_that_touches_the_street_makes_it_narrower_until_it_does_not() {
        // The avenue is 24 m wide, so 12 m to each side; the building is 6 m from its middle line.
        let mut w = world(vec![road(1, RoadClass::Avenue, (0.0, 0.0), (100.0, 0.0))], vec![building(2, 50.0, 6.0)]);
        let report = narrow_roads_around_buildings(&mut w);
        assert_eq!((report.narrowed, report.at_the_minimum), (1, 0));
        let r = &w.roads[0];
        assert!((r.width_m - 2.0 * (6.0 - CLEARANCE_M)).abs() < 1e-3, "{}", r.width_m);
        assert!(distance_to_footprint(&w.buildings[0], &r.path) >= r.width_m / 2.0, "it does not touch any more");
        assert!(report.metres_taken > 10.0);
    }

    #[test]
    fn the_nearest_building_decides_and_far_ones_do_not() {
        let mut w = world(vec![road(1, RoadClass::Avenue, (0.0, 0.0), (100.0, 0.0))], vec![building(2, 20.0, 9.0), building(3, 50.0, 7.0), building(4, 80.0, 20.0)]);
        narrow_roads_around_buildings(&mut w);
        assert!((w.roads[0].width_m - 2.0 * (7.0 - CLEARANCE_M)).abs() < 1e-3);
    }

    #[test]
    fn a_street_is_never_narrower_than_the_minimum_even_when_a_building_stands_on_it() {
        let mut w = world(vec![road(1, RoadClass::Street, (0.0, 0.0), (100.0, 0.0))], vec![building(2, 50.0, 0.4)]);
        let report = narrow_roads_around_buildings(&mut w);
        assert_eq!(w.roads[0].width_m, MIN_WIDTH_M);
        assert_eq!(report.at_the_minimum, 1);
        let mut on_it = world(vec![road(1, RoadClass::Street, (0.0, 0.0), (100.0, 0.0))], vec![building(2, 50.0, -7.0)]);
        narrow_roads_around_buildings(&mut on_it);
        assert_eq!(on_it.roads[0].width_m, MIN_WIDTH_M, "a street that runs through a building");
    }

    #[test]
    fn only_the_street_that_is_touched_is_narrowed() {
        let mut w = world(vec![road(1, RoadClass::Street, (0.0, 0.0), (100.0, 0.0)), road(2, RoadClass::Street, (0.0, 200.0), (100.0, 200.0))], vec![building(3, 50.0, 2.0)]);
        narrow_roads_around_buildings(&mut w);
        assert!(w.roads[0].width_m < RoadClass::Street.width_m());
        assert_eq!(w.roads[1].width_m, RoadClass::Street.width_m());
    }

    #[test]
    fn a_street_that_gets_too_narrow_for_its_lanes_loses_lanes() {
        assert_eq!(lanes_that_fit(6, 30.0), 6);
        assert_eq!(lanes_that_fit(6, 15.0), 4);
        assert_eq!(lanes_that_fit(4, 8.0), 2);
        assert_eq!(lanes_that_fit(2, 5.0), 1);
        assert_eq!(lanes_that_fit(1, 2.0), 1, "never fewer than one");
        let mut w = world(vec![road(1, RoadClass::Avenue, (0.0, 0.0), (100.0, 0.0))], vec![building(2, 50.0, 3.0)]);
        narrow_roads_around_buildings(&mut w);
        assert!(f32::from(w.roads[0].lanes) * LANE_WIDTH_M <= w.roads[0].width_m + 1e-3);
    }

    #[test]
    fn a_junction_follows_its_roads() {
        let mut w = world(vec![road(1, RoadClass::Avenue, (0.0, 0.0), (100.0, 0.0)), road(2, RoadClass::Avenue, (0.0, 0.0), (0.0, 100.0))], vec![building(3, 50.0, 3.0)]);
        w.junctions.push(Junction { id: Id(9), position: Point::new(0.0, 0.0), roads: vec![Id(1), Id(2)], radius_m: 14.0 });
        narrow_roads_around_buildings(&mut w);
        // The second avenue is not touched and keeps 24 m: the junction stays as wide as that.
        assert_eq!(w.junctions[0].radius_m, 14.0);
        let mut both = world(vec![road(1, RoadClass::Avenue, (0.0, 0.0), (100.0, 0.0))], vec![building(3, 50.0, 3.0)]);
        both.junctions.push(Junction { id: Id(9), position: Point::new(0.0, 0.0), roads: vec![Id(1)], radius_m: 14.0 });
        narrow_roads_around_buildings(&mut both);
        assert!(both.junctions[0].radius_m < 14.0);
    }

    #[test]
    fn the_distance_of_a_footprint_to_a_line_is_found() {
        let b = building(1, 50.0, 4.0);
        assert!((distance_to_footprint(&b, &[Point::new(0.0, 0.0), Point::new(100.0, 0.0)]) - 4.0).abs() < 1e-4);
        assert_eq!(distance_to_footprint(&b, &[Point::new(0.0, 6.0), Point::new(100.0, 6.0)]), 0.0, "a line through the building");
        // The building spans x 45 to 55 and starts 4 m above the line; a line that ends at x = 20 is
        // 25 m to the side of its near corner (45, 4) and 4 m below it.
        assert!((distance_to_footprint(&b, &[Point::new(0.0, 0.0), Point::new(20.0, 0.0)]) - 25.0f32.hypot(4.0)).abs() < 1e-3, "a line that ends before it");
    }
}
