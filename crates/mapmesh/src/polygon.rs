//! Polygon triangulation.

use glam::DVec2;
use mapdata::{LonLat, Polygon};

/// The outer ring followed by every hole ring, plus the start index of each hole.
pub struct Rings {
    pub points: Vec<LonLat>,
    pub hole_starts: Vec<usize>,
}

impl Rings {
    #[must_use]
    pub fn of(polygon: &Polygon) -> Self {
        let mut points = polygon.outer.clone();
        let mut hole_starts = Vec::with_capacity(polygon.holes.len());
        for hole in &polygon.holes {
            hole_starts.push(points.len());
            points.extend_from_slice(hole);
        }
        Self {
            points,
            hole_starts,
        }
    }
}

/// Triangulates `points` (outer ring, then hole rings starting at
/// `hole_starts`). Returns triangle corner indices into `points`; empty for
/// degenerate input.
#[must_use]
pub fn triangulate(points: &[DVec2], hole_starts: &[usize]) -> Vec<u32> {
    let outer_len = hole_starts.first().copied().unwrap_or(points.len());
    if outer_len < 3 {
        return Vec::new();
    }
    let flat: Vec<f64> = points.iter().flat_map(|p| [p.x, p.y]).collect();
    earcutr::earcut(&flat, hole_starts, 2)
        .map(|indices| indices.into_iter().map(|i| i as u32).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_becomes_two_triangles() {
        let ring = [
            DVec2::new(0.0, 0.0),
            DVec2::new(1.0, 0.0),
            DVec2::new(1.0, 1.0),
            DVec2::new(0.0, 1.0),
        ];
        assert_eq!(triangulate(&ring, &[]).len(), 6);
    }

    #[test]
    fn concave_l_shape_covers_its_area() {
        let ring = [
            DVec2::new(0.0, 0.0),
            DVec2::new(2.0, 0.0),
            DVec2::new(2.0, 1.0),
            DVec2::new(1.0, 1.0),
            DVec2::new(1.0, 2.0),
            DVec2::new(0.0, 2.0),
        ];
        let tris = triangulate(&ring, &[]);
        let area: f64 = tris
            .chunks(3)
            .map(|t| {
                let (a, b, c) = (
                    ring[t[0] as usize],
                    ring[t[1] as usize],
                    ring[t[2] as usize],
                );
                0.5 * ((b - a).perp_dot(c - a)).abs()
            })
            .sum();
        assert!((area - 3.0).abs() < 1e-9, "{area}");
    }

    fn triangle_area(points: &[DVec2], tris: &[u32]) -> f64 {
        tris.chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| points[i as usize]);
                0.5 * (b - a).perp_dot(c - a).abs()
            })
            .sum()
    }

    #[test]
    fn hole_is_cut_out_of_the_area() {
        let square = |lo: f64, hi: f64| {
            [(lo, lo), (hi, lo), (hi, hi), (lo, hi)].map(|(x, y)| DVec2::new(x, y))
        };
        let points: Vec<DVec2> = [square(0.0, 4.0), square(1.0, 2.0)].concat();
        let tris = triangulate(&points, &[4]);
        assert!(tris.iter().all(|&i| (i as usize) < points.len()));
        let area = triangle_area(&points, &tris);
        assert!((area - 15.0).abs() < 1e-9, "{area}");
    }

    #[test]
    fn rings_concatenate_outer_then_holes() {
        let ring = |lon: f64| vec![LonLat { lon, lat: 0.0 }; 3];
        let rings = Rings::of(&Polygon {
            outer: ring(0.0),
            holes: vec![ring(1.0), ring(2.0)],
        });
        assert_eq!(rings.points.len(), 9);
        assert_eq!(rings.hole_starts, [3, 6]);
        assert_eq!(rings.points[6].lon, 2.0);
    }

    #[test]
    fn degenerate_input_yields_nothing() {
        assert_eq!(triangulate(&[], &[]), []);
        assert_eq!(triangulate(&[DVec2::ZERO, DVec2::X], &[]), []);
        assert_eq!(
            triangulate(&[DVec2::ZERO, DVec2::X, DVec2::new(2.0, 0.0)], &[]),
            []
        );
    }
}
