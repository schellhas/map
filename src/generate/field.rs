//! The tensor field: at every point of the map it says in which direction the main streets and
//! the cross streets run (after Chen et al., "Interactive procedural street modeling"). Several
//! basis fields are blended by weights that fade with distance: a grid, a radial field around the
//! centre and fields that follow the river, so streets run along the water and across it.

use super::noise::Noise;
use super::shapes::nearest_on_path;
use crate::geom::Point;

/// The two kinds of streets: those along the major direction of the field, and those across.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Major,
    Minor,
}

enum Shape {
    /// The same direction everywhere (an angle in radians).
    Grid(f32),
    /// Pointing away from a centre.
    Radial(Point),
    /// Parallel to a line (a river bank).
    Along(Vec<Point>),
}

struct Basis {
    shape: Shape,
    /// How strong it is where it is strongest.
    weight: f32,
    /// Distance (metres) over which its influence fades; `None` means everywhere alike.
    reach: Option<f32>,
}

/// Slow wobble of the direction so that streets are not ruler-straight, in radians.
const WOBBLE_RAD: f32 = 0.22;
const WOBBLE_SCALE_M: f32 = 520.0;
/// Below this strength the direction is not trusted (two bases cancel out).
const MIN_STRENGTH: f32 = 1e-3;

pub struct Field {
    bases: Vec<Basis>,
    noise: Noise,
}

impl Field {
    pub fn new(noise: Noise) -> Self {
        Self { bases: Vec::new(), noise }
    }

    pub fn with_grid(mut self, angle: f32, weight: f32) -> Self {
        self.bases.push(Basis { shape: Shape::Grid(angle), weight, reach: None });
        self
    }

    pub fn with_radial(mut self, center: Point, weight: f32, reach: f32) -> Self {
        self.bases.push(Basis { shape: Shape::Radial(center), weight, reach: Some(reach) });
        self
    }

    pub fn with_along(mut self, line: Vec<Point>, weight: f32, reach: f32) -> Self {
        self.bases.push(Basis { shape: Shape::Along(line), weight, reach: Some(reach) });
        self
    }

    /// The blended tensor as (cos 2θ, sin 2θ) times its strength, θ being the major direction.
    fn blend(&self, p: Point) -> (f32, f32) {
        let (mut c, mut s) = (0.0, 0.0);
        for basis in &self.bases {
            let (angle, distance) = match &basis.shape {
                Shape::Grid(a) => (*a, 0.0),
                Shape::Radial(center) => ((p.y - center.y).atan2(p.x - center.x), p.distance(*center)),
                Shape::Along(line) => match nearest_on_path(line, p) {
                    Some((q, d)) => (tangent_at(line, q), d),
                    None => continue,
                },
            };
            let fade = basis.reach.map_or(1.0, |reach| (-(distance / reach).powi(2)).exp());
            let w = basis.weight * fade;
            c += w * (2.0 * angle).cos();
            s += w * (2.0 * angle).sin();
        }
        (c, s)
    }

    /// The unit direction of streets of this level at `p`, or `None` where the field is undecided.
    /// Streets have no front or back: the opposite vector is just as good.
    pub fn direction(&self, p: Point, level: Level) -> Option<(f32, f32)> {
        let (c, s) = self.blend(p);
        if c.hypot(s) < MIN_STRENGTH {
            return None;
        }
        let wobble = WOBBLE_RAD * self.noise.fbm(p.x / WOBBLE_SCALE_M, p.y / WOBBLE_SCALE_M, 2);
        let major = s.atan2(c) / 2.0 + wobble;
        let angle = if level == Level::Major { major } else { major + std::f32::consts::FRAC_PI_2 };
        Some((angle.cos(), angle.sin()))
    }
}

/// The direction of the line at the point `q` on it, in radians.
fn tangent_at(line: &[Point], q: Point) -> f32 {
    let segment = line.windows(2).min_by(|a, b| {
        let da = nearest_on_path(a, q).map_or(f32::MAX, |r| r.1);
        let db = nearest_on_path(b, q).map_or(f32::MAX, |r| r.1);
        da.total_cmp(&db)
    });
    segment.map_or(0.0, |s| (s[1].y - s[0].y).atan2(s[1].x - s[0].x))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    fn angle_of(d: (f32, f32)) -> f32 {
        d.1.atan2(d.0)
    }

    /// The angle between two directions, ignoring front and back, in [0, pi/2].
    fn between(a: f32, b: f32) -> f32 {
        let d = (a - b).rem_euclid(std::f32::consts::PI);
        d.min(std::f32::consts::PI - d)
    }

    #[test]
    fn a_grid_gives_the_same_direction_everywhere_and_minor_streets_cross_it() {
        let field = Field::new(Noise::new(1)).with_grid(0.5, 1.0);
        for q in [p(0.0, 0.0), p(900.0, 400.0), p(-300.0, 1200.0)] {
            let major = angle_of(field.direction(q, Level::Major).unwrap());
            let minor = angle_of(field.direction(q, Level::Minor).unwrap());
            assert!(between(major, 0.5) < WOBBLE_RAD + 1e-3);
            assert!((between(major, minor) - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        }
    }

    #[test]
    fn a_radial_field_points_away_from_its_centre() {
        let field = Field::new(Noise::new(1)).with_radial(p(0.0, 0.0), 1.0, 1e6);
        let d = angle_of(field.direction(p(100.0, 0.0), Level::Major).unwrap());
        assert!(between(d, 0.0) < WOBBLE_RAD + 1e-3);
        let d = angle_of(field.direction(p(0.0, 100.0), Level::Major).unwrap());
        assert!(between(d, std::f32::consts::FRAC_PI_2) < WOBBLE_RAD + 1e-3);
    }

    #[test]
    fn a_field_along_a_line_wins_near_it_and_fades_away_from_it() {
        let river = vec![p(0.0, 0.0), p(1000.0, 0.0)];
        let field = Field::new(Noise::new(1)).with_grid(std::f32::consts::FRAC_PI_2, 0.3).with_along(river, 1.0, 100.0);
        let near = angle_of(field.direction(p(500.0, 10.0), Level::Major).unwrap());
        assert!(between(near, 0.0) < 0.4, "near the river the streets run along it");
        let far = angle_of(field.direction(p(500.0, 800.0), Level::Major).unwrap());
        assert!(between(far, std::f32::consts::FRAC_PI_2) < 0.4, "far away the grid rules");
    }

    #[test]
    fn two_bases_that_cancel_leave_the_direction_undecided() {
        let field = Field::new(Noise::new(1)).with_grid(0.0, 1.0).with_grid(std::f32::consts::FRAC_PI_2, 1.0);
        assert_eq!(field.direction(p(5.0, 5.0), Level::Major), None);
    }

    #[test]
    fn directions_are_unit_vectors_and_the_field_is_deterministic() {
        let field = Field::new(Noise::new(3)).with_grid(0.2, 1.0).with_radial(p(50.0, 50.0), 0.8, 300.0);
        for i in 0..50 {
            let q = p(i as f32 * 37.0, i as f32 * 21.0);
            let (x, y) = field.direction(q, Level::Major).unwrap();
            assert!((x.hypot(y) - 1.0).abs() < 1e-4);
            assert_eq!(field.direction(q, Level::Major), field.direction(q, Level::Major));
        }
    }
}
