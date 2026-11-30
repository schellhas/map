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
}

/// Total length of a polyline.
pub fn path_length(path: &[Point]) -> f32 {
    path.windows(2).map(|s| s[0].distance(s[1])).sum()
}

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
    fn rotated_rect_keeps_its_area() {
        let rect = Rect { center: Point::new(50.0, 50.0), length: 20.0, depth: 10.0, angle: 0.7 };
        let outline = Polygon::new(rect.corners().to_vec());
        assert!((outline.area() - rect.area()).abs() < EPS);
        assert!(outline.contains(rect.center));
    }
}
