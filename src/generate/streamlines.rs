//! Streets as streamlines of the tensor field, evenly spaced (after Jobard and Lefer): a street is
//! traced from a seed in both directions; new seeds lie one spacing to the side of finished
//! streets, so the streets fill the land at an even distance from each other.

use super::field::{Field, Level};
use crate::geom::Point;
use crate::rng::Rng;
use std::collections::{HashMap, VecDeque};

/// What the streets may not do. All are asked about points.
pub struct Rules<'a> {
    /// Streets exist only where this is true (the city).
    pub inside: &'a dyn Fn(Point) -> bool,
    /// Streets cannot continue through water and other obstacles.
    pub passable: &'a dyn Fn(Point) -> bool,
    /// The wanted distance between neighbouring streets at a point.
    pub spacing: &'a dyn Fn(Point) -> f32,
}

pub struct Params {
    /// Length of one integration step in metres.
    pub step_m: f32,
    pub max_length_m: f32,
    /// Shorter streets are dropped.
    pub min_length_m: f32,
    /// How often random seeds may fail in a row before the level is finished.
    pub random_failures: usize,
    /// A street stops when it comes closer than this share of the spacing to another street.
    pub merge_share: f32,
}

/// Streets turning more sharply than this (between two steps) end instead.
const MAX_TURN_RAD: f32 = 0.9;
/// A new street must start at least this share of the spacing away from the others.
const SEED_CLEARANCE: f32 = 0.9;
/// Side seeds are placed after this share of the spacing along a street.
const SEED_INTERVAL: f32 = 0.8;

/// Points of finished streets, for asking "is anything within this distance?" quickly.
struct Samples {
    cell_m: f32,
    cells: HashMap<(i32, i32), Vec<Point>>,
}

impl Samples {
    fn new(cell_m: f32) -> Self {
        Self { cell_m, cells: HashMap::new() }
    }

    fn cell(&self, p: Point) -> (i32, i32) {
        ((p.x / self.cell_m).floor() as i32, (p.y / self.cell_m).floor() as i32)
    }

    fn add(&mut self, p: Point) {
        let cell = self.cell(p);
        self.cells.entry(cell).or_default().push(p);
    }

    fn any_within(&self, p: Point, radius: f32) -> bool {
        let (cx, cy) = self.cell(p);
        let reach = (radius / self.cell_m).ceil() as i32;
        (-reach..=reach).any(|dx| (-reach..=reach).any(|dy| self.cells.get(&(cx + dx, cy + dy)).is_some_and(|c| c.iter().any(|q| q.distance(p) < radius))))
    }
}

/// All streets of one level inside the region. `bounds` is where random seeds are drawn from;
/// `existing` are streets already there, which the new ones keep their distance from.
pub fn trace(field: &Field, level: Level, rules: &Rules, params: &Params, bounds: (Point, Point), existing: &[Vec<Point>], rng: &mut Rng) -> Vec<Vec<Point>> {
    let mut samples = Samples::new(params.step_m * 4.0);
    for street in existing {
        for pair in street.windows(2) {
            // Denser than the street's own points, so that gaps in it do not let others through.
            let steps = (pair[0].distance(pair[1]) / (params.step_m / 2.0)).ceil().max(1.0) as usize;
            for k in 0..steps {
                samples.add(pair[0].lerp(pair[1], k as f32 / steps as f32));
            }
        }
    }
    let mut streets: Vec<Vec<Point>> = Vec::new();
    let mut queue: VecDeque<Point> = VecDeque::new();
    let mut failures = 0;
    while failures < params.random_failures {
        let seed = match queue.pop_front() {
            Some(seed) => seed,
            None => {
                failures += 1;
                Point::new(rng.range(bounds.0.x, bounds.1.x), rng.range(bounds.0.y, bounds.1.y))
            }
        };
        if !(rules.inside)(seed) || !(rules.passable)(seed) || samples.any_within(seed, (rules.spacing)(seed) * SEED_CLEARANCE) {
            continue;
        }
        let Some(street) = street_from(field, level, rules, params, &samples, seed) else { continue };
        failures = 0;
        queue.extend(side_seeds(&street, rules));
        for &p in &street {
            samples.add(p);
        }
        streets.push(street);
    }
    streets
}

/// One street through `seed`, followed in both directions. `None` if it is too short.
fn street_from(field: &Field, level: Level, rules: &Rules, params: &Params, samples: &Samples, seed: Point) -> Option<Vec<Point>> {
    let first = field.direction(seed, level)?;
    let mut forward = follow(field, level, rules, params, samples, seed, first);
    let mut backward = follow(field, level, rules, params, samples, seed, (-first.0, -first.1));
    backward.reverse();
    backward.push(seed);
    backward.append(&mut forward);
    let length: f32 = backward.windows(2).map(|w| w[0].distance(w[1])).sum();
    (length >= params.min_length_m).then_some(backward)
}

