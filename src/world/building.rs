use super::Id;
use crate::geom::{Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Usage {
    Housing,
    Health,
    Office,
    Education,
    Commerce,
    Industry,
    Culture,
    Civic,
}

impl Usage {
    /// Floor area in m² that one person (a resident, a worker or a visitor) needs.
    pub fn area_per_person(self) -> f32 {
        match self {
            Self::Housing => 40.0,
            Self::Health | Self::Education => 25.0,
            Self::Office | Self::Civic => 20.0,
            Self::Commerce | Self::Culture => 30.0,
            Self::Industry => 60.0,
        }
    }
}

/// Ground-level shape occupied by a building. Triangles let buildings use narrow, acute-corner lots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Footprint {
    Rectangle(Rect),
    Quadrilateral([Point; 4]),
    Triangle([Point; 3]),
}

impl Footprint {
    pub fn center(self) -> Point {
        match self {
            Self::Rectangle(rect) => rect.center,
            Self::Quadrilateral(points) => Point::new(
                points.iter().map(|p| p.x).sum::<f32>() / 4.0,
                points.iter().map(|p| p.y).sum::<f32>() / 4.0,
            ),
            Self::Triangle(points) => Point::new(
                points.iter().map(|p| p.x).sum::<f32>() / 3.0,
                points.iter().map(|p| p.y).sum::<f32>() / 3.0,
            ),
        }
    }

    pub fn area(self) -> f32 {
        match self {
            Self::Rectangle(rect) => rect.area(),
            Self::Quadrilateral(points) => polygon_area(&points),
            Self::Triangle([a, b, c]) => {
                ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() * 0.5
            }
        }
    }

    pub fn points(self) -> Vec<Point> {
        match self {
            Self::Rectangle(rect) => rect.corners().to_vec(),
            Self::Quadrilateral(points) => points.to_vec(),
            Self::Triangle(points) => points.to_vec(),
        }
    }

    pub fn corners(self) -> Vec<Point> {
        self.points()
    }

    pub fn overlaps(self, other: Self) -> bool {
        let a = self.points();
        let b = other.points();
        !separated(&a, &b) && !separated(&b, &a)
    }

    /// Rectangle dimensions for the inspector; triangles are described by their area instead.
    pub fn rectangle(self) -> Option<Rect> {
        match self {
            Self::Rectangle(rect) => Some(rect),
            Self::Quadrilateral(_) | Self::Triangle(_) => None,
        }
    }
}

fn polygon_area(points: &[Point]) -> f32 {
    let twice_area: f32 = (0..points.len())
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            a.x * b.y - a.y * b.x
        })
        .sum();
    twice_area.abs() * 0.5
}

fn separated(a: &[Point], b: &[Point]) -> bool {
    (0..a.len()).any(|i| {
        let p = a[i];
        let q = a[(i + 1) % a.len()];
        let axis = (p.y - q.y, q.x - p.x);
        let project = |points: &[Point]| {
            points
                .iter()
                .map(|point| point.x * axis.0 + point.y * axis.1)
                .fold((f32::MAX, f32::MIN), |(low, high), value| (low.min(value), high.max(value)))
        };
        let (a_range, b_range) = (project(a), project(b));
        a_range.1 <= b_range.0 || b_range.1 <= a_range.0
    })
}

/// Height of one floor in metres.
pub const FLOOR_HEIGHT_M: f32 = 3.2;

#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    pub id: Id,
    pub ward: Id,
    pub footprint: Footprint,
    pub floors: u8,
    pub usage: Usage,
    /// People living, working or visiting at the same time.
    pub capacity: u32,
    pub age_years: u16,
    /// 0 (ruin) to 1 (like new).
    pub condition: f32,
    /// How well off the place is, 0 (shabby, cheap) to 1 (posh, expensive): the prices of shops
    /// and rents follow it.
    pub quality: f32,
}

impl Building {
    pub fn height_m(&self) -> f32 {
        f32::from(self.floors) * FLOOR_HEIGHT_M
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangular_footprints_have_their_real_area_and_center() {
        let footprint = Footprint::Triangle([Point::new(0.0, 0.0), Point::new(4.0, 0.0), Point::new(0.0, 4.0)]);
        assert_eq!(footprint.area(), 8.0);
        assert_eq!(footprint.center(), Point::new(4.0 / 3.0, 4.0 / 3.0));
        assert_eq!(footprint.points().len(), 3);
    }

    #[test]
    fn footprint_overlap_checks_rectangles_and_triangles() {
        let triangle = Footprint::Triangle([Point::new(0.0, 0.0), Point::new(4.0, 0.0), Point::new(0.0, 4.0)]);
        let overlapping = Footprint::Rectangle(Rect { center: Point::new(1.0, 1.0), length: 2.0, depth: 2.0, angle: 0.0 });
        let separate = Footprint::Rectangle(Rect { center: Point::new(5.0, 5.0), length: 2.0, depth: 2.0, angle: 0.0 });
        assert!(triangle.overlaps(overlapping));
        assert!(!triangle.overlaps(separate));
    }
}
