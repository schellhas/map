//! Links across the map: the highway between the cities and the rail line with its stations.

use super::{city::StreetGrid, names::HIGHWAY_NAME, Generator, MAP_WIDTH_M};
use crate::geom::{Bounds, Point};
use crate::world::{Rail, RailKind, RoadClass, Station, StationKind, World};

const RAIL_Y: f32 = 2400.0;
const RAIL_STEP_M: f32 = 200.0;
const RAIL_WOBBLE_M: f32 = 20.0;

/// (vertex index on the rail, kind, platforms, passengers per hour), one station per city.
const STATIONS: [(usize, StationKind, u8, u32); 2] = [
    (5, StationKind::Regional, 4, 6000),
    (16, StationKind::Halt, 2, 1800),
];

/// Joins the first street line south of the top border of both cities, straight across the river.
pub(super) fn add_highway(g: &mut Generator, world: &mut World, sites: [Bounds; 2]) {
    let [west, east] = sites;
    let y = StreetGrid::of(west).ys[1];
    let path = vec![Point::new(west.max.x, y), Point::new(east.min.x, y)];
    let road = g.road(HIGHWAY_NAME.to_string(), RoadClass::Highway, path);
    world.roads.push(road);
}

/// A double track from the west edge to the east edge, south of the cities.
pub(super) fn add_rail(g: &mut Generator, world: &mut World) {
    let steps = (MAP_WIDTH_M / RAIL_STEP_M) as usize;
    let path: Vec<Point> = (0..=steps)
        .map(|i| Point::new(i as f32 * RAIL_STEP_M, RAIL_Y + g.rng.range(-RAIL_WOBBLE_M, RAIL_WOBBLE_M)))
        .collect();
    let rail = Rail {
        id: g.ids.issue(),
        kind: RailKind::Regional,
        tracks: 2,
        electrified: true,
        speed_limit_kmh: 120,
        condition: g.rng.range(0.6, 1.0),
        path,
    };
    for (&(vertex, kind, platforms, passengers_per_hour), city) in STATIONS.iter().zip(&world.cities) {
        world.stations.push(Station {
            id: g.ids.issue(),
            name: format!("{} Central", city.name),
            rail: rail.id,
            position: rail.path[vertex],
            kind,
            platforms,
            passengers_per_hour,
        });
    }
    world.rails.push(rail);
}
