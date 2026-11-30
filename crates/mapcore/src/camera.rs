//! Orbit/free camera above a spherical Earth.
//!
//! The camera lives in geodetic terms (lat, lon, altitude). [`Camera::view`]
//! converts it into camera-relative `f64` vectors so the renderer can drop to
//! `f32` without losing precision, even 2 m above the ground.

use std::f64::consts::PI;

use glam::{DVec2, DVec3};

use crate::earth::{LocalFrame, MAX_LATITUDE, RADIUS_M, wrap_longitude};
use crate::graticule;
use crate::projection::{self, MapLinearization};

/// Vertical field of view.
pub const FOV_Y: f64 = 60.0 * PI / 180.0;
/// Closest the camera may get to the ground, in metres.
pub const MIN_ALTITUDE_M: f64 = 2.0;
/// Farthest the camera may get from the ground, in metres.
pub const MAX_ALTITUDE_M: f64 = 40_000_000.0;
/// Maximum tilt away from straight-down, in radians.
pub const MAX_TILT: f64 = 1.45;

const START_LAT: f64 = 0.9;
const START_LON: f64 = 0.15;
const START_ALTITUDE_M: f64 = 18_000_000.0;

/// Near plane as a fraction of the altitude (nothing is closer than the ground).
const NEAR_FRACTION: f64 = 0.1;
/// Smallest near plane, in metres.
const MIN_NEAR_M: f64 = 0.05;

/// Altitude change per scroll step (exponential, so zoom feels uniform).
const ZOOM_PER_STEP: f64 = 0.18;
/// Radians of rotation per dragged pixel.
const ROTATE_PER_PX: f64 = 0.005;
/// Caps ground metres per pixel while panning, so far-out drags stay controllable.
const MAX_PAN_M_PER_PX: f64 = RADIUS_M * 0.002;

/// Camera-relative description of the current view; the renderer's only input.
#[derive(Clone, Copy, Debug)]
pub struct CameraView {
    pub right: DVec3,
    pub up: DVec3,
    pub forward: DVec3,
    /// Earth centre relative to the camera.
    pub earth_center: DVec3,
    /// Surface point below the camera, relative to the camera.
    pub nadir: DVec3,
    /// Local tangent frame at the nadir.
    pub frame: LocalFrame,
    pub altitude: f64,
    /// `|earth_center|^2 - R^2`, computed here in `f64` to dodge cancellation.
    pub ground_q: f64,
    pub tan_half_fov: f64,
    pub aspect: f64,
    /// Near plane distance for the reversed-Z, infinite-far projection.
    pub near: f64,
    /// `true`: flat Web Mercator map; `false`: globe.
    pub map_mode: bool,
    pub lat: f64,
    pub lon: f64,
    /// Camera position in map metres (Web Mercator).
    pub map_center: DVec2,
    /// Taylor model of the inverse projection around `map_center`.
    pub map_linearization: MapLinearization,
    /// Ground metres per pixel at screen centre (used by the flat map).
    pub meters_per_pixel: f64,
    pub viewport: DVec2,
    /// Camera latitude relative to the nearest grid line, in cells, per grid level.
    pub grid_lat_phase: [f64; graticule::LEVELS],
    /// Camera longitude relative to the nearest grid line, in cells, per grid level.
    pub grid_lon_phase: [f64; graticule::LEVELS],
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    lat: f64,
    lon: f64,
    altitude: f64,
    heading: f64,
    tilt: f64,
    map_mode: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            lat: START_LAT,
            lon: START_LON,
            altitude: START_ALTITUDE_M,
            heading: 0.0,
            tilt: 0.0,
            map_mode: false,
        }
    }
}

impl Camera {
    #[must_use]
    pub fn altitude(&self) -> f64 {
        self.altitude
    }

    #[must_use]
    pub fn lat_lon(&self) -> (f64, f64) {
        (self.lat, self.lon)
    }

    #[must_use]
    pub fn is_map_mode(&self) -> bool {
        self.map_mode
    }

