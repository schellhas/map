//! Links across the map: the rail line with its stations and the highways between the cities.

use super::layout::Layout;
use super::Generator;
use crate::geom::Point;
use crate::world::{Rail, RailKind, RoadClass, Station, StationKind, World};

const SMOOTHING_ROUNDS: usize = 3;
/// How far a highway may bow sideways between two cities, in metres.
const HIGHWAY_BOW_M: f32 = 90.0;

/// Where the rail line runs: from the west edge through the big city, over the river, past the
/// town to the east edge. The stations are the two vertices nearest to these points.
const RAIL_ROUTE: [Point; 9] = [
    Point::new(0.0, 2080.0),
    Point::new(650.0, 2040.0),
    Point::new(1350.0, 1940.0),
    Point::new(1720.0, 1850.0),
    Point::new(2300.0, 1800.0),
    Point::new(2900.0, 1450.0),
    Point::new(3180.0, 900.0),
    Point::new(3650.0, 560.0),
    Point::new(4000.0, 430.0),
];
/// (index into `RAIL_ROUTE`, kind, platforms, passengers per hour)
const STATIONS: [(usize, StationKind, u8, u32); 2] = [(3, StationKind::Regional, 6, 9000), (6, StationKind::Halt, 2, 1800)];

/// Replaces every corner of the line by two points a quarter of the way along both sides, which
/// rounds the line off. Both ends stay.
fn smooth(points: &[Point], rounds: usize) -> Vec<Point> {
    let mut line = points.to_vec();
    for _ in 0..rounds {
        let mut next = vec![line[0]];
        for pair in line.windows(2) {
            next.push(pair[0].lerp(pair[1], 0.25));
            next.push(pair[0].lerp(pair[1], 0.75));
        }
        next.push(line[line.len() - 1]);
        line = next;
    }
    line
}

/// The rail line itself. It comes before the cities, because buildings keep clear of it.
pub fn add_rail(g: &mut Generator, world: &mut World) {
    world.rails.push(Rail {
        id: g.ids.issue(),
        kind: RailKind::Regional,
        tracks: 2,
        electrified: true,
        speed_limit_kmh: 120,
        condition: g.rng.range(0.6, 1.0),
        path: smooth(&RAIL_ROUTE, SMOOTHING_ROUNDS),
    });
}

/// One station in each city, on the rail vertex nearest to where the route says it should be.
pub fn add_stations(g: &mut Generator, world: &mut World) {
    let Some(rail) = world.rails.first() else { return };
    let mut stations = Vec::new();
    for (&(route_index, kind, platforms, passengers_per_hour), city) in STATIONS.iter().zip(&world.cities) {
        let target = RAIL_ROUTE[route_index];
        let position = *rail.path.iter().min_by(|a, b| a.distance(target).total_cmp(&b.distance(target))).expect("a rail has points");
        stations.push(Station { id: g.ids.issue(), name: format!("{} Central", city.name), rail: rail.id, position, kind, platforms, passengers_per_hour });
    }
    world.stations.extend(stations);
}

/// The motorway ring around the big city is made with the city. These are the roads out of it.
pub fn add_highways(g: &mut Generator, world: &mut World, main: &Layout, town: &Layout) {
    let to_town = highway(g, &[ring_exit(main, town.center()), ring_exit(town, main.center())]);
    let west_edge = Point::new(0.0, main.center().y + 90.0);
    let to_west = highway(g, &[ring_exit(main, west_edge), west_edge]);
    for path in [to_town, to_west] {
        let name = g.names.highway();
        world.roads.push(g.road(name, RoadClass::Highway, path));
    }
}

/// Where the outer ring of `layout` is on the way to `target`.
fn ring_exit(layout: &Layout, target: Point) -> Point {
    layout.at(layout.rings() as f32, layout.facing(target).round())
}

/// A smooth road through `ends`, bowed a little to the side so it is not a ruler line.
fn highway(g: &mut Generator, ends: &[Point; 2]) -> Vec<Point> {
    let (a, b) = (ends[0], ends[1]);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx.hypot(dy).max(1.0);
    let bow = g.rng.range(-HIGHWAY_BOW_M, HIGHWAY_BOW_M);
    let mid = |t: f32, side: f32| {
        let p = a.lerp(b, t);
        Point::new(p.x - dy / length * side, p.y + dx / length * side)
    };
    smooth(&[a, mid(0.33, bow), mid(0.66, bow * 0.6), b], SMOOTHING_ROUNDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothing_keeps_the_ends_and_rounds_the_corners() {
        let line = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0)];
        let smooth = smooth(&line, 3);
        assert_eq!(smooth[0], line[0]);
        assert_eq!(smooth[smooth.len() - 1], line[2]);
        assert!(smooth.len() > 10);
        assert!(smooth.iter().all(|p| p.distance(Point::new(10.0, 0.0)) > 0.5), "the corner itself is cut off");
    }

    #[test]
    fn the_rail_route_runs_from_edge_to_edge() {
        assert_eq!(RAIL_ROUTE[0].x, 0.0);
        assert_eq!(RAIL_ROUTE[RAIL_ROUTE.len() - 1].x, 4000.0);
        assert!(RAIL_ROUTE.windows(2).all(|w| w[0].x < w[1].x));
    }
}
