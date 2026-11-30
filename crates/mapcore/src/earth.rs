//! Spherical Earth model and local tangent frames.

use glam::DVec3;
use std::f64::consts::{PI, TAU};

/// Mean Earth radius in metres.
pub const RADIUS_M: f64 = 6_371_000.0;

/// Latitude limit for the camera; keeps the poles' degenerate geometry out of reach.
pub const MAX_LATITUDE: f64 = 85.0 * PI / 180.0;

/// East/north/up unit vectors in ECEF axes at a point on the surface.
#[derive(Clone, Copy, Debug)]
pub struct LocalFrame {
    pub east: DVec3,
    pub north: DVec3,
    pub up: DVec3,
}

impl LocalFrame {
    /// Frame at `lat`/`lon` (radians). Z is the polar axis.
    #[must_use]
    pub fn at(lat: f64, lon: f64) -> Self {
        let (sin_lat, cos_lat) = lat.sin_cos();
        let (sin_lon, cos_lon) = lon.sin_cos();
        Self {
            east: DVec3::new(-sin_lon, cos_lon, 0.0),
            north: DVec3::new(-sin_lat * cos_lon, -sin_lat * sin_lon, cos_lat),
            up: DVec3::new(cos_lat * cos_lon, cos_lat * sin_lon, sin_lat),
        }
    }
}

/// ECEF position (metres) of `lat`/`lon` (radians) at `height_m` above the sphere.
#[must_use]
pub fn ecef(lat: f64, lon: f64, height_m: f64) -> DVec3 {
    LocalFrame::at(lat, lon).up * (RADIUS_M + height_m)
}

/// Wraps a longitude into `[-PI, PI)`.
#[must_use]
pub fn wrap_longitude(lon: f64) -> f64 {
    (lon + PI).rem_euclid(TAU) - PI
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_is_orthonormal_and_right_handed() {
        let f = LocalFrame::at(0.7, -1.2);
        assert!((f.east.length() - 1.0).abs() < 1e-12);
        assert!((f.north.length() - 1.0).abs() < 1e-12);
        assert!((f.up.length() - 1.0).abs() < 1e-12);
        assert!(f.east.dot(f.north).abs() < 1e-12);
        assert!((f.east.cross(f.north) - f.up).length() < 1e-12);
    }

    #[test]
    fn ecef_has_the_right_length_and_axes() {
        assert!((ecef(0.3, 1.1, 0.0).length() - RADIUS_M).abs() < 1e-6);
        assert!((ecef(0.3, 1.1, 50.0).length() - RADIUS_M - 50.0).abs() < 1e-6);
        assert!((ecef(0.0, 0.0, 0.0) - DVec3::new(RADIUS_M, 0.0, 0.0)).length() < 1e-6);
        assert!((ecef(PI / 2.0, 0.0, 0.0).z - RADIUS_M).abs() < 1e-6);
    }

    #[test]
    fn longitude_wraps() {
        assert!((wrap_longitude(PI + 0.1) - (-PI + 0.1)).abs() < 1e-12);
        assert!((wrap_longitude(0.3) - 0.3).abs() < 1e-12);
    }
}
