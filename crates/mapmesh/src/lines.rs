//! Polylines (roads, rivers) as indexed line lists.

use mapdata::LonLat;

use crate::space::ChunkSpace;
use crate::vertex::{MeshData, Paint};

/// Adds a polyline at ground level.
pub fn add_polyline(mesh: &mut MeshData, space: &ChunkSpace, points: &[LonLat], paint: Paint) {
    if points.len() < 2 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    for &p in points {
        mesh.push_vertex(space.vertex(p, 0.0, paint));
    }
    for i in 0..points.len() as u32 - 1 {
        mesh.indices.extend([base + i, base + i + 1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n_points_make_n_minus_one_segments() {
        let space = ChunkSpace::new(0.9, 0.15);
        let pts: Vec<_> = (0..5)
            .map(|i| LonLat {
                lon: 8.6 + f64::from(i) * 1e-3,
                lat: 51.5,
            })
            .collect();
        let mut mesh = MeshData::default();
        add_polyline(&mut mesh, &space, &pts, [9; 4]);
        assert_eq!(mesh.vertices.len(), 5);
        assert_eq!(mesh.indices, vec![0, 1, 1, 2, 2, 3, 3, 4]);
    }

    #[test]
    fn single_point_adds_nothing() {
        let space = ChunkSpace::new(0.9, 0.15);
        let mut mesh = MeshData::default();
        add_polyline(
            &mut mesh,
            &space,
            &[LonLat {
                lon: 8.6,
                lat: 51.5,
            }],
            [0; 4],
        );
        assert_eq!(mesh.vertices, []);
    }
}
