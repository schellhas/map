//! Delaunay triangulation (Bowyer-Watson). Its edges connect every point with its natural
//! neighbours and never cross, so they are a good set of streets to choose from. It also contains
//! the shortest connection of all points (the minimum spanning tree).

use crate::geom::Point;
use std::collections::HashSet;

/// A triangle of point indices with its circumscribed circle.
struct Triangle {
    corners: [usize; 3],
    center: (f64, f64),
    radius_squared: f64,
}

/// The edges of the Delaunay triangulation of `points`, as pairs of indices with the smaller
/// first, in ascending order. Fewer than two points have no edges.
pub fn edges(points: &[Point]) -> Vec<(usize, usize)> {
    triangles(points)
        .into_iter()
        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[0], t[2])])
        .map(|(a, b)| (a.min(b), a.max(b)))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The triangles of the triangulation, as indices of `points`.
pub fn triangles(points: &[Point]) -> Vec<[usize; 3]> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let mut coords: Vec<(f64, f64)> = points.iter().map(|p| (f64::from(p.x), f64::from(p.y))).collect();
    // A triangle around all points; its corners are the last three points.
    let (min_x, max_x) = coords.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    let (min_y, max_y) = coords.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    let span = (max_x - min_x).max(max_y - min_y).max(1.0) * 20.0;
    let (mid_x, mid_y) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    coords.extend([(mid_x - span, mid_y - span), (mid_x + span, mid_y - span), (mid_x, mid_y + span)]);

    let mut mesh = vec![triangle(&coords, [n, n + 1, n + 2])];
    for i in 0..n {
        let p = coords[i];
        let (bad, keep): (Vec<Triangle>, Vec<Triangle>) = mesh.into_iter().partition(|t| in_circle(t, p));
        // The edges of the hole: those that only one removed triangle has.
        let mut count: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
        for t in &bad {
            for (a, b) in [(t.corners[0], t.corners[1]), (t.corners[1], t.corners[2]), (t.corners[0], t.corners[2])] {
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        mesh = keep;
        let mut hole: Vec<(usize, usize)> = count.into_iter().filter(|(_, c)| *c == 1).map(|(e, _)| e).collect();
        hole.sort_unstable();
        mesh.extend(hole.into_iter().filter_map(|(a, b)| {
            let t = triangle(&coords, [a, b, i]);
            t.radius_squared.is_finite().then_some(t)
        }));
    }
    mesh.into_iter().filter(|t| t.corners.iter().all(|&c| c < n)).map(|t| t.corners).collect()
}

fn triangle(coords: &[(f64, f64)], corners: [usize; 3]) -> Triangle {
    let [(ax, ay), (bx, by), (cx, cy)] = corners.map(|c| coords[c]);
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    let (a2, b2, c2) = (ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy);
    let center = ((a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d, (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d);
    let radius_squared = (ax - center.0).powi(2) + (ay - center.1).powi(2);
    Triangle { corners, center, radius_squared }
}

fn in_circle(t: &Triangle, p: (f64, f64)) -> bool {
    (p.0 - t.center.0).powi(2) + (p.1 - t.center.1).powi(2) < t.radius_squared
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Bounds, segment_intersection};
    use crate::rng::Rng;

    fn random_points(n: usize, seed: u64) -> Vec<Point> {
        let mut rng = Rng::new(seed);
        (0..n).map(|_| Point::new(rng.range(0.0, 1000.0), rng.range(0.0, 1000.0))).collect()
    }

    #[test]
    fn four_corners_of_a_square_make_two_triangles_and_five_edges() {
        let square = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0), Point::new(0.0, 10.0)];
        assert_eq!(triangles(&square).len(), 2);
        assert_eq!(edges(&square).len(), 5);
    }

    #[test]
    fn fewer_than_three_points_have_no_triangles() {
        assert!(triangles(&[]).is_empty() && triangles(&[Point::new(0.0, 0.0), Point::new(1.0, 1.0)]).is_empty());
        assert!(edges(&[Point::new(0.0, 0.0)]).is_empty());
    }

    #[test]
    fn no_point_lies_inside_the_circle_of_a_triangle_that_is_not_its_own() {
        let points = random_points(60, 3);
        for t in triangles(&points) {
            let [a, b, c] = t.map(|i| points[i]);
            let (a, b, c) = ((f64::from(a.x), f64::from(a.y)), (f64::from(b.x), f64::from(b.y)), (f64::from(c.x), f64::from(c.y)));
            let tri = triangle(&[a, b, c], [0, 1, 2]);
            for (i, p) in points.iter().enumerate() {
                if !t.contains(&i) {
                    assert!(!in_circle(&tri, (f64::from(p.x), f64::from(p.y))), "point {i} lies in the circle of {t:?}");
                }
            }
        }
    }

    #[test]
    fn the_number_of_triangles_follows_euler() {
        // For n points of which h lie on the hull: 2n - 2 - h triangles.
        let points = random_points(80, 4);
        let hull = crate::generate::convex_hull(&points).len();
        assert_eq!(triangles(&points).len(), 2 * points.len() - 2 - hull);
    }

    #[test]
    fn edges_never_cross() {
        let points = random_points(70, 5);
        let edges = edges(&points);
        for (i, &(a, b)) in edges.iter().enumerate() {
            for &(c, d) in &edges[i + 1..] {
                if a == c || a == d || b == c || b == d {
                    continue;
                }
                assert!(segment_intersection(points[a], points[b], points[c], points[d], 0.0).is_none(), "{a}-{b} crosses {c}-{d}");
            }
        }
    }

    #[test]
    fn every_point_is_connected_and_the_edges_are_sorted_and_unique() {
        let points = random_points(50, 6);
        let edges = edges(&points);
        assert!(edges.windows(2).all(|w| w[0] < w[1]));
        assert!(edges.iter().all(|&(a, b)| a < b));
        let mut seen = vec![false; points.len()];
        edges.iter().for_each(|&(a, b)| {
            seen[a] = true;
            seen[b] = true;
        });
        assert!(seen.iter().all(|&s| s));
        let _ = Bounds::new(0.0, 0.0, 1.0, 1.0);
    }
}