    /// Jumps to `lat`/`lon` (radians) at `altitude_m`, looking straight down, north up.
    pub fn look_at(&mut self, lat: f64, lon: f64, altitude_m: f64) {
        self.lat = lat.clamp(-MAX_LATITUDE, MAX_LATITUDE);
        self.lon = wrap_longitude(lon);
        self.altitude = altitude_m.clamp(MIN_ALTITUDE_M, MAX_ALTITUDE_M);
        self.reset_orientation();
    }

    /// Selects globe (`false`) or flat map (`true`) explicitly.
    pub fn set_map_mode(&mut self, map_mode: bool) {
        self.map_mode = map_mode;
    }

    /// Sets heading (clockwise from north) and tilt (from straight down), in radians.
    pub fn set_orientation(&mut self, heading: f64, tilt: f64) {
        self.heading = heading;
        self.tilt = tilt.clamp(0.0, MAX_TILT);
    }

    /// Switches between globe and flat map instantly.
    pub fn toggle_map_mode(&mut self) {
        self.map_mode = !self.map_mode;
    }

    /// Looks straight down with north up again.
    pub fn reset_orientation(&mut self) {
        self.heading = 0.0;
        self.tilt = 0.0;
    }

    /// Zoom by scroll steps; positive zooms in.
    pub fn zoom(&mut self, steps: f64) {
        self.altitude =
            (self.altitude * (-steps * ZOOM_PER_STEP).exp()).clamp(MIN_ALTITUDE_M, MAX_ALTITUDE_M);
    }

    /// Drag the ground by `drag_px` (mouse delta in pixels).
    pub fn pan(&mut self, drag_px: DVec2, viewport_height_px: f64) {
        if self.map_mode {
            self.pan_map(drag_px, viewport_height_px);
        } else {
            self.pan_globe(drag_px, viewport_height_px);
        }
    }

    /// The map is panned in the projection plane, so scale never changes.
    fn pan_map(&mut self, drag_px: DVec2, viewport_height_px: f64) {
        let metres_per_px = self.meters_per_pixel(viewport_height_px);
        let center = projection::forward(self.lat, self.lon);
        let target = center + DVec2::new(-drag_px.x, drag_px.y) * metres_per_px;
        let (lat, lon) = projection::inverse(projection::clamp_to_extent(target, MAX_LATITUDE));
        self.lat = lat;
        self.lon = lon;
    }

    fn pan_globe(&mut self, drag_px: DVec2, viewport_height_px: f64) {
        let ground_per_px = self
            .meters_per_pixel(viewport_height_px)
            .min(MAX_PAN_M_PER_PX);
        let screen_right = -drag_px.x * ground_per_px;
        let screen_up = drag_px.y * ground_per_px;
        let (sin_h, cos_h) = self.heading.sin_cos();
        let east = screen_up * sin_h + screen_right * cos_h;
        let north = screen_up * cos_h - screen_right * sin_h;
        self.lat = (self.lat + north / RADIUS_M).clamp(-MAX_LATITUDE, MAX_LATITUDE);
        self.lon = wrap_longitude(self.lon + east / (RADIUS_M * self.lat.cos().max(0.05)));
    }

    /// Rotate (horizontal drag) and tilt (vertical drag).
    pub fn rotate(&mut self, drag_px: DVec2) {
        self.heading += drag_px.x * ROTATE_PER_PX;
        self.tilt = (self.tilt + drag_px.y * ROTATE_PER_PX).clamp(0.0, MAX_TILT);
    }

    fn meters_per_pixel(&self, viewport_height_px: f64) -> f64 {
        2.0 * self.altitude * (FOV_Y * 0.5).tan() / viewport_height_px
    }

