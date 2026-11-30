//! Coordinate conversion into a chunk's local space.

use glam::{DVec2, DVec3};
use mapcore::earth::ecef;
use mapcore::projection;
use mapdata::LonLat;

use crate::vertex::{Paint, Vertex};

/// The local frame of one chunk: all vertices are stored relative to its centre.
#[derive(Clone, Copy, Debug)]
pub struct ChunkSpace {
    pub center_lat: f64,
    pub center_lon: f64,
    pub center_ecef: DVec3,
    pub center_plane: DVec2,
}

impl ChunkSpace {
    /// Frame centred on `lat`/`lon` (radians).
    #[must_use]
    pub fn new(center_lat: f64, center_lon: f64) -> Self {
        Self {
            center_lat,
            center_lon,
            center_ecef: ecef(center_lat, center_lon, 0.0),
            center_plane: projection::forward(center_lat, center_lon),
        }
    }

    /// Builds a vertex at `p` raised `height_m` above the ground (globe only; the
    /// flat map ignores height).
    #[must_use]
    pub fn vertex(&self, p: LonLat, height_m: f64, paint: Paint) -> Vertex {
        let (lat, lon) = (p.lat.to_radians(), p.lon.to_radians());
        let position = ecef(lat, lon, height_m) - self.center_ecef;
        let map = self.plane_point(p);
        Vertex {
            position: [position.x as f32, position.y as f32, position.z as f32],
            map_position: [map.x as f32, map.y as f32],
            height_m: height_m as f32,
            paint,
        }
    }

    /// Position on the flat map relative to the chunk centre, in metres. Also
    /// the plane used for triangulation.
    #[must_use]
    pub fn plane_point(&self, p: LonLat) -> DVec2 {
        projection::forward(p.lat.to_radians(), p.lon.to_radians()) - self.center_plane
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapcore::earth::RADIUS_M;

    fn space() -> ChunkSpace {
        ChunkSpace::new(53.07_f64.to_radians(), 8.8_f64.to_radians())
    }

    #[test]
    fn center_maps_to_the_local_origin() {
        let s = space();
        let v = s.vertex(
            LonLat {
                lon: 8.8,
                lat: 53.07,
            },
            0.0,
            [1, 2, 3, 4],
        );
        assert!(
            v.position.iter().all(|c| c.abs() < 1e-2),
            "{:?}",
            v.position
        );
        assert!(
            v.map_position.iter().all(|c| c.abs() < 1e-2),
            "{:?}",
            v.map_position
        );
        assert_eq!(v.paint, [1, 2, 3, 4]);
    }

    #[test]
    fn height_moves_the_vertex_radially_outward() {
        let s = space();
        let p = LonLat {
            lon: 8.8,
            lat: 53.07,
        };
        let ground = s.vertex(p, 0.0, [0; 4]);
        let roof = s.vertex(p, 30.0, [0; 4]);
        let d = [0, 1, 2].map(|i| f64::from(roof.position[i] - ground.position[i]));
        assert!(((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - 30.0).abs() < 1e-3);
        assert_eq!(roof.map_position, ground.map_position);
    }

    #[test]
    fn one_kilometre_east_is_a_kilometre_on_the_globe_and_stretched_on_the_map() {
        let s = space();
        let dlon = (1000.0 / (RADIUS_M * 53.07_f64.to_radians().cos())).to_degrees();
        let v = s.vertex(
            LonLat {
                lon: 8.8 + dlon,
                lat: 53.07,
            },
            0.0,
            [0; 4],
        );
        let globe = f64::from(v.position[0])
            .hypot(f64::from(v.position[1]))
            .hypot(f64::from(v.position[2]));
        assert!((globe - 1000.0).abs() < 1.0, "{globe}");
        // Mercator stretches every distance by 1 / cos(latitude): about 66 % at 53 degrees.
        let flat = f64::from(v.map_position[0]).hypot(f64::from(v.map_position[1]));
        let stretch = 1.0 / 53.07_f64.to_radians().cos();
        assert!((flat / 1000.0 / stretch - 1.0).abs() < 0.01, "{flat}");
    }
}
