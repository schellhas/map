//! CPU visibility test for chunks and tiles. Pure, so it is unit-tested without a GPU.

use glam::{DVec2, DVec3};
use mapcore::camera::CameraView;
use mapcore::earth::{RADIUS_M, ecef};
use mapcore::projection;
use maptiles::TileId;

/// Chunks that would cover fewer pixels than this (radius) are skipped.
const MIN_SCREEN_RADIUS_PX: f64 = 1.5;

/// Bounding sphere of a chunk in both coordinate systems.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub center_ecef: DVec3,
    pub center_plane: DVec2,
    pub radius_m: f64,
}

impl Bounds {
    /// Nominal bounds of a tile's cell: centred on the cell centre (height 0),
    /// reaching the farthest corner on the globe or on the flat map.
    #[must_use]
    pub fn of_tile(id: TileId) -> Bounds {
        let cell = id.bounds();
        let at = |lon: f64, lat: f64| (lat.to_radians(), lon.to_radians());
        let center = cell.center();
        let (lat, lon) = at(center.lon, center.lat);
        let center_ecef = ecef(lat, lon, 0.0);
        let center_plane = projection::forward(lat, lon);
        let radius_m = [
            (cell.min_lon, cell.min_lat),
            (cell.max_lon, cell.min_lat),
            (cell.min_lon, cell.max_lat),
            (cell.max_lon, cell.max_lat),
        ]
        .into_iter()
        .map(|(lon, lat)| {
            let (lat, lon) = at(lon, lat);
            (ecef(lat, lon, 0.0) - center_ecef)
                .length()
                .max((projection::forward(lat, lon) - center_plane).length())
        })
        .fold(0.0, f64::max);
        Bounds {
            center_ecef,
            center_plane,
            radius_m,
        }
    }
}

#[must_use]
pub fn is_visible(bounds: &Bounds, view: &CameraView) -> bool {
    if view.map_mode {
        visible_on_map(bounds, view)
    } else {
        visible_on_globe(bounds, view)
    }
}

fn visible_on_map(b: &Bounds, v: &CameraView) -> bool {
    let rel = b.center_plane - v.map_center;
    let half_extent = v.viewport * 0.5 * v.meters_per_pixel;
    b.radius_m / v.meters_per_pixel >= MIN_SCREEN_RADIUS_PX
        && rel.x.abs() <= half_extent.x + b.radius_m
        && rel.y.abs() <= half_extent.y + b.radius_m
}

fn visible_on_globe(b: &Bounds, v: &CameraView) -> bool {
    let rel = b.center_ecef + v.earth_center; // relative to the camera
    let distance = rel.length();
    if distance <= b.radius_m {
        return true; // the camera is inside the chunk
    }

    let screen_radius_px = b.radius_m / distance * (v.viewport.y * 0.5 / v.tan_half_fov);
    if screen_radius_px < MIN_SCREEN_RADIUS_PX {
        return false;
    }

    // Beyond the horizon?
    let camera_pos = -v.earth_center;
    let angle = b
        .center_ecef
        .normalize()
        .dot(camera_pos.normalize())
        .clamp(-1.0, 1.0)
        .acos();
    let horizon = (RADIUS_M / camera_pos.length()).clamp(-1.0, 1.0).acos();
    if angle > horizon + b.radius_m / RADIUS_M {
        return false;
    }

    // Outside one of the four side planes of the view frustum?
    let view_pos = DVec3::new(rel.dot(v.right), rel.dot(v.up), rel.dot(v.forward));
    [
        (view_pos.x, v.tan_half_fov * v.aspect),
        (view_pos.y, v.tan_half_fov),
    ]
    .into_iter()
    .all(|(lateral, tan)| {
        (lateral.abs() - view_pos.z * tan) / (1.0 + tan * tan).sqrt() <= b.radius_m
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapcore::camera::Camera;
    use mapcore::earth::ecef;
    use mapcore::projection;

    const VIEWPORT: DVec2 = DVec2::new(1600.0, 900.0);
    const LAT: f64 = 0.926;
    const LON: f64 = 0.154;

    fn bounds_at(lat: f64, lon: f64, radius_m: f64) -> Bounds {
        Bounds {
            center_ecef: ecef(lat, lon, 0.0),
            center_plane: projection::forward(lat, lon),
            radius_m,
        }
    }

    fn globe_view(altitude: f64) -> CameraView {
        let mut cam = Camera::default();
        cam.look_at(LAT, LON, altitude);
        cam.view(VIEWPORT)
    }

    fn map_view(altitude: f64) -> CameraView {
        let mut cam = Camera::default();
        cam.look_at(LAT, LON, altitude);
        cam.toggle_map_mode();
        cam.view(VIEWPORT)
    }

    #[test]
    fn tile_bounds_enclose_the_cell_in_both_projections() {
        let id = TileId::at(
            6,
            mapdata::feature::LonLat {
                lon: 8.8,
                lat: 53.07,
            },
        );
        let b = Bounds::of_tile(id);
        let cell = id.bounds();
        let (lat, lon) = (
            cell.center().lat.to_radians(),
            cell.center().lon.to_radians(),
        );
        assert!((b.center_ecef - ecef(lat, lon, 0.0)).length() < 1e-6);
        assert!((b.center_plane - projection::forward(lat, lon)).length() < 1e-6);
        let corner = ecef(cell.max_lat.to_radians(), cell.max_lon.to_radians(), 0.0);
        assert!((corner - b.center_ecef).length() <= b.radius_m + 1e-6);
        // Level 6 cells are ~2.8 degrees: a radius of a couple of hundred km on the globe, and
        // 1 / cos(53 degrees) = 1.66 times that on the Mercator map.
        assert!(
            (100_000.0..400_000.0).contains(&b.radius_m),
            "{}",
            b.radius_m
        );
    }

    #[test]
    fn root_tile_bounds_reach_the_poles() {
        let b = Bounds::of_tile(TileId::roots()[0]);
        assert!(b.radius_m > RADIUS_M, "{}", b.radius_m);
    }

    #[test]
    fn chunk_below_the_camera_is_visible() {
        assert!(is_visible(
            &bounds_at(LAT, LON, 1_000.0),
            &globe_view(40_000.0)
        ));
    }

    #[test]
    fn camera_inside_a_chunk_always_sees_it() {
        assert!(is_visible(&bounds_at(LAT, LON, 1_000.0), &globe_view(2.0)));
    }

    #[test]
    fn chunk_on_the_far_side_of_the_planet_is_hidden() {
        assert!(!is_visible(
            &bounds_at(-LAT, LON + std::f64::consts::PI, 1_000.0),
            &globe_view(40_000.0)
        ));
    }

    #[test]
    fn chunk_far_to_the_side_is_outside_the_frustum() {
        // ~160 km away at 5 km altitude: over the horizon is not the reason, the view cone is.
        assert!(!is_visible(
            &bounds_at(LAT + 0.025, LON, 500.0),
            &globe_view(5_000.0)
        ));
    }

    #[test]
    fn tiny_chunk_seen_from_orbit_is_skipped() {
        assert!(!is_visible(
            &bounds_at(LAT, LON, 1_500.0),
            &globe_view(18_000_000.0)
        ));
    }

    #[test]
    fn map_culls_by_screen_extent_and_size() {
        let view = map_view(40_000.0);
        assert!(is_visible(&bounds_at(LAT, LON, 1_000.0), &view));
        assert!(!is_visible(&bounds_at(LAT + 0.3, LON, 1_000.0), &view));
        assert!(!is_visible(
            &bounds_at(LAT, LON, 1.0),
            &map_view(18_000_000.0)
        ));
    }
}
