//! Web Mercator, the flat map projection of OpenStreetMap, Google Maps and most web maps.
//!
//! Conformal (local shapes and angles are right, so streets meet at true angles and buildings look
//! like themselves) at the price of growing area towards the poles; the map is cut at about
//! 85.05 degrees so that it is a square. All coordinates are metres on a sphere of [`RADIUS_M`],
//! x to the east and y to the north: `x = R * lon`, `y = R * ln(tan(pi/4 + lat/2))`.
//!
//! The GPU cannot evaluate the inverse precisely enough near the ground, so
//! [`MapLinearization`] provides a Taylor model of it around the camera that
//! the shader uses for small offsets (see `sphere.wgsl`).

use std::f64::consts::{FRAC_PI_4, PI};

use glam::DVec2;

use crate::earth::RADIUS_M;

/// Finite-difference step for [`linearize`], in metres.
const DERIVATIVE_STEP_M: f64 = 1_000.0;
/// Rounding tolerance for points exactly on the outline, in metres.
const OUTLINE_EPSILON_M: f64 = 1e-3;

/// The latitude at which the map is a square: `atan(sinh(pi))`, about 85.0511 degrees.
#[must_use]
pub fn max_latitude() -> f64 {
    PI.sinh().atan()
}

/// Projects `lat`/`lon` (radians) to map metres. Latitudes beyond [`max_latitude`] are projected
/// as if they were on it.
#[must_use]
pub fn forward(lat: f64, lon: f64) -> DVec2 {
    let lat = lat.clamp(-max_latitude(), max_latitude());
    DVec2::new(
        RADIUS_M * lon,
        RADIUS_M * (FRAC_PI_4 + lat / 2.0).tan().ln(),
    )
}

/// Inverse projection to `(lat, lon)` in radians. Points beyond the map outline are not
/// rejected; check with [`contains`].
#[must_use]
pub fn inverse(p: DVec2) -> (f64, f64) {
    ((p.y / RADIUS_M).sinh().atan(), p.x / RADIUS_M)
}

/// Whether `p` lies inside the map (a square of side `2 * pi * R`).
#[must_use]
pub fn contains(p: DVec2) -> bool {
    let limit = max_y() + OUTLINE_EPSILON_M;
    p.x.abs() <= limit && p.y.abs() <= limit
}

/// Northing of the northern edge (and, as a square, half the map width).
#[must_use]
pub fn max_y() -> f64 {
    RADIUS_M * PI
}

/// Clamps `p` into the map, not going poleward of `max_lat`.
#[must_use]
pub fn clamp_to_extent(p: DVec2, max_lat: f64) -> DVec2 {
    let y_limit = forward(max_lat, 0.0).y;
    DVec2::new(p.x.clamp(-max_y(), max_y()), p.y.clamp(-y_limit, y_limit))
}

/// Second-order Taylor model of [`inverse`] around a map point.
///
/// Maps a small offset `o` (metres, x east / y north) to `(dlat, dlon)` in
/// radians, without the cancellation a `f32` absolute inverse would suffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapLinearization {
    /// `[dlat/dx, dlat/dy, dlon/dx, dlon/dy]`.
    pub first: [f64; 3 + 1],
    /// `[d2lat/dx2, d2lat/dxdy, d2lat/dy2]`.
    pub lat_second: [f64; 3],
    /// `[d2lon/dx2, d2lon/dxdy, d2lon/dy2]`.
    pub lon_second: [f64; 3],
}

impl MapLinearization {
    /// Evaluates the model: `(dlat, dlon)` in radians for offset `o` in metres.
    #[must_use]
    pub fn apply(&self, o: DVec2) -> (f64, f64) {
        let quad =
            |s: &[f64; 3]| 0.5 * (s[0] * o.x * o.x + 2.0 * s[1] * o.x * o.y + s[2] * o.y * o.y);
        (
            self.first[0] * o.x + self.first[1] * o.y + quad(&self.lat_second),
            self.first[2] * o.x + self.first[3] * o.y + quad(&self.lon_second),
        )
    }
}

