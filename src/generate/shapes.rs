//! Shape operations the generator needs: hulls and enclosing rectangles, cutting polygons along a
//! line, and shrinking a polygon edge by edge. Pure functions on points.

use crate::geom::{Point, Polygon, Rect};

/// Signed area: positive when the points run clockwise on the screen (y grows downwards).
pub fn signed_area(points: &[Point]) -> f32 {
    points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f32>() / 2.0
}

/// Andrew's monotone chain. The hull runs counter-clockwise on the screen.
pub fn convex_hull(points: &[Point]) -> Vec<Point> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    sorted.dedup();
    if sorted.len() < 3 {
        return sorted;
    }
    let cross = |o: Point, a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut hull: Vec<Point> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let ordered: Vec<Point> = if pass == 0 { sorted.clone() } else { sorted.iter().rev().copied().collect() };
        for p in ordered {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// The smallest rotated rectangle around all points; its length is the longer side.
pub fn min_rect(points: &[Point]) -> Option<Rect> {
    let hull = convex_hull(points);
    if hull.len() < 3 {
        return None;
    }
    let mut best: Option<(f32, Rect)> = None;
    for (a, b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
        let angle = (b.y - a.y).atan2(b.x - a.x);
        let (sin, cos) = angle.sin_cos();
        // Coordinates along the edge (u) and across it (v).
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &hull {
            let (u, v) = (p.x * cos + p.y * sin, -p.x * sin + p.y * cos);
            (u0, u1, v0, v1) = (u0.min(u), u1.max(u), v0.min(v), v1.max(v));
        }
        let (length, depth) = (u1 - u0, v1 - v0);
        let (cu, cv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let center = Point::new(cu * cos - cv * sin, cu * sin + cv * cos);
        let rect = if length >= depth {
            Rect { center, length, depth, angle }
        } else {
            Rect { center, length: depth, depth: length, angle: angle + std::f32::consts::FRAC_PI_2 }
        };
        if best.as_ref().is_none_or(|(area, _)| length * depth < *area) {
            best = Some((length * depth, rect));
        }
    }
    best.map(|(_, rect)| rect)
}

/// The part of a polygon on the side of a line that `normal` points to (Sutherland-Hodgman with
/// one edge). `origin` is a point on the line.
pub fn clip_half_plane(polygon: &[Point], origin: Point, normal: (f32, f32)) -> Vec<Point> {
    let side = |p: Point| (p.x - origin.x) * normal.0 + (p.y - origin.y) * normal.1;
    let mut out = Vec::new();
    for (i, &current) in polygon.iter().enumerate() {
        let previous = polygon[(i + polygon.len() - 1) % polygon.len()];
        let (s_prev, s_cur) = (side(previous), side(current));
        if (s_prev >= 0.0) != (s_cur >= 0.0) {
            out.push(previous.lerp(current, s_prev / (s_prev - s_cur)));
        }
        if s_cur >= 0.0 {
            out.push(current);
        }
    }
    if out.len() < 3 { Vec::new() } else { out }
}

/// Cuts a polygon in two along a line; the first part is on the side `normal` points to.
pub fn split_by_line(polygon: &[Point], origin: Point, normal: (f32, f32)) -> (Vec<Point>, Vec<Point>) {
    (clip_half_plane(polygon, origin, normal), clip_half_plane(polygon, origin, (-normal.0, -normal.1)))
}

/// The point of the path nearest to `p`, and its distance.
pub fn nearest_on_path(path: &[Point], p: Point) -> Option<(Point, f32)> {
    path.windows(2)
        .map(|s| {
            let (dx, dy) = (s[1].x - s[0].x, s[1].y - s[0].y);
            let len2 = dx * dx + dy * dy;
            let t = if len2 == 0.0 { 0.0 } else { (((p.x - s[0].x) * dx + (p.y - s[0].y) * dy) / len2).clamp(0.0, 1.0) };
            let q = Point::new(s[0].x + t * dx, s[0].y + t * dy);
            (q, q.distance(p))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Largest distance a corner of an inset polygon may be from its original corner, in offsets.
const MITER_LIMIT: f32 = 4.0;

/// Moves every edge of a polygon inwards by its own distance (`offsets[i]` for the edge from
/// `ring[i]` to `ring[i + 1]`). `None` when the polygon is too small or too pointed for that.
pub fn inset(ring: &[Point], offsets: &[f32]) -> Option<Vec<Point>> {
    let n = ring.len();
    if n < 3 || offsets.len() != n {
        return None;
    }
    let area = signed_area(ring);
    if area.abs() < f32::EPSILON {
        return None;
    }
    let inward = if area > 0.0 { 1.0 } else { -1.0 };
    // Direction and inward normal of every edge.
    let edges: Vec<((f32, f32), (f32, f32))> = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let len = a.distance(b).max(f32::EPSILON);
            let d = ((b.x - a.x) / len, (b.y - a.y) / len);
            (d, (-d.1 * inward, d.0 * inward))
        })
        .collect();
    let max_offset = offsets.iter().copied().fold(0.0, f32::max);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = (i + n - 1) % n;
        let ((d0, n0), (d1, n1)) = (edges[prev], edges[i]);
        let (o0, o1) = (offsets[prev], offsets[i]);
        // Corner i lies on the shifted lines of edge `prev` and edge `i`.
        let (a, b) = (Point::new(ring[i].x + n0.0 * o0, ring[i].y + n0.1 * o0), Point::new(ring[i].x + n1.0 * o1, ring[i].y + n1.1 * o1));
        let det = d0.0 * d1.1 - d0.1 * d1.0;
        let corner = if det.abs() < 1e-4 {
            a.lerp(b, 0.5)
        } else {
            let t = ((b.x - a.x) * d1.1 - (b.y - a.y) * d1.0) / det;
            Point::new(a.x + d0.0 * t, a.y + d0.1 * t)
        };
        if corner.distance(ring[i]) > MITER_LIMIT * max_offset.max(1.0) {
            return None;
        }
        out.push(corner);
    }
    // Edges that turned round or a polygon that did not shrink mean it collapsed.
    let shrunk = signed_area(&out);
    let kept_direction = (0..n).all(|i| {
        let (a, b) = (out[i], out[(i + 1) % n]);
        let d = edges[i].0;
        (b.x - a.x) * d.0 + (b.y - a.y) * d.1 > 0.0
    });
    (kept_direction && shrunk * area > 0.0 && shrunk.abs() < area.abs()).then_some(out)
}

/// Like `inset`, but by cutting the polygon along the shifted edge lines one after the other.
/// Exact for convex polygons, never spikes, and leaves less of a concave polygon. Used when the
/// polygon is too pointed for `inset`.
pub fn inset_by_cutting(ring: &[Point], offsets: &[f32]) -> Option<Vec<Point>> {
    let n = ring.len();
    let area = signed_area(ring);
    if n < 3 || offsets.len() != n || area.abs() < f32::EPSILON {
        return None;
    }
    let inward = if area > 0.0 { 1.0 } else { -1.0 };
    let mut inner = ring.to_vec();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let len = a.distance(b);
        if len < f32::EPSILON {
            continue;
        }
        let normal = (-(b.y - a.y) / len * inward, (b.x - a.x) / len * inward);
        let origin = Point::new(a.x + normal.0 * offsets[i], a.y + normal.1 * offsets[i]);
        inner = clip_half_plane(&inner, origin, normal);
        if inner.is_empty() {
            return None;
        }
    }
    Some(inner)
}

/// Whether a point lies in a polygon given as plain points.
pub fn contains(ring: &[Point], p: Point) -> bool {
    Polygon::new(ring.to_vec()).contains(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    fn square(size: f32) -> Vec<Point> {
        vec![p(0.0, 0.0), p(size, 0.0), p(size, size), p(0.0, size)]
    }

    #[test]
    fn the_area_is_signed_by_the_winding() {
        assert_eq!(signed_area(&square(10.0)), 100.0);
        let mut reversed = square(10.0);
        reversed.reverse();
        assert_eq!(signed_area(&reversed), -100.0);
    }

    #[test]
    fn the_hull_drops_inner_points() {
        let mut points = square(10.0);
        points.push(p(5.0, 5.0));
        assert_eq!(convex_hull(&points).len(), 4);
    }

    #[test]
    fn a_tilted_box_keeps_its_size() {
        let outline = Rect { center: p(50.0, 40.0), length: 30.0, depth: 12.0, angle: 0.6 }.corners();
        let r = min_rect(&outline).unwrap();
        assert!((r.length - 30.0).abs() < 0.01 && (r.depth - 12.0).abs() < 0.01, "{r:?}");
        assert!(r.center.distance(p(50.0, 40.0)) < 0.01);
    }

    #[test]
    fn two_points_have_no_rectangle() {
        assert!(min_rect(&[p(0.0, 0.0), p(1.0, 1.0)]).is_none());
    }

    #[test]
    fn a_polygon_cut_in_two_keeps_all_its_area() {
        let (a, b) = split_by_line(&square(10.0), p(4.0, 0.0), (1.0, 0.0));
        assert!((signed_area(&a).abs() - 60.0).abs() < 1e-3);
        assert!((signed_area(&b).abs() - 40.0).abs() < 1e-3);
    }

    #[test]
    fn a_cut_that_misses_the_polygon_leaves_nothing_on_the_far_side() {
        let (a, b) = split_by_line(&square(10.0), p(20.0, 0.0), (1.0, 0.0));
        assert!(a.is_empty());
        assert_eq!(b.len(), 4);
    }

    #[test]
    fn the_nearest_point_of_a_path_is_found() {
        let (q, d) = nearest_on_path(&[p(0.0, 0.0), p(10.0, 0.0)], p(4.0, 3.0)).unwrap();
        assert_eq!((q, d), (p(4.0, 0.0), 3.0));
        let (q, _) = nearest_on_path(&[p(0.0, 0.0), p(10.0, 0.0)], p(-5.0, 1.0)).unwrap();
        assert_eq!(q, p(0.0, 0.0));
    }

    #[test]
    fn a_square_shrinks_by_the_offsets() {
        let inner = inset(&square(10.0), &[1.0; 4]).unwrap();
        assert!((signed_area(&inner) - 64.0).abs() < 1e-3);
        assert!(inner.iter().all(|c| (1.0 - 1e-3..=9.0 + 1e-3).contains(&c.x) && (1.0 - 1e-3..=9.0 + 1e-3).contains(&c.y)));
    }

    #[test]
    fn every_edge_has_its_own_offset_and_the_winding_does_not_matter() {
        let mut ring = square(10.0);
        let inner = inset(&ring, &[0.0, 2.0, 0.0, 0.0]).unwrap();
        assert!((signed_area(&inner) - 80.0).abs() < 1e-3, "only the east side moves in");
        ring.reverse();
        let reversed = inset(&ring, &[1.0; 4]).unwrap();
        assert!((signed_area(&reversed).abs() - 64.0).abs() < 1e-3);
    }

    #[test]
    fn cutting_shrinks_a_convex_polygon_like_insetting() {
        let cut = inset_by_cutting(&square(10.0), &[1.0; 4]).unwrap();
        assert!((signed_area(&cut).abs() - 64.0).abs() < 1e-3);
        assert!(inset_by_cutting(&square(10.0), &[6.0; 4]).is_none());
    }

    #[test]
    fn cutting_copes_with_a_sharp_corner_that_insetting_gives_up_on() {
        let spike = vec![p(0.0, 0.0), p(200.0, 8.0), p(0.0, 16.0)];
        assert!(inset(&spike, &[3.0; 3]).is_none());
        let cut = inset_by_cutting(&spike, &[3.0; 3]).expect("some of it is left");
        assert!(signed_area(&cut).abs() < signed_area(&spike).abs());
    }

    #[test]
    fn a_polygon_that_is_too_small_cannot_be_inset() {
        assert!(inset(&square(10.0), &[6.0; 4]).is_none());
        assert!(inset(&square(10.0), &[1.0; 3]).is_none());
    }
}
