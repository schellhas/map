// Shared by every shader: the per-frame uniform block and projection helpers.
// Mirrors `FrameUniforms` in uniforms.rs. Prepended to each shader module.

struct Uniforms {
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    earth_center: vec4<f32>, // xyz: Earth centre relative to camera, w: altitude (m)
    east: vec4<f32>,         // local tangent frame at the point below the camera
    north: vec4<f32>,
    ground_up: vec4<f32>,
    nadir: vec4<f32>,        // surface point below the camera, relative to camera
    projection: vec4<f32>,   // tan(fov/2), aspect, ground_q = |c|^2 - R^2, map mode (0/1)
    geo: vec4<f32>,          // radius, lat, lon, unused
    map: vec4<f32>,          // viewport w, viewport h, metres per pixel, unused
    style: vec4<f32>,        // grid negative (0/1), near plane (m), building height scale (1 extruded, 0 flat), map stretch 1/cos(lat)
    map_center: vec4<f32>,   // xy: camera position on the flat map (m)
    map_first: vec4<f32>,    // dlat/dx, dlat/dy, dlon/dx, dlon/dy of the inverse projection
    map_lat_second: vec4<f32>, // d2lat/dx2, d2lat/dxdy, d2lat/dy2
    map_lon_second: vec4<f32>,
    lat_phase: array<vec4<f32>, 2>, // camera latitude relative to the nearest grid line, in cells (-0.5..0.5), per level
    lon_phase: array<vec4<f32>, 2>,
    background: vec4<f32>,   // colour outside the globe / the flat map
    grid_color: vec4<f32>,
    palette: array<vec4<f32>, 24>, // one colour per mesh role (see mapmesh::Role)
};
@group(0) @binding(0) var<uniform> u: Uniforms;

const PI: f32 = 3.14159265;

fn is_map_mode() -> bool {
    return u.projection.w > 0.5;
}

// Reversed-Z with an infinite far plane: depth = near / view_z (1 at the near plane, 0 at infinity).
fn depth_for(view_z: f32) -> f32 {
    return u.style.y / view_z;
}

// Camera-relative globe position -> clip space.
fn project_globe(p: vec3<f32>) -> vec4<f32> {
    let tan_half = u.projection.x;
    let view = vec3(dot(p, u.right.xyz), dot(p, u.up.xyz), dot(p, u.forward.xyz));
    return vec4(view.x / (tan_half * u.projection.y), view.y / tan_half, u.style.y, view.z);
}

// Offset (m) from the map centre -> clip space at a fixed depth.
fn project_map(offset: vec2<f32>, depth: f32) -> vec4<f32> {
    let half_extent = 0.5 * u.map.xy * u.map.z;
    return vec4(offset / half_extent, depth, 1.0);
}
