//! Per-frame uniform block shared by all shaders. Mirrors `struct Uniforms` in `common.wgsl`.

use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use mapcore::camera::CameraView;
use mapcore::earth::RADIUS_M;
use mapcore::graticule::LEVELS;
use mapmesh::Role;

use crate::settings::{BuildingView, Settings};
use crate::theme::Rgb;

// The shader packs the per-level phases into two `vec4`s per axis.
const _: () = assert!(LEVELS == 8);

/// Keeps the map stretch finite at the poles (Mercator is cut at 85 degrees anyway).
const MIN_COS_LAT: f64 = 0.05;

/// Palette slots in the uniform block (`PALETTE_SLOTS` in common.wgsl).
const PALETTE_SLOTS: usize = 24;
const _: () = assert!(Role::ALL.len() <= PALETTE_SLOTS);

/// How much the flat map stretches lengths at `lat` (radians); bounded towards the poles.
fn map_stretch(lat: f64) -> f32 {
    (1.0 / lat.cos().max(MIN_COS_LAT)) as f32
}

fn color4(rgb: Rgb) -> [f32; 4] {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    [r, g, b, 1.0]
}

fn vec4(v: DVec3, w: f64) -> [f32; 4] {
    [v.x as f32, v.y as f32, v.z as f32, w as f32]
}

fn pack3(v: [f64; 3]) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, 0.0]
}

fn pack_phases(phases: &[f64; LEVELS]) -> [[f32; 4]; 2] {
    let p = phases.map(|v| v as f32);
    [[p[0], p[1], p[2], p[3]], [p[4], p[5], p[6], p[7]]]
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct FrameUniforms {
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    /// xyz: Earth centre relative to camera, w: altitude.
    earth_center: [f32; 4],
    east: [f32; 4],
    north: [f32; 4],
    /// Local "up" at the point below the camera.
    ground_up: [f32; 4],
    nadir: [f32; 4],
    /// `tan(fov/2)`, aspect, `ground_q`, map mode (0 or 1).
    projection: [f32; 4],
    /// radius, lat, lon, unused.
    geo: [f32; 4],
    /// viewport w, viewport h, metres per pixel, unused.
    map: [f32; 4],
    /// grid negative (0 or 1), near plane in metres, building height scale (1: extruded,
    /// 0: strictly from above, flat), length stretch of the flat map at the camera (1 / cos lat).
    style: [f32; 4],
    /// xy: camera position on the flat map, in metres.
    map_center: [f32; 4],
    /// `[dlat/dx, dlat/dy, dlon/dx, dlon/dy]` of the inverse projection.
    map_first: [f32; 4],
    map_lat_second: [f32; 4],
    map_lon_second: [f32; 4],
    lat_phase: [[f32; 4]; 2],
    lon_phase: [[f32; 4]; 2],
    /// Colour outside the globe / the flat map.
    background: [f32; 4],
    grid_color: [f32; 4],
    /// One colour per mesh role.
    palette: [[f32; 4]; PALETTE_SLOTS],
}

impl FrameUniforms {
    pub fn new(v: &CameraView, settings: Settings) -> Self {
        let lin = &v.map_linearization;
        let theme = settings.theme.theme();
        let mut palette = [[0.0; 4]; PALETTE_SLOTS];
        for role in Role::ALL {
            palette[role.slot()] = color4(theme.color(role));
        }
        let height_scale = match settings.buildings {
            BuildingView::Extruded => 1.0,
            BuildingView::TopDown => 0.0,
        };
        Self {
            right: vec4(v.right, 0.0),
            up: vec4(v.up, 0.0),
            forward: vec4(v.forward, 0.0),
            earth_center: vec4(v.earth_center, v.altitude),
            east: vec4(v.frame.east, 0.0),
            north: vec4(v.frame.north, 0.0),
            ground_up: vec4(v.frame.up, 0.0),
            nadir: vec4(v.nadir, 0.0),
            projection: [
                v.tan_half_fov as f32,
                v.aspect as f32,
                v.ground_q as f32,
                f32::from(u8::from(v.map_mode)),
            ],
            geo: [RADIUS_M as f32, v.lat as f32, v.lon as f32, 0.0],
            map: [
                v.viewport.x as f32,
                v.viewport.y as f32,
                v.meters_per_pixel as f32,
                0.0,
            ],
            style: [
                f32::from(u8::from(settings.grid_negative)),
                v.near as f32,
                height_scale,
                map_stretch(v.lat),
            ],
            map_center: [v.map_center.x as f32, v.map_center.y as f32, 0.0, 0.0],
            map_first: lin.first.map(|c| c as f32),
            map_lat_second: pack3(lin.lat_second),
            map_lon_second: pack3(lin.lon_second),
            lat_phase: pack_phases(&v.grid_lat_phase),
            lon_phase: pack_phases(&v.grid_lon_phase),
            background: color4(theme.background),
            grid_color: color4(theme.grid),
            palette,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_the_frame_block_plus_two_colours_plus_the_palette() {
        assert_eq!(
            std::mem::size_of::<FrameUniforms>(),
            (20 + 2 + PALETTE_SLOTS) * 16
        );
    }

    #[test]
    fn phases_are_packed_in_order() {
        let packed = pack_phases(&[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]);
        assert!((packed[0][1] - 0.1).abs() < 1e-6);
        assert!((packed[1][3] - 0.7).abs() < 1e-6);
    }
}