    /// Builds the camera-relative view for a viewport of `viewport` pixels.
    #[must_use]
    pub fn view(&self, viewport: DVec2) -> CameraView {
        let frame = LocalFrame::at(self.lat, self.lon);
        let heading_dir = frame.north * self.heading.cos() + frame.east * self.heading.sin();

        // The flat map always looks straight down.
        let tilt = if self.map_mode { 0.0 } else { self.tilt };
        let (sin_t, cos_t) = tilt.sin_cos();
        let forward = -frame.up * cos_t + heading_dir * sin_t;
        let up = heading_dir * cos_t + frame.up * sin_t;
        let right = forward.cross(up);

        let camera_pos = frame.up * (RADIUS_M + self.altitude);
        let map_center = projection::forward(self.lat, self.lon);
        CameraView {
            right,
            up,
            forward,
            earth_center: -camera_pos,
            nadir: -frame.up * self.altitude,
            frame,
            altitude: self.altitude,
            ground_q: self.altitude * (2.0 * RADIUS_M + self.altitude),
            tan_half_fov: (FOV_Y * 0.5).tan(),
            aspect: viewport.x / viewport.y,
            near: (self.altitude * NEAR_FRACTION).max(MIN_NEAR_M),
            map_mode: self.map_mode,
            lat: self.lat,
            lon: self.lon,
            map_center,
            map_linearization: projection::linearize(map_center),
            meters_per_pixel: self.meters_per_pixel(viewport.y),
            viewport,
            grid_lat_phase: graticule::phases(self.lat.to_degrees()),
            grid_lon_phase: graticule::phases(self.lon.to_degrees()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: DVec2 = DVec2::new(1600.0, 900.0);

    #[test]
    fn zoom_is_clamped_to_limits() {
        let mut cam = Camera::default();
        cam.zoom(1000.0);
        assert!((cam.altitude() - MIN_ALTITUDE_M).abs() < 1e-9);
        cam.zoom(-1000.0);
        assert!((cam.altitude() - MAX_ALTITUDE_M).abs() < 1e-9);
    }

    #[test]
    fn dragging_down_moves_north_at_zero_heading() {
        let mut cam = Camera::default();
        let before = cam.lat_lon().0;
        cam.pan(DVec2::new(0.0, 50.0), VIEWPORT.y);
        assert!(cam.lat_lon().0 > before);
    }

    #[test]
    fn pan_clamps_latitude_and_wraps_longitude() {
        let mut cam = Camera::default();
        for _ in 0..10_000 {
            cam.pan(DVec2::new(-500.0, 500.0), VIEWPORT.y);
        }
        let (lat, lon) = cam.lat_lon();
        assert!(lat <= MAX_LATITUDE);
        assert!((-PI..PI).contains(&lon));
    }

    #[test]
    fn map_pan_follows_the_cursor_and_keeps_the_scale() {
        let mut cam = Camera::default();
        cam.zoom(10.0);
        cam.toggle_map_mode();
        let scale = cam.view(VIEWPORT).meters_per_pixel;
        let before = cam.view(VIEWPORT).map_center;
        cam.pan(DVec2::new(100.0, -40.0), VIEWPORT.y);
        let moved = cam.view(VIEWPORT).map_center - before;
        // dragging right/up moves the camera left/down by exactly the dragged ground distance
        assert!((moved.x + 100.0 * scale).abs() < 1e-3 * scale, "{moved}");
        assert!((moved.y + 40.0 * scale).abs() < 1e-3 * scale, "{moved}");
        assert!((cam.view(VIEWPORT).meters_per_pixel - scale).abs() < 1e-9);
    }

    #[test]
    fn map_pan_there_and_back_returns_to_start() {
        let mut cam = Camera::default();
        cam.zoom(8.0);
        cam.toggle_map_mode();
        let start = cam.lat_lon();
        cam.pan(DVec2::new(250.0, 120.0), VIEWPORT.y);
        cam.pan(DVec2::new(-250.0, -120.0), VIEWPORT.y);
        let end = cam.lat_lon();
        assert!((start.0 - end.0).abs() < 1e-9 && (start.1 - end.1).abs() < 1e-9);
    }

    #[test]
    fn map_pan_stays_inside_the_map() {
        let mut cam = Camera::default();
        cam.toggle_map_mode();
        for _ in 0..2_000 {
            cam.pan(DVec2::new(-800.0, 800.0), VIEWPORT.y);
        }
        let v = cam.view(VIEWPORT);
        assert!(projection::contains(v.map_center));
        assert!(cam.lat_lon().0 <= MAX_LATITUDE + 1e-9);
    }

    #[test]
    fn look_at_moves_and_levels_the_camera() {
        let mut cam = Camera::default();
        cam.rotate(DVec2::new(50.0, 50.0));
        cam.look_at(0.93, 0.154, 40_000.0);
        let v = cam.view(VIEWPORT);
        assert!((cam.altitude() - 40_000.0).abs() < 1e-9);
        assert!((v.forward + v.frame.up).length() < 1e-12);
        assert!((cam.lat_lon().0 - 0.93).abs() < 1e-12);
    }

    #[test]
    fn set_orientation_clamps_tilt_and_keeps_the_basis_finite() {
        let mut cam = Camera::default();
        cam.set_orientation(1.0, 10.0);
        cam.set_map_mode(true);
        let v = cam.view(VIEWPORT);
        assert!(v.map_mode && v.forward.is_finite());
        cam.set_map_mode(false);
        assert!(
            (cam.view(VIEWPORT).forward.dot(cam.view(VIEWPORT).frame.up) + MAX_TILT.cos()).abs()
                < 1e-12
        );
    }

    #[test]
    fn near_plane_stays_below_the_ground_distance() {
        let mut cam = Camera::default();
        for steps in [0.0, 20.0, 40.0, 60.0] {
            cam.zoom(steps);
            let v = cam.view(VIEWPORT);
            assert!(
                v.near > 0.0 && v.near <= v.altitude,
                "near {} alt {}",
                v.near,
                v.altitude
            );
        }
    }

    #[test]
    fn tilt_is_clamped() {
        let mut cam = Camera::default();
        cam.rotate(DVec2::new(0.0, 1e6));
        assert!(cam.view(VIEWPORT).forward.is_finite());
        cam.rotate(DVec2::new(0.0, -1e9));
        assert!(cam.view(VIEWPORT).up.is_finite());
    }

    #[test]
    fn basis_is_orthonormal() {
        let mut cam = Camera::default();
        cam.rotate(DVec2::new(120.0, 80.0));
        let v = cam.view(VIEWPORT);
        for (a, b) in [(v.right, v.up), (v.right, v.forward), (v.up, v.forward)] {
            assert!(a.dot(b).abs() < 1e-12);
        }
        assert!((v.right.length() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn camera_height_matches_altitude() {
        let mut cam = Camera::default();
        cam.zoom(30.0);
        let v = cam.view(VIEWPORT);
        let dist_to_center = v.earth_center.length();
        assert!((dist_to_center - (RADIUS_M + v.altitude)).abs() < 1e-3);
        assert!(
            (v.ground_q - (dist_to_center.powi(2) - RADIUS_M.powi(2))).abs() / v.ground_q < 1e-6
        );
    }

    #[test]
    fn map_mode_switches_instantly_and_looks_straight_down() {
        let mut cam = Camera::default();
        cam.rotate(DVec2::new(0.0, 100.0));
        assert!(!cam.view(VIEWPORT).map_mode);
        cam.toggle_map_mode();
        let v = cam.view(VIEWPORT);
        assert!(v.map_mode);
        assert!((v.forward + v.frame.up).length() < 1e-12);
    }

    #[test]
    fn tilt_survives_a_trip_through_map_mode() {
        let mut cam = Camera::default();
        cam.rotate(DVec2::new(0.0, 100.0));
        let tilted = cam.view(VIEWPORT).forward;
        cam.toggle_map_mode();
        cam.toggle_map_mode();
        assert!((cam.view(VIEWPORT).forward - tilted).length() < 1e-12);
    }

    #[test]
    fn reset_orientation_restores_top_down_north_up() {
        let mut cam = Camera::default();
        cam.rotate(DVec2::new(321.0, 123.0));
        cam.reset_orientation();
        let v = cam.view(VIEWPORT);
        assert!((v.forward + v.frame.up).length() < 1e-12);
        assert!((v.up - v.frame.north).length() < 1e-12);
    }

    #[test]
    fn grid_phases_follow_the_camera_position() {
        let mut cam = Camera::default();
        let before = cam.view(VIEWPORT).grid_lat_phase;
        cam.zoom(30.0);
        cam.pan(DVec2::new(0.0, 100.0), VIEWPORT.y);
        let after = cam.view(VIEWPORT).grid_lat_phase;
        assert_ne!(before[7], after[7]);
    }
}