/// Builds the Taylor model of [`inverse`] around `center` by finite differences.
#[must_use]
pub fn linearize(center: DVec2) -> MapLinearization {
    let h = DERIVATIVE_STEP_M;
    let (lat0, lon0) = inverse(center);
    let at = |dx: f64, dy: f64| inverse(center + DVec2::new(dx * h, dy * h));
    let (xp, xm, yp, ym) = (at(1.0, 0.0), at(-1.0, 0.0), at(0.0, 1.0), at(0.0, -1.0));
    let (pp, pm, mp, mm) = (at(1.0, 1.0), at(1.0, -1.0), at(-1.0, 1.0), at(-1.0, -1.0));

    let first = [
        (xp.0 - xm.0) / (2.0 * h),
        (yp.0 - ym.0) / (2.0 * h),
        (xp.1 - xm.1) / (2.0 * h),
        (yp.1 - ym.1) / (2.0 * h),
    ];
    let second =
        |c0: f64, xp: f64, xm: f64, yp: f64, ym: f64, pp: f64, pm: f64, mp: f64, mm: f64| {
            [
                (xp - 2.0 * c0 + xm) / (h * h),
                (pp - pm - mp + mm) / (4.0 * h * h),
                (yp - 2.0 * c0 + ym) / (h * h),
            ]
        };
    MapLinearization {
        first,
        lat_second: second(lat0, xp.0, xm.0, yp.0, ym.0, pp.0, pm.0, mp.0, mm.0),
        lon_second: second(lon0, xp.1, xm.1, yp.1, ym.1, pp.1, pm.1, mp.1, mm.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::earth::MAX_LATITUDE;

    fn deg(d: f64) -> f64 {
        d.to_radians()
    }

    #[test]
    fn origin_maps_to_origin() {
        assert!(forward(0.0, 0.0).length() < 1e-9);
    }

    #[test]
    fn matches_the_web_mercator_reference_values() {
        // EPSG:3857 (radius 6_378_137 m): lon 180 -> x = 20_037_508.34, lat 45 -> y = 5_621_521.49.
        // This module uses another radius, so compare after rescaling.
        let rescale = 6_378_137.0 / RADIUS_M;
        let edge = forward(0.0, PI).x * rescale;
        assert!((edge - 20_037_508.34).abs() < 0.01, "{edge}");
        let y = forward(deg(45.0), 0.0).y * rescale;
        assert!((y - 5_621_521.49).abs() < 0.01, "{y}");
    }

    #[test]
    fn the_map_is_a_square_cut_at_85_degrees() {
        assert!((max_latitude().to_degrees() - 85.0511).abs() < 1e-3);
        assert!((forward(max_latitude(), PI).y - max_y()).abs() < 1e-6);
        assert!((forward(max_latitude(), PI).x - max_y()).abs() < 1e-6);
        // Beyond the cut-off the point is held on the edge instead of running to infinity.
        assert!((forward(deg(90.0), 0.0).y - max_y()).abs() < 1e-6);
    }

    #[test]
    fn round_trip_over_the_whole_map() {
        for lat_deg in (-85..=85).step_by(5) {
            for lon_deg in (-180..=180).step_by(30) {
                let (lat, lon) = inverse(forward(deg(f64::from(lat_deg)), deg(f64::from(lon_deg))));
                assert!(
                    (lat - deg(f64::from(lat_deg))).abs() < 1e-9,
                    "lat {lat_deg}"
                );
                assert!(
                    (lon - deg(f64::from(lon_deg))).abs() < 1e-9,
                    "lon {lon_deg}"
                );
            }
        }
    }

    #[test]
    fn projection_is_conformal_with_scale_one_over_cos_lat() {
        // Equal stretch in both directions (angles are kept) and equal to sec(lat).
        let h = 1e-6;
        for lat_deg in [-80.0, -45.0, 0.0, 35.0, 53.0, 80.0] {
            let (lat, lon) = (deg(lat_deg), deg(40.0));
            let d_lat = (forward(lat + h, lon) - forward(lat - h, lon)) / (2.0 * h);
            let d_lon = (forward(lat, lon + h) - forward(lat, lon - h)) / (2.0 * h);
            let north = d_lat.length() / RADIUS_M;
            let east = d_lon.length() / (RADIUS_M * lat.cos());
            let expected = 1.0 / lat.cos();
            assert!((north / expected - 1.0).abs() < 1e-5, "lat {lat_deg} north");
            assert!((east / expected - 1.0).abs() < 1e-5, "lat {lat_deg} east");
            assert!(d_lat.dot(d_lon).abs() < 1e-3 * d_lat.length() * d_lon.length());
        }
    }

    #[test]
    fn outline() {
        assert!(contains(DVec2::ZERO));
        assert!(contains(DVec2::new(max_y(), -max_y())));
        assert!(!contains(DVec2::new(max_y() * 1.01, 0.0)));
        assert!(!contains(DVec2::new(0.0, max_y() * 1.01)));
    }

    #[test]
    fn clamping_stays_inside_the_map() {
        let p = clamp_to_extent(DVec2::new(1e9, 1e9), MAX_LATITUDE);
        assert!(contains(p));
        assert!(inverse(p).0 <= MAX_LATITUDE + 1e-9);
        let q = clamp_to_extent(DVec2::new(-1e9, -1e9), MAX_LATITUDE);
        assert!(contains(q));
    }

    /// Worst-case position error of the model, in metres, for an offset `o` at `lat_deg`.
    fn model_error_m(lat_deg: f64, o: DVec2) -> f64 {
        let center = forward(deg(lat_deg), deg(8.8));
        let (lat0, lon0) = inverse(center);
        let (lat, lon) = inverse(center + o);
        let (dlat, dlon) = linearize(center).apply(o);
        let err_lat = (dlat - (lat - lat0)).abs() * RADIUS_M;
        let err_lon = (dlon - (lon - lon0)).abs() * RADIUS_M * lat.cos();
        err_lat.max(err_lon)
    }

    #[test]
    fn linear_model_is_millimetre_accurate_within_a_kilometre() {
        // This is the zone where the grid is pixel-sized (< 1 m) and must not jitter.
        for lat_deg in [0.0, 30.0, 53.0, 70.0, 80.0] {
            for o in [
                DVec2::new(1_000.0, 0.0),
                DVec2::new(0.0, -1_000.0),
                DVec2::new(700.0, 700.0),
                DVec2::new(-3.0, 2.0),
            ] {
                let err = model_error_m(lat_deg, o);
                assert!(err < 0.005, "lat {lat_deg} o {o}: {err} m");
            }
        }
    }

    #[test]
    fn linear_model_stays_sub_metre_up_to_ten_kilometres() {
        // Beyond this the shader switches to the absolute inverse (pixels are > 10 m there).
        for lat_deg in [0.0, 30.0, 53.0, 70.0] {
            for o in [
                DVec2::new(10_000.0, 0.0),
                DVec2::new(0.0, -10_000.0),
                DVec2::new(7_000.0, 7_000.0),
            ] {
                let err = model_error_m(lat_deg, o);
                assert!(err < 0.5, "lat {lat_deg} o {o}: {err} m");
            }
        }
    }
}
