//! Buildings as extruded footprints: a roof plus one quad per wall.

use glam::DVec2;
use mapdata::{LonLat, Polygon};

use crate::polygon::{Rings, triangulate};
use crate::space::ChunkSpace;
use crate::style::{Role, paint, plain};
use crate::vertex::MeshData;

/// Direction the wall shading treats as "light", in the local map plane.
const LIGHT: DVec2 = DVec2::new(-0.6, 0.8);
const WALL_DARKEST: f64 = 0.55;
const WALL_BRIGHTEST: f64 = 1.15;

/// Brightness factor of the wall between plane points `a` and `b`.
fn wall_shade(a: DVec2, b: DVec2) -> f64 {
    let edge = (b - a).normalize_or_zero();
    let facing = DVec2::new(edge.y, -edge.x).dot(LIGHT).abs();
    WALL_DARKEST + (WALL_BRIGHTEST - WALL_DARKEST) * facing
}

/// Adds the walls along one closed `ring`.
fn add_walls(mesh: &mut MeshData, space: &ChunkSpace, ring: &[LonLat], height_m: f64) {
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let shade = wall_shade(space.plane_point(a), space.plane_point(b));
        let wall = paint(Role::Wall, shade);
        let a_bottom = mesh.push_vertex(space.vertex(a, 0.0, wall));
        let b_bottom = mesh.push_vertex(space.vertex(b, 0.0, wall));
        let b_top = mesh.push_vertex(space.vertex(b, height_m, wall));
        let a_top = mesh.push_vertex(space.vertex(a, height_m, wall));
        mesh.indices
            .extend([a_bottom, b_bottom, b_top, a_bottom, b_top, a_top]);
    }
}

/// Adds a building of `height_m` over `footprint`: a roof (with courtyard
/// holes cut out) and walls along the outer ring and every hole ring.
pub fn add_building(mesh: &mut MeshData, space: &ChunkSpace, footprint: &Polygon, height_m: f64) {
    let rings = Rings::of(footprint);
    let plane: Vec<DVec2> = rings.points.iter().map(|&p| space.plane_point(p)).collect();
    let roof = triangulate(&plane, &rings.hole_starts);
    if roof.is_empty() {
        return;
    }

    let roof_base = mesh.vertices.len() as u32;
    for &p in &rings.points {
        mesh.push_vertex(space.vertex(p, height_m, plain(Role::Roof)));
    }
    mesh.indices.extend(roof.into_iter().map(|i| roof_base + i));

    add_walls(mesh, space, &footprint.outer, height_m);
    for hole in &footprint.holes {
        add_walls(mesh, space, hole, height_m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ground::tests::{square, square_with_hole};

    #[test]
    fn box_has_a_roof_and_four_walls() {
        let space = ChunkSpace::new(0.9, 0.15);
        let mut mesh = MeshData::default();
        add_building(&mut mesh, &space, &square(8.6, 51.5, 0.0002), 12.0);
        assert_eq!(mesh.vertices.len(), 4 + 4 * 4);
        assert_eq!(mesh.indices.len(), 6 + 4 * 6);
        assert!(
            mesh.indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len())
        );
    }

    #[test]
    fn courtyard_gets_walls_and_a_cut_out_roof() {
        let space = ChunkSpace::new(0.9, 0.15);
        let mut mesh = MeshData::default();
        add_building(
            &mut mesh,
            &space,
            &square_with_hole(8.6, 51.5, 0.0002),
            12.0,
        );
        assert_eq!(
            mesh.vertices.len(),
            8 + 4 * 4 + 4 * 4,
            "roof + 2 wall rings"
        );
        let roof_triangles = mesh.indices.len() / 3 - 8 * 2;
        assert!(roof_triangles >= 8, "a ring-shaped roof needs 8+ triangles");
        assert!(
            mesh.indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len())
        );
    }

    #[test]
    fn roof_is_higher_than_the_walls_base() {
        let space = ChunkSpace::new(51.5_f64.to_radians(), 8.6_f64.to_radians());
        let mut mesh = MeshData::default();
        add_building(&mut mesh, &space, &square(8.6, 51.5, 0.0002), 30.0);
        let len = |v: &crate::Vertex| {
            f64::from(v.position[0])
                .hypot(f64::from(v.position[1]))
                .hypot(f64::from(v.position[2]))
        };
        let roof = len(&mesh.vertices[0]);
        let base = len(&mesh.vertices[4]);
        assert!((roof - base - 30.0).abs() < 0.05, "{roof} {base}");
    }

    #[test]
    fn wall_shade_stays_in_range() {
        for angle in 0..16 {
            let a = f64::from(angle) * std::f64::consts::TAU / 16.0;
            let s = wall_shade(DVec2::ZERO, DVec2::new(a.cos(), a.sin()));
            assert!((WALL_DARKEST..=WALL_BRIGHTEST).contains(&s), "{s}");
        }
    }

    #[test]
    fn degenerate_footprint_adds_nothing() {
        let space = ChunkSpace::new(0.9, 0.15);
        let mut mesh = MeshData::default();
        add_building(
            &mut mesh,
            &space,
            &Polygon::simple(vec![
                LonLat {
                    lon: 8.6,
                    lat: 51.5,
                };
                2
            ]),
            5.0,
        );
        assert_eq!(mesh.vertices, []);
    }
}
