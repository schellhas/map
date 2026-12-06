//! Cuts lines and outlines at the edge of the map.

use light::geom::{Bounds, Point};

/// The parts of a line that lie inside `bounds`.
pub fn clip_line(line: &[Point], bounds: Bounds) -> Vec<Vec<Point>> {
    let mut pieces: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    for pair in line.windows(2) {
        match clip_segment(pair[0], pair[1], bounds) {
            Some((a, b)) => {
                if current.last() != Some(&a) {
                    if current.len() >= 2 {
                        pieces.push(std::mem::take(&mut current));
                    }
                    current = vec![a];
                }
                current.push(b);
            }
            None => {
                if current.len() >= 2 {
                    pieces.push(std::mem::take(&mut current));
                }
                current.clear();
            }
        }
    }
    if current.len() >= 2 {
        pieces.push(current);
    }
    pieces
}

/// Liang-Barsky: the part of the segment inside the rectangle.
fn clip_segment(a: Point, b: Point, bounds: Bounds) -> Option<(Point, Point)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-dx, a.x - bounds.min.x), (dx, bounds.max.x - a.x), (-dy, a.y - bounds.min.y), (dy, bounds.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((Point::new(a.x + t0 * dx, a.y + t0 * dy), Point::new(a.x + t1 * dx, a.y + t1 * dy)))
}

/// The part of a closed outline inside `bounds` (Sutherland-Hodgman). Empty when nothing is left.
pub fn clip_polygon(outline: &[Point], bounds: Bounds) -> Vec<Point> {
    type Inside = fn(Point, Bounds) -> bool;
    type Cross = fn(Point, Point, Bounds) -> Point;
    let edges: [(Inside, Cross); 4] = [
        (|p, b| p.x >= b.min.x, |a, c, b| cut_x(a, c, b.min.x)),
        (|p, b| p.x <= b.max.x, |a, c, b| cut_x(a, c, b.max.x)),
        (|p, b| p.y >= b.min.y, |a, c, b| cut_y(a, c, b.min.y)),
        (|p, b| p.y <= b.max.y, |a, c, b| cut_y(a, c, b.max.y)),
    ];
    let mut polygon = outline.to_vec();
    for (inside, cross) in edges {
        let input = std::mem::take(&mut polygon);
        for (i, &current) in input.iter().enumerate() {
            let previous = input[(i + input.len() - 1) % input.len()];
            match (inside(previous, bounds), inside(current, bounds)) {
                (true, true) => polygon.push(current),
                (true, false) => polygon.push(cross(previous, current, bounds)),
                (false, true) => polygon.extend([cross(previous, current, bounds), current]),
                (false, false) => {}
            }
        }
    }
    if polygon.len() < 3 { Vec::new() } else { polygon }
}

fn cut_x(a: Point, b: Point, x: f32) -> Point {
    let t = (x - a.x) / (b.x - a.x);
    Point::new(x, a.y + t * (b.y - a.y))
}

fn cut_y(a: Point, b: Point, y: f32) -> Point {
    let t = (y - a.y) / (b.y - a.y);
    Point::new(a.x + t * (b.x - a.x), y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Bounds = Bounds { min: Point::new(0.0, 0.0), max: Point::new(10.0, 10.0) };

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_line_inside_is_kept_whole() {
        let line = [p(1.0, 1.0), p(5.0, 5.0), p(9.0, 2.0)];
        assert_eq!(clip_line(&line, BOX), vec![line.to_vec()]);
    }

    #[test]
    fn a_line_leaving_the_box_is_cut_at_the_edge() {
        assert_eq!(clip_line(&[p(5.0, 5.0), p(15.0, 5.0)], BOX), vec![vec![p(5.0, 5.0), p(10.0, 5.0)]]);
    }

    #[test]
    fn a_line_that_leaves_and_returns_becomes_two_pieces() {
        let pieces = clip_line(&[p(2.0, 5.0), p(2.0, -5.0), p(8.0, -5.0), p(8.0, 5.0)], BOX);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0], vec![p(2.0, 5.0), p(2.0, 0.0)]);
        assert_eq!(pieces[1], vec![p(8.0, 0.0), p(8.0, 5.0)]);
    }

    #[test]
    fn a_line_outside_disappears() {
        assert!(clip_line(&[p(20.0, 0.0), p(30.0, 5.0)], BOX).is_empty());
    }

    #[test]
    fn a_polygon_is_cut_to_the_box() {
        let square = [p(5.0, 5.0), p(15.0, 5.0), p(15.0, 15.0), p(5.0, 15.0)];
        let area = light::geom::Polygon::new(clip_polygon(&square, BOX)).area();
        assert!((area - 25.0).abs() < 1e-3);
    }

    #[test]
    fn a_polygon_around_the_box_becomes_the_box_and_one_outside_nothing() {
        let big = [p(-5.0, -5.0), p(15.0, -5.0), p(15.0, 15.0), p(-5.0, 15.0)];
        assert!((light::geom::Polygon::new(clip_polygon(&big, BOX)).area() - 100.0).abs() < 1e-3);
        assert!(clip_polygon(&[p(20.0, 20.0), p(30.0, 20.0), p(30.0, 30.0)], BOX).is_empty());
    }
}