/// The points after `start`, walking in direction `heading` until something stops the street.
fn follow(field: &Field, level: Level, rules: &Rules, params: &Params, samples: &Samples, start: Point, mut heading: (f32, f32)) -> Vec<Point> {
    let mut points = Vec::new();
    let mut p = start;
    let mut walked = 0.0;
    while walked < params.max_length_m {
        // Midpoint method: look half a step ahead for the direction, keep going the same way round.
        let half = Point::new(p.x + heading.0 * params.step_m / 2.0, p.y + heading.1 * params.step_m / 2.0);
        let Some(mid) = field.direction(half, level) else { break };
        let mid = same_way(mid, heading);
        let next = Point::new(p.x + mid.0 * params.step_m, p.y + mid.1 * params.step_m);
        let turn = (mid.0 * heading.0 + mid.1 * heading.1).clamp(-1.0, 1.0).acos();
        let stop = turn > MAX_TURN_RAD
            || !(rules.inside)(next)
            || !(rules.passable)(next)
            || samples.any_within(next, (rules.spacing)(next) * params.merge_share);
        if stop {
            break;
        }
        heading = mid;
        p = next;
        points.push(p);
        walked += params.step_m;
    }
    points
}

/// The vector `d` or its opposite, whichever points more like `like`.
fn same_way(d: (f32, f32), like: (f32, f32)) -> (f32, f32) {
    if d.0 * like.0 + d.1 * like.1 < 0.0 { (-d.0, -d.1) } else { d }
}

/// Where the next streets may start: to both sides of the street, one spacing away.
fn side_seeds(street: &[Point], rules: &Rules) -> Vec<Point> {
    let mut seeds = Vec::new();
    let mut since_last = f32::MAX;
    for pair in street.windows(2) {
        since_last += pair[0].distance(pair[1]);
        let spacing = (rules.spacing)(pair[0]);
        if since_last < spacing * SEED_INTERVAL {
            continue;
        }
        since_last = 0.0;
        let len = pair[0].distance(pair[1]).max(1e-3);
        let normal = (-(pair[1].y - pair[0].y) / len, (pair[1].x - pair[0].x) / len);
        for side in [-1.0, 1.0] {
            seeds.push(Point::new(pair[0].x + normal.0 * side * spacing, pair[0].y + normal.1 * side * spacing));
        }
    }
    seeds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::noise::Noise;

    fn grid_field() -> Field {
        Field::new(Noise::new(1)).with_grid(0.0, 1.0)
    }

    const PARAMS: Params = Params { step_m: 10.0, max_length_m: 2000.0, min_length_m: 60.0, random_failures: 60, merge_share: 0.5 };
    const BOUNDS: (Point, Point) = (Point::new(0.0, 0.0), Point::new(600.0, 600.0));

    fn run(spacing: f32, passable: &dyn Fn(Point) -> bool) -> Vec<Vec<Point>> {
        run_with(spacing, passable, &[])
    }

    fn run_with(spacing: f32, passable: &dyn Fn(Point) -> bool, existing: &[Vec<Point>]) -> Vec<Vec<Point>> {
        let inside = |p: Point| (0.0..=600.0).contains(&p.x) && (0.0..=600.0).contains(&p.y);
        let space = move |_: Point| spacing;
        let rules = Rules { inside: &inside, passable, spacing: &space };
        trace(&grid_field(), Level::Major, &rules, &PARAMS, BOUNDS, existing, &mut Rng::new(5))
    }

    #[test]
    fn streets_stay_inside_and_are_long_enough() {
        let streets = run(80.0, &|_| true);
        assert!(streets.len() >= 4, "{} streets", streets.len());
        for s in &streets {
            assert!(s.iter().all(|p| (0.0..=600.0).contains(&p.x) && (0.0..=600.0).contains(&p.y)));
            assert!(s.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() >= PARAMS.min_length_m);
        }
    }

    #[test]
    fn neighbouring_streets_keep_their_distance() {
        let streets = run(80.0, &|_| true);
        let mut closest = f32::MAX;
        for (i, a) in streets.iter().enumerate() {
            for b in streets.iter().skip(i + 1) {
                for p in a {
                    for q in b {
                        closest = closest.min(p.distance(*q));
                    }
                }
            }
        }
        assert!(closest >= 80.0 * PARAMS.merge_share - 1.0, "two streets only {closest} m apart");
    }

    #[test]
    fn the_land_is_filled_with_streets() {
        let streets = run(80.0, &|_| true);
        for y in (50..600).step_by(100) {
            let p = Point::new(300.0, y as f32);
            let near = streets.iter().flatten().map(|q| q.distance(p)).fold(f32::MAX, f32::min);
            assert!(near < 120.0, "nothing near {p:?}: {near}");
        }
    }

    #[test]
    fn a_closer_spacing_gives_more_streets() {
        assert!(run(50.0, &|_| true).len() > run(120.0, &|_| true).len());
    }

    #[test]
    fn streets_do_not_enter_blocked_places() {
        let streets = run(80.0, &|p| !(250.0..350.0).contains(&p.x));
        assert!(streets.iter().flatten().all(|p| !(250.0..350.0).contains(&p.x)));
        assert!(!streets.is_empty());
    }

    #[test]
    fn new_streets_keep_away_from_existing_ones() {
        let existing = vec![vec![Point::new(0.0, 300.0), Point::new(600.0, 300.0)]];
        let streets = run_with(80.0, &|_| true, &existing);
        let closest = streets.iter().flatten().map(|p| (p.y - 300.0).abs()).fold(f32::MAX, f32::min);
        assert!(closest >= 80.0 * PARAMS.merge_share - 1.0, "{closest}");
    }

    #[test]
    fn the_same_seed_gives_the_same_streets() {
        assert_eq!(run(80.0, &|_| true), run(80.0, &|_| true));
    }
}
