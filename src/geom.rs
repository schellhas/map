//! Plain 2D geometry in metres. The origin is top left, x grows to the right, y grows downwards.

/// A position on the map.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    /// The point `t` of the way from `self` to `other` (0 is `self`, 1 is `other`).
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(self.x + (other.x - self.x) * t, self.y + (other.y - self.y) * t)
    }
}

/// Total length of a polyline.
pub fn path_length(path: &[Point]) -> f32 {
    path.windows(2).map(|s| s[0].distance(s[1])).sum()
}

/// The polyline moved sideways by `offset` metres (positive is to the right of the direction of
/// travel on a y-down map). Corners are mitred, with the sharpest ones limited.
pub fn offset_path(path: &[Point], offset: f32) -> Vec<Point> {
    let normal = |a: Point, b: Point| {
        let len = a.distance(b).max(1e-6);
        ((a.y - b.y) / len, (b.x - a.x) / len)
    };
    (0..path.len())
        .map(|i| {
            let before = (i > 0).then(|| normal(path[i - 1], path[i]));
            let after = (i + 1 < path.len()).then(|| normal(path[i], path[i + 1]));
            let (nx, ny) = match (before, after) {
                (Some(a), Some(b)) => {
                    let (mx, my) = (a.0 + b.0, a.1 + b.1);
                    let len = mx.hypot(my).max(1e-6);
                    let (mx, my) = (mx / len, my / len);
                    // Stretch across a corner so that the line keeps its distance, but not wildly.
                    let stretch = 1.0 / (mx * a.0 + my * a.1).max(0.5);
                    (mx * stretch, my * stretch)
                }
                (Some(n), None) | (None, Some(n)) => n,
                (None, None) => (0.0, 0.0),
            };
            Point::new(path[i].x + nx * offset, path[i].y + ny * offset)
        })
        .collect()
}

/// Where the segments `a`-`b` and `c`-`d` cross or touch, if they do. Ends that miss each other by
/// less than `tolerance` metres still count as touching.
pub fn segment_intersection(a: Point, b: Point, c: Point, d: Point, tolerance: f32) -> Option<Point> {
    let (r, s) = ((b.x - a.x, b.y - a.y), (d.x - c.x, d.y - c.y));
    let denominator = r.0 * s.1 - r.1 * s.0;
    let (len_r, len_s) = (a.distance(b).max(1e-6), c.distance(d).max(1e-6));
    if denominator.abs() < 1e-6 * len_r * len_s {
        return None; // parallel
    }
    let qp = (c.x - a.x, c.y - a.y);
    let t = (qp.0 * s.1 - qp.1 * s.0) / denominator;
    let u = (qp.0 * r.1 - qp.1 * r.0) / denominator;
    let (slack_t, slack_u) = (tolerance / len_r, tolerance / len_s);
    ((-slack_t..=1.0 + slack_t).contains(&t) && (-slack_u..=1.0 + slack_u).contains(&u)).then(|| a.lerp(b, t.clamp(0.0, 1.0)))
}

/// How far along the polyline (in metres) the point nearest to `p` lies.
pub fn distance_along_path(path: &[Point], p: Point) -> f32 {
    let (mut best, mut best_distance, mut walked) = (0.0, f32::INFINITY, 0.0);
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        let t = if length == 0.0 { 0.0 } else { (((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / (length * length)).clamp(0.0, 1.0) };
        let nearest = a.lerp(b, t);
        if p.distance(nearest) < best_distance {
            best_distance = p.distance(nearest);
            best = walked + t * length;
        }
        walked += length;
    }
    best
}

/// The part of the polyline from `from` to `to` metres along it.
pub fn sub_path(path: &[Point], from: f32, to: f32) -> Vec<Point> {
    let mut out = Vec::new();
    let mut walked = 0.0;
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        let (start, end) = (walked, walked + length);
        walked = end;
        if end <= from || start >= to || length == 0.0 {
            continue;
        }
        if out.is_empty() {
            out.push(a.lerp(b, ((from - start) / length).max(0.0)));
        }
        out.push(a.lerp(b, ((to - start) / length).min(1.0)));
    }
    out
}

/// Pieces of a line of the given length: `dash` metres drawn, `gap` metres left out, and so on.
/// `gap` 0 gives the whole line. Everything inside a `skip` range is cut out.
pub fn dashes(length: f32, dash: f32, gap: f32, skips: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut pieces = Vec::new();
    let mut start = 0.0;
    while start < length {
        pieces.push((start, (start + dash).min(length)));
        start += dash + gap;
        if gap == 0.0 {
            break;
        }
    }
    if gap == 0.0 {
        pieces = vec![(0.0, length)];
    }
    for &(from, to) in skips {
        pieces = pieces
            .into_iter()
            .flat_map(|(a, b)| {
                if b <= from || a >= to {
                    vec![(a, b)]
                } else {
                    vec![(a, from.min(b)), (to.max(a), b)]
                }
            })
            .filter(|(a, b)| b - a > MIN_PIECE_M)
            .collect();
    }
    pieces
}

