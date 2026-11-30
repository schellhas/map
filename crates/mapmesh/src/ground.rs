//! Flat ground fills (water, green areas).

use mapdata::Polygon;

use crate::polygon::{Rings, triangulate};
use crate::space::ChunkSpace;
use crate::vertex::{MeshData, Paint};

/// Adds a filled polygon at ground level.
pub fn add_area(mesh: &mut MeshData, space: &ChunkSpace, polygon: &Polygon, paint: Paint) {
    let rings = Rings::of(polygon);
    let plane: Vec<_> = rings.points.iter().map(|&p| space.plane_point(p)).collect();
    let triangles = triangulate(&plane, &rings.hole_starts);
    if triangles.is_empty() {
        return;
    }
    let base = mesh.vertices.len() as u32;
    for &p in &rings.points {
        mesh.push_vertex(space.vertex(p, 0.0, paint));
    }
    mesh.indices.extend(triangles.into_iter().map(|i| base + i));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mapdata::LonLat;

    fn ring(lon: f64, lat: f64, size: f64) -> Vec<LonLat> {
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .map(|(x, y)| LonLat {
                lon: lon + x * size,
                lat: lat + y * size,
            })
            .to_vec()
    }

    pub(crate) fn square(lon: f64, lat: f64, size: f64) -> Polygon {
        Polygon::simple(ring(lon, lat, size))
    }

    /// A square with a centred hole of a quarter of its width.
    pub(crate) fn square_with_hole(lon: f64, lat: f64, size: f64) -> Polygon {
        Polygon {
            outer: ring(lon, lat, size),
            holes: vec![ring(lon + size * 0.375, lat + size * 0.375, size * 0.25)],
        }
    }

    #[test]
    fn area_adds_one_vertex_per_corner_and_two_triangles() {
        let space = ChunkSpace::new(0.9, 0.15);
        let mut mesh = MeshData::default();
        add_area(&mut mesh, &space, &square(8.6, 51.5, 0.001), [1, 2, 3, 255]);
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.indices.len(), 6);
        assert!(mesh.indices.iter().all(|&i| i < 4));
    }

    #[test]
    fn indices_are_offset_when_appending_a_second_area() {
        let space = ChunkSpace::new(0.9, 0.15);
        let mut mesh = MeshData::default();
        add_area(&mut mesh, &space, &square(8.6, 51.5, 0.001), [0; 4]);
        add_area(&mut mesh, &space, &square(8.61, 51.5, 0.001), [0; 4]);
        assert_eq!(mesh.vertices.len(), 8);
        assert!(mesh.indices[6..].iter().all(|&i| (4..8).contains(&i)));
    }

    /// Sum of the triangle areas of `mesh` in the flat-map plane, m^2.
    fn plane_area(mesh: &MeshData) -> f64 {
        mesh.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| {
                    let [x, y] = mesh.vertices[i as usize].map_position;
                    glam::DVec2::new(f64::from(x), f64::from(y))
                });
                0.5 * (b - a).perp_dot(c - a).abs()
            })
            .sum()
    }

    #[test]
    fn hole_is_subtracted_from_the_filled_area() {
        let space = ChunkSpace::new(0.9, 0.15);
        let (mut solid, mut holed) = (MeshData::default(), MeshData::default());
        add_area(&mut solid, &space, &square(8.6, 51.5, 0.001), [0; 4]);
        add_area(
            &mut holed,
            &space,
            &square_with_hole(8.6, 51.5, 0.001),
            [0; 4],
        );
        assert_eq!(holed.vertices.len(), 8);
        assert!(holed.indices.iter().all(|&i| i < 8));
        let ratio = plane_area(&holed) / plane_area(&solid);
        assert!((ratio - (1.0 - 0.0625)).abs() < 1e-3, "{ratio}");
    }

    #[test]
    fn degenerate_ring_adds_nothing() {
        let space = ChunkSpace::new(0.9, 0.15);
        let mut mesh = MeshData::default();
        add_area(
            &mut mesh,
            &space,
            &Polygon::simple(vec![LonLat {
                lon: 8.6,
                lat: 51.5,
            }]),
            [0; 4],
        );
        assert!(mesh.is_empty() && mesh.vertices.is_empty());
    }
}
