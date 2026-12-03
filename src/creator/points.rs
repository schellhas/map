//! Random points that keep their distance from each other (Poisson disk sampling after Bridson),
//! so that the junctions of a network lie evenly and never on top of each other.

use crate::geom::{Bounds, Point};
use crate::rng::Rng;

/// How many tries a point has to find a place next to an existing one.
const TRIES_PER_POINT: usize = 30;

/// Points inside `area`, at least `min_distance` apart, as many as fit. Deterministic for a seed.
pub fn sample(area: Bounds, min_distance: f32, rng: &mut Rng) -> Vec<Point> {
    let cell = min_distance / std::f32::consts::SQRT_2;
    let (cols, rows) = ((area.width() / cell).ceil() as usize + 1, (area.height() / cell).ceil() as usize + 1);
    let mut grid: Vec<Option<usize>> = vec![None; cols * rows];
    let cell_of = |p: Point| (((p.x - area.min.x) / cell) as usize, ((p.y - area.min.y) / cell) as usize);
    let mut points: Vec<Point> = Vec::new();
    let mut active: Vec<usize> = Vec::new();

    let first = Point::new(rng.range(area.min.x, area.max.x), rng.range(area.min.y, area.max.y));
    let (cx, cy) = cell_of(first);
    grid[cy * cols + cx] = Some(0);
    points.push(first);
    active.push(0);

    while !active.is_empty() {
        let pick = rng.below(active.len());
        let origin = points[active[pick]];
        let mut found = false;
        for _ in 0..TRIES_PER_POINT {
            // A point in the ring between one and two minimum distances around the origin.
            let (angle, radius) = (rng.range(0.0, std::f32::consts::TAU), rng.range(min_distance, 2.0 * min_distance));
            let candidate = Point::new(origin.x + radius * angle.cos(), origin.y + radius * angle.sin());
            if !area.contains(candidate) || too_close(candidate, &points, &grid, cols, rows, cell_of(candidate), min_distance) {
                continue;
            }
            let (x, y) = cell_of(candidate);
            grid[y * cols + x] = Some(points.len());
            active.push(points.len());
            points.push(candidate);
            found = true;
            break;
        }
        if !found {
            active.swap_remove(pick);
        }
    }
    points
}

fn too_close(p: Point, points: &[Point], grid: &[Option<usize>], cols: usize, rows: usize, (cx, cy): (usize, usize), min_distance: f32) -> bool {
    let (x0, x1) = (cx.saturating_sub(2), (cx + 2).min(cols - 1));
    let (y0, y1) = (cy.saturating_sub(2), (cy + 2).min(rows - 1));
    (y0..=y1).any(|y| (x0..=x1).any(|x| grid[y * cols + x].is_some_and(|i| points[i].distance(p) < min_distance)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Bounds = Bounds { min: Point::new(0.0, 0.0), max: Point::new(1000.0, 800.0) };

    #[test]
    fn points_lie_inside_the_area_and_keep_their_distance() {
        let points = sample(AREA, 60.0, &mut Rng::new(1));
        assert!(points.len() > 50);
        assert!(points.iter().all(|&p| AREA.contains(p)));
        for (i, a) in points.iter().enumerate() {
            assert!(points[i + 1..].iter().all(|b| a.distance(*b) >= 60.0 - 1e-3));
        }
    }

    #[test]
    fn the_area_is_filled_evenly() {
        let points = sample(AREA, 60.0, &mut Rng::new(2));
        // Poisson disk sampling packs about 0.7 points per square of the minimum distance.
        let expected = AREA.width() * AREA.height() / (60.0 * 60.0) * 0.55;
        assert!(points.len() as f32 > expected, "{} points, expected more than {expected}", points.len());
        for quarter in AREA.subdivide(2, 2) {
            assert!(points.iter().filter(|p| quarter.contains(**p)).count() > points.len() / 8, "a quarter is nearly empty");
        }
    }

    #[test]
    fn a_smaller_distance_gives_more_points_and_the_seed_decides() {
        assert!(sample(AREA, 40.0, &mut Rng::new(1)).len() > sample(AREA, 80.0, &mut Rng::new(1)).len());
        assert_eq!(sample(AREA, 60.0, &mut Rng::new(5)), sample(AREA, 60.0, &mut Rng::new(5)));
        assert_ne!(sample(AREA, 60.0, &mut Rng::new(5)), sample(AREA, 60.0, &mut Rng::new(6)));
    }
}
