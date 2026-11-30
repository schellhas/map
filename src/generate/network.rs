//! Links across the map: the rail line with its stations and the motorway that passes the city.

use super::site::Site;
use super::{Generator, MAP_HEIGHT_M, MAP_WIDTH_M};
use super::shapes::nearest_on_path;
use crate::geom::{distance_to_path, Point};
use crate::world::{Rail, RailKind, RoadClass, Station, StationKind, World};

const SMOOTHING_ROUNDS: usize = 3;
/// The rail keeps this far from the lake.
const LAKE_CLEARANCE_M: f32 = 40.0;
/// Control points are moved this much further, because smoothing cuts corners.
const LAKE_DETOUR_M: f32 = 90.0;
/// Margin between a line and the north edge or the coast.
const EDGE_MARGIN_M: f32 = 80.0;
/// The motorway runs this far from the middle of the city, in city radii.
const HIGHWAY_REACH: f32 = 1.12;

/// Replaces every corner of the line by two points a quarter of the way along both sides, which
/// rounds the line off. Both ends stay.
pub fn smooth(points: &[Point], rounds: usize) -> Vec<Point> {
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

/// The rail from the west edge through the city to the east edge: offsets from the city centre,
/// with the east end swinging up or down (`tail`).
fn rail_route(site: &Site, jitter: &[f32; 8], tail: f32, coast_y: f32) -> Vec<Point> {
    let c = site.center;
    let r = site.radius_m;
    let at = |x: f32, dy: f32, k: usize| Point::new(x.clamp(0.0, MAP_WIDTH_M), (c.y + dy + jitter[k]).clamp(EDGE_MARGIN_M, coast_y - 2.0 * EDGE_MARGIN_M));
    vec![
        at(0.0, 0.30 * r, 0),
        at(c.x - 1.3 * r, 0.26 * r, 1),
        at(c.x - 0.7 * r, 0.18 * r, 2),
        at(c.x - 0.25 * r, 0.10 * r, 3),
        at(c.x + 0.25 * r, 0.08 * r, 4),
        at(c.x + 0.8 * r, tail * 0.05 * r, 5),
        at(c.x + 1.4 * r, tail * 0.3 * r, 6),
        at(MAP_WIDTH_M, tail * 0.45 * r, 7),
    ]
}

/// Bends a route around the lake: every stretch that passes too close gets a point pushed out
/// to a safe distance, and the ends (which stay on the map edge) slide along the edge.
fn around_lake(route: Vec<Point>, site: &Site) -> Vec<Point> {
    let keep = site.lake_radius_m + LAKE_CLEARANCE_M + LAKE_DETOUR_M;
    let lake = site.lake_center;
    let mut route = route;
    // The ends can only slide along the map edge.
    let last = route.len() - 1;
    for i in [0, last] {
        let p = route[i];
        let dx = (p.x - lake.x).abs();
        if dx < keep {
            let dy = (keep * keep - dx * dx).sqrt();
            route[i].y = lake.y + if p.y >= lake.y { dy } else { -dy };
        }
    }
    let mut out = vec![route[0]];
    for pair in route.windows(2) {
        // The point of the stretch nearest to the lake; if too near, go round via a point pushed out.
        if let Some((q, d)) = nearest_on_path(pair, lake) {
            if d < keep {
                let away = lake.lerp(q, keep / d.max(1.0));
                out.push(away);
            }
        }
        out.push(pair[1]);
    }
    // Inner points that are themselves too near are pushed out as well.
    let last = out.len() - 1;
    for p in &mut out[1..last] {
        let d = p.distance(lake);
        if d < keep {
            *p = lake.lerp(*p, keep / d.max(1.0));
        }
    }
    out
}

/// The rail line itself. It comes before the city, because buildings keep clear of it.
pub fn add_rail(g: &mut Generator, world: &mut World, site: &Site, coast_y: f32) {
    let mut jitter = [0.0; 8];
    for j in &mut jitter {
        *j = g.rng.range(-50.0, 50.0);
    }
    let lake_clear = |path: &[Point]| distance_to_path(path, site.lake_center) > site.lake_radius_m + LAKE_CLEARANCE_M;
    let routes = [1.0, -1.0].map(|tail| smooth(&around_lake(rail_route(site, &jitter, tail, coast_y), site), SMOOTHING_ROUNDS));
    let [up, down] = routes;
    let path = if lake_clear(&up) || !lake_clear(&down) { up } else { down };
    world.rails.push(Rail {
        id: g.ids.issue(),
        kind: RailKind::Regional,
        tracks: 2,
        electrified: true,
        speed_limit_kmh: 120,
        condition: g.rng.range(0.6, 1.0),
        path,
    });
}

/// Stations on the rail: one in the middle of the city, one further out.
pub fn add_stations(g: &mut Generator, world: &mut World, site: &Site) {
    let (Some(rail), Some(city)) = (world.rails.first(), world.cities.first()) else { return };
    let nearest = |target: Point| *rail.path.iter().min_by(|a, b| a.distance(target).total_cmp(&b.distance(target))).expect("a rail has points");
    let targets = [
        (site.center, StationKind::Regional, 6, 9000, "Central"),
        (Point::new(site.center.x + 0.9 * site.radius_m, site.center.y), StationKind::Halt, 2, 1800, "East"),
    ];
    let mut stations = Vec::new();
    for (target, kind, platforms, passengers_per_hour, label) in targets {
        stations.push(Station {
            id: g.ids.issue(),
            name: format!("{} {label}", city.name),
            rail: rail.id,
            position: nearest(target),
            kind,
            platforms,
            passengers_per_hour,
        });
    }
    world.stations.extend(stations);
}

/// A motorway that passes the city on one side and leaves the map at both ends. It is raised: no
/// street meets it.
pub fn add_highway(g: &mut Generator, world: &mut World, site: &Site, coast_y: f32) {
    let c = site.center;
    let reach = site.radius_m * HIGHWAY_REACH;
    let side = site.highway_side;
    let at = |dx: f32, dy: f32| Point::new((c.x + dx).clamp(0.0, MAP_WIDTH_M), (c.y + side * dy).clamp(EDGE_MARGIN_M, (coast_y - EDGE_MARGIN_M).min(MAP_HEIGHT_M)));
    let path = smooth(
        &[
            Point::new(0.0, at(0.0, 0.45 * reach).y),
            at(-1.25 * reach, 0.45 * reach),
            at(-0.6 * reach, 0.95 * reach),
            at(0.0, reach),
            at(0.6 * reach, 0.95 * reach),
            at(1.25 * reach, 0.4 * reach),
            Point::new(MAP_WIDTH_M, at(0.0, 0.3 * reach).y),
        ],
        SMOOTHING_ROUNDS,
    );
    let name = g.names.highway();
    let road = g.road(name, RoadClass::Highway, path);
    world.roads.push(road);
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
    fn the_rail_and_the_motorway_run_from_edge_to_edge_for_every_seed() {
        for seed in 0..40 {
            let mut g = Generator::new(seed);
            let site = Site::new(&mut g.rng);
            let mut world = World::default();
            add_rail(&mut g, &mut world, &site, 2770.0);
            add_highway(&mut g, &mut world, &site, 2770.0);
            let rail = &world.rails[0].path;
            assert_eq!((rail[0].x, rail[rail.len() - 1].x), (0.0, MAP_WIDTH_M), "seed {seed}");
            let road = &world.roads[0].path;
            assert_eq!((road[0].x, road[road.len() - 1].x), (0.0, MAP_WIDTH_M), "seed {seed}");
            assert!(rail.iter().chain(road).all(|p| (0.0..=MAP_HEIGHT_M).contains(&p.y)), "seed {seed}");
        }
    }

    #[test]
    fn the_rail_keeps_away_from_the_lake() {
        for seed in 0..60 {
            let mut g = Generator::new(seed);
            let site = Site::new(&mut g.rng);
            let mut world = World::default();
            add_rail(&mut g, &mut world, &site, 2770.0);
            let d = distance_to_path(&world.rails[0].path, site.lake_center);
            assert!(d > site.lake_radius_m, "seed {seed}: the rail crosses the lake ({d} m from its middle)");
        }
    }
}