/// Shorter pieces are not worth drawing.
const MIN_PIECE_M: f32 = 0.3;

/// Shortest distance from `p` to a polyline.
pub fn distance_to_path(path: &[Point], p: Point) -> f32 {
    path.windows(2)
        .map(|s| distance_to_segment(p, s[0], s[1]))
        .fold(f32::INFINITY, f32::min)
}

fn distance_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq == 0.0 {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0)
    };
    p.distance(Point::new(a.x + t * dx, a.y + t * dy))
}

/// A closed outline (the last point connects back to the first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Polygon {
    pub points: Vec<Point>,
}

impl Polygon {
    pub fn new(points: Vec<Point>) -> Self {
        Self { points }
    }

    /// Area in m² (shoelace formula, independent of the winding direction).
    pub fn area(&self) -> f32 {
        let n = self.points.len();
        let twice: f32 = (0..n)
            .map(|i| {
                let (a, b) = (self.points[i], self.points[(i + 1) % n]);
                a.x * b.y - b.x * a.y
            })
            .sum();
        twice.abs() / 2.0
    }

    /// The centre of mass of the enclosed area (the plain average of the points for a flat shape).
    pub fn centroid(&self) -> Point {
        let n = self.points.len();
        let (mut twice_area, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            let cross = a.x * b.y - b.x * a.y;
            twice_area += cross;
            cx += (a.x + b.x) * cross;
            cy += (a.y + b.y) * cross;
        }
        if twice_area.abs() < 1e-3 {
            let sum = self.points.iter().fold((0.0, 0.0), |s, p| (s.0 + p.x, s.1 + p.y));
            return Point::new(sum.0 / n.max(1) as f32, sum.1 / n.max(1) as f32);
        }
        Point::new(cx / (3.0 * twice_area), cy / (3.0 * twice_area))
    }

    /// Distance from `p` to the outline (not to the area).
    pub fn distance_to_boundary(&self, p: Point) -> f32 {
        let mut closed = self.points.clone();
        closed.extend(self.points.first());
        distance_to_path(&closed, p)
    }

    /// Point in polygon by ray casting.
    pub fn contains(&self, p: Point) -> bool {
        let n = self.points.len();
        let mut inside = false;
        for i in 0..n {
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
        }
        inside
    }
}

/// An axis aligned box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            min: Point::new(x, y),
            max: Point::new(x + width, y + height),
        }
    }

    /// The smallest box around all `points`.
    pub fn enclosing(points: &[Point]) -> Self {
        let first = points.first().copied().unwrap_or_default();
        points.iter().fold(Self { min: first, max: first }, |b, p| Self {
            min: Point::new(b.min.x.min(p.x), b.min.y.min(p.y)),
            max: Point::new(b.max.x.max(p.x), b.max.y.max(p.y)),
        })
    }

    /// True when the two boxes share at least a point.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.max.x >= other.min.x
            && self.min.x <= other.max.x
            && self.max.y >= other.min.y
            && self.min.y <= other.max.y
    }

    /// True when `other` lies completely inside this box.
    pub fn encloses(&self, other: &Self) -> bool {
        self.contains(other.min) && self.contains(other.max)
    }

    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn center(&self) -> Point {
        Point::new((self.min.x + self.max.x) / 2.0, (self.min.y + self.max.y) / 2.0)
    }

    pub fn contains(&self, p: Point) -> bool {
        (self.min.x..=self.max.x).contains(&p.x) && (self.min.y..=self.max.y).contains(&p.y)
    }

    /// The box shrunk by `margin` on every side.
    pub fn inset(&self, margin: f32) -> Self {
        Self {
            min: Point::new(self.min.x + margin, self.min.y + margin),
            max: Point::new(self.max.x - margin, self.max.y - margin),
        }
    }

    pub fn to_polygon(&self) -> Polygon {
        Polygon::new(vec![
            self.min,
            Point::new(self.max.x, self.min.y),
            self.max,
            Point::new(self.min.x, self.max.y),
        ])
    }

    /// Splits the box into `cols` x `rows` equal cells without gaps, row by row.
    pub fn subdivide(&self, cols: usize, rows: usize) -> Vec<Bounds> {
        let (w, h) = (self.width() / cols as f32, self.height() / rows as f32);
        (0..rows)
            .flat_map(|r| {
                (0..cols).map(move |c| {
                    Bounds::new(self.min.x + c as f32 * w, self.min.y + r as f32 * h, w, h)
                })
            })
            .collect()
    }
}

/// A rotated rectangle: centre, length (along the angle), depth and the angle in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub center: Point,
    pub length: f32,
    pub depth: f32,
    pub angle: f32,
}

impl Rect {
    pub fn area(&self) -> f32 {
        self.length * self.depth
    }

    /// True when the two rectangles share some area (touching edges do not count).
    pub fn overlaps(&self, other: &Self) -> bool {
        let (a, b) = (self.corners(), other.corners());
        [self.angle, other.angle].into_iter().all(|angle| {
            let (sin, cos) = angle.sin_cos();
            [(cos, sin), (-sin, cos)].into_iter().all(|(ax, ay)| {
                let project = |c: &[Point; 4]| {
                    c.iter().map(|p| p.x * ax + p.y * ay).fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)))
                };
                let ((a_lo, a_hi), (b_lo, b_hi)) = (project(&a), project(&b));
                a_lo < b_hi && b_lo < a_hi
            })
        })
    }

    /// The same rectangle, `margin` metres bigger on every side.
    pub fn grown(&self, margin: f32) -> Self {
        Self { length: self.length + 2.0 * margin, depth: self.depth + 2.0 * margin, ..*self }
    }

    /// The four corners, clockwise on screen.
    pub fn corners(&self) -> [Point; 4] {
        let (sin, cos) = self.angle.sin_cos();
        let (hl, hd) = (self.length / 2.0, self.depth / 2.0);
        [(-hl, -hd), (hl, -hd), (hl, hd), (-hl, hd)].map(|(x, y)| {
            Point::new(
                self.center.x + x * cos - y * sin,
                self.center.y + x * sin + y * cos,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-3;

    #[test]
    fn path_length_sums_segments() {
        let path = [Point::new(0.0, 0.0), Point::new(3.0, 4.0), Point::new(3.0, 10.0)];
        assert!((path_length(&path) - 11.0).abs() < EPS);
    }

    #[test]
    fn an_offset_path_runs_beside_the_original() {
        let path = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(20.0, 0.0)];
        let right = offset_path(&path, 3.0);
        assert!(right.iter().all(|p| (p.y - 3.0).abs() < EPS), "{right:?}");
        let left = offset_path(&path, -3.0);
        assert!(left.iter().all(|p| (p.y + 3.0).abs() < EPS));
        let bent = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0)];
        let beside = offset_path(&bent, 2.0);
        assert!(beside.iter().zip(bent).all(|(o, p)| (o.distance(p) - 2.0).abs() < 0.9));
    }

    #[test]
    fn segments_cross_touch_or_miss() {
        let p = Point::new;
        assert_eq!(segment_intersection(p(0.0, 0.0), p(10.0, 10.0), p(0.0, 10.0), p(10.0, 0.0), 0.0), Some(p(5.0, 5.0)));
        assert!(segment_intersection(p(0.0, 0.0), p(10.0, 0.0), p(0.0, 5.0), p(10.0, 5.0), 0.0).is_none(), "parallel");
        assert!(segment_intersection(p(0.0, 0.0), p(4.0, 0.0), p(5.0, -3.0), p(5.0, 3.0), 0.0).is_none(), "too short");
        assert!(segment_intersection(p(0.0, 0.0), p(4.0, 0.0), p(5.0, -3.0), p(5.0, 3.0), 1.5).is_some(), "close enough");
        assert!(segment_intersection(p(0.0, 0.0), p(10.0, 0.0), p(10.0, 0.0), p(10.0, 5.0), 0.1).is_some(), "end to end");
    }

    #[test]
    fn distance_along_a_path_and_sub_paths() {
        let path = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0)];
        assert!((distance_along_path(&path, Point::new(4.0, 3.0)) - 4.0).abs() < EPS);
        assert!((distance_along_path(&path, Point::new(12.0, 6.0)) - 16.0).abs() < EPS);
        let part = sub_path(&path, 5.0, 15.0);
        assert_eq!(part, vec![Point::new(5.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 5.0)]);
        assert!((path_length(&part) - 10.0).abs() < EPS);
        assert!(sub_path(&path, 30.0, 40.0).is_empty());
    }

    #[test]
    fn dashes_leave_gaps_and_skip_junctions() {
        let d = dashes(20.0, 3.0, 6.0, &[]);
        assert_eq!(d, vec![(0.0, 3.0), (9.0, 12.0), (18.0, 20.0)]);
        assert_eq!(dashes(20.0, 3.0, 0.0, &[]), vec![(0.0, 20.0)]);
        let cut = dashes(20.0, 3.0, 0.0, &[(8.0, 12.0)]);
        assert_eq!(cut, vec![(0.0, 8.0), (12.0, 20.0)]);
        assert!(dashes(20.0, 3.0, 6.0, &[(0.0, 20.0)]).is_empty());
    }

    #[test]
    fn distance_to_path_clamps_to_the_ends() {
        let path = [Point::new(0.0, 0.0), Point::new(10.0, 0.0)];
        assert!((distance_to_path(&path, Point::new(5.0, 3.0)) - 3.0).abs() < EPS);
        assert!((distance_to_path(&path, Point::new(13.0, 4.0)) - 5.0).abs() < EPS);
    }

    #[test]
    fn polygon_area_and_containment() {
        let square = Bounds::new(0.0, 0.0, 10.0, 20.0).to_polygon();
        assert!((square.area() - 200.0).abs() < EPS);
        assert!(square.contains(Point::new(5.0, 5.0)));
        assert!(!square.contains(Point::new(11.0, 5.0)));
    }

    #[test]
    fn subdivide_tiles_without_gaps() {
        let b = Bounds::new(10.0, 20.0, 300.0, 200.0);
        let cells = b.subdivide(3, 2);
        assert_eq!(cells.len(), 6);
        let area: f32 = cells.iter().map(|c| c.to_polygon().area()).sum();
        assert!((area - 60_000.0).abs() < 1.0);
        assert_eq!(cells[0].min, b.min);
        assert_eq!(cells[5].max, b.max);
    }

    #[test]
    fn enclosing_overlaps_and_encloses() {
        let a = Bounds::enclosing(&[Point::new(5.0, 9.0), Point::new(1.0, 2.0), Point::new(3.0, 4.0)]);
        assert_eq!((a.min, a.max), (Point::new(1.0, 2.0), Point::new(5.0, 9.0)));
        let inner = Bounds::new(2.0, 3.0, 1.0, 1.0);
        let apart = Bounds::new(10.0, 10.0, 1.0, 1.0);
        assert!(a.overlaps(&inner) && !a.overlaps(&apart));
        assert!(a.encloses(&inner) && !inner.encloses(&a));
    }

    #[test]
    fn rectangles_overlap_only_when_they_share_area() {
        let rect = |x: f32, angle: f32| Rect { center: Point::new(x, 0.0), length: 10.0, depth: 4.0, angle };
        assert!(rect(0.0, 0.0).overlaps(&rect(8.0, 0.0)));
        assert!(!rect(0.0, 0.0).overlaps(&rect(10.0, 0.0)), "touching is not overlapping");
        assert!(!rect(0.0, 0.0).overlaps(&rect(20.0, 0.3)));
        // A rotated rectangle can reach into a gap that the bounding boxes would block.
        let tilted = Rect { center: Point::new(0.0, 6.0), length: 10.0, depth: 2.0, angle: 0.0 };
        let diagonal = Rect { center: Point::new(7.5, 6.5), length: 10.0, depth: 1.0, angle: 0.9 };
        assert!(!tilted.overlaps(&diagonal));
        assert!(rect(0.0, 0.0).grown(2.0).overlaps(&rect(11.0, 0.0)));
    }

    #[test]
    fn centroid_and_boundary_distance() {
        let square = Bounds::new(0.0, 0.0, 10.0, 10.0).to_polygon();
        assert!(square.centroid().distance(Point::new(5.0, 5.0)) < EPS);
        assert!((square.distance_to_boundary(Point::new(5.0, 2.0)) - 2.0).abs() < EPS);
        assert!((square.distance_to_boundary(Point::new(5.0, 12.0)) - 2.0).abs() < EPS);
    }

    #[test]
    fn lerp_goes_from_one_point_to_the_other() {
        let (a, b) = (Point::new(0.0, 10.0), Point::new(10.0, 20.0));
        assert_eq!(a.lerp(b, 0.0), a);
        assert_eq!(a.lerp(b, 0.5), Point::new(5.0, 15.0));
    }

    #[test]
    fn rotated_rect_keeps_its_area() {
        let rect = Rect { center: Point::new(50.0, 50.0), length: 20.0, depth: 10.0, angle: 0.7 };
        let outline = Polygon::new(rect.corners().to_vec());
        assert!((outline.area() - rect.area()).abs() < EPS);
        assert!(outline.contains(rect.center));
    }
}
