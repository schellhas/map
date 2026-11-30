// Themed globe/map background (depth only) and the lat/lon grid overlay.
//
// The grid is computed *differentially*: the CPU supplies the camera's position inside each grid
// cell (f64 -> phase), and the shader only adds the small, precise lat/lon offset of the pixel.
// That keeps lines anchored to the ground and stable at every zoom level.
// Prepended with common.wgsl.

// Grid tuning. Levels/start/decade must match mapcore::graticule.
const GRID_LEVELS: u32 = 8u;
const GRID_START_CELL_DEG: f32 = 10.0;
const GRID_DECADE: f32 = 10.0;
// Visual weight of a level as a function of its on-screen cell size, so the look depends only on
// the zoom, never on which absolute level is showing: invisible below GRID_FADE_IN_PX.x, fully
// faded in at .y, then the lines of dense levels stay lighter (GRID_MINOR_WEIGHT) until the cells
// reach GRID_MAJOR_PX.y pixels, where they are full strength. The coarse levels are the "major"
// lines; every level fades continuously, so nothing pops.
const GRID_FADE_IN_PX: vec2<f32> = vec2(8.0, 32.0);
const GRID_MAJOR_PX: vec2<f32> = vec2(32.0, 160.0);
const GRID_MINOR_WEIGHT: f32 = 0.55;
const GRID_ALPHA: f32 = 0.5;                        // normal style; the negative style is opaque
const FULL_TURN_DEG: f32 = 360.0;

// The sphere only occludes data on its far side; it sits slightly *behind* the real surface so
// ground geometry never z-fights with it.
const SPHERE_DEPTH_BIAS_REL: f32 = 2.0e-6;
const SPHERE_DEPTH_BIAS_ABS: f32 = 0.01;


// Web Mercator (the projection of OpenStreetMap): x = R lon, y = R ln tan(pi/4 + lat/2).
// The map is a square of half-side pi * R; its poleward edge is lat = atan(sinh(pi)).
// Offsets (m) from the camera below/above which the Taylor model / absolute inverse is used.
const MAP_NEAR_RANGE_M: vec2<f32> = vec2(3000.0, 10000.0);

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var corners = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var out: VOut;
    out.pos = vec4(corners[i], 0.0, 1.0);
    out.ndc = corners[i];
    return out;
}

// Weight (0..1) of a grid level whose cells are `cell_px` pixels wide.
fn level_weight(cell_px: f32) -> f32 {
    let fade_in = smoothstep(GRID_FADE_IN_PX.x, GRID_FADE_IN_PX.y, cell_px);
    return fade_in * mix(GRID_MINOR_WEIGHT, 1.0, smoothstep(GRID_MAJOR_PX.x, GRID_MAJOR_PX.y, cell_px));
}

// Anti-aliased line at every integer of `x` (distance to the nearest line is |x - round(x)|, kept
// small so f32 stays precise); `px_per_unit` is the screen-space gradient of `x`, which makes the
// line about one pixel wide whatever its orientation.
fn grid_line(x: f32, px_per_unit: f32) -> f32 {
    let line = 1.0 - min(abs(x - round(x)) / max(px_per_unit, 1e-9), 1.0);
    return line * level_weight(1.0 / max(px_per_unit, 1e-9));
}

// Screen-space gradient length of a value in degrees per pixel; `wrap` removes the 360 degree
// jump of a longitude so the seam opposite the camera does not show as a gap.
fn degrees_per_pixel(v: f32, wrap: bool) -> f32 {
    var d = vec2(dpdx(v), dpdy(v));
    if wrap {
        d -= FULL_TURN_DEG * round(d / FULL_TURN_DEG);
    }
    return length(d);
}

// Lat/lon grid for a pixel at `offset_deg` (dlat, dlon) from the camera position, where
// `grad_deg` is the screen-space gradient length of each (degrees per pixel).
fn graticule(offset_deg: vec2<f32>, grad_deg: vec2<f32>) -> f32 {
    var result = 0.0;
    var cell = GRID_START_CELL_DEG;
    for (var level = 0u; level < GRID_LEVELS; level++) {
        let lat_x = u.lat_phase[level / 4u][level % 4u] + offset_deg.x / cell;
        let lon_x = u.lon_phase[level / 4u][level % 4u] + offset_deg.y / cell;
        result = max(result, max(grid_line(lat_x, grad_deg.x / cell), grid_line(lon_x, grad_deg.y / cell)));
        cell /= GRID_DECADE;
    }
    return result;
}

// (dlat, dlon) in radians of a surface point `q` (relative to the nadir point) from the camera
// lat/lon. Written so the huge Earth radius cancels analytically and f32 stays exact near the ground.
fn globe_offset(q: vec3<f32>) -> vec2<f32> {
    let radius = u.geo.x;
    let s = sin(u.geo.y);
    let c = cos(u.geo.y);
    let qe = dot(q, u.east.xyz);
    let qn = dot(q, u.north.xyz);
    let r = radius + dot(q, u.ground_up.xyz);
    let rho = r * c - qn * s;
    let hr = sqrt(rho * rho + qe * qe);
    let delta = qe * qe / max(hr + rho, 1e-3);
    return vec2(atan2(qn - s * delta, r + c * delta), atan2(qe, rho));
}

// Absolute inverse projection of map metres `p` -> (lat, lon, inside the map ? 1 : 0). Only used
// far from the camera, where f32 rounding (~0.6 m) is far below a pixel.
fn mercator_inverse(p: vec2<f32>) -> vec3<f32> {
    let radius = u.geo.x;
    let y = p.y / radius;
    let lon = p.x / radius;
    let inside = abs(y) <= PI && abs(lon) <= PI;
    return vec3(atan(sinh(y)), lon, select(0.0, 1.0, inside));
}

// Second-order Taylor model (from the CPU, f64) of the inverse projection around the camera.
fn map_near_offset(o: vec2<f32>) -> vec2<f32> {
    let la = u.map_lat_second.xyz;
    let lo = u.map_lon_second.xyz;
    let quad_lat = 0.5 * (la.x * o.x * o.x + 2.0 * la.y * o.x * o.y + la.z * o.y * o.y);
    let quad_lon = 0.5 * (lo.x * o.x * o.x + 2.0 * lo.y * o.x * o.y + lo.z * o.y * o.y);
    return vec2(
        u.map_first.x * o.x + u.map_first.y * o.y + quad_lat,
        u.map_first.z * o.x + u.map_first.w * o.y + quad_lon,
    );
}

// (dlat, dlon) in radians of the flat-map point `screen_m` (metres right/up of the screen centre)
// from the camera lat/lon, plus 1.0 in z when inside the map outline. Near the camera the Taylor
// model keeps full precision; far away the absolute inverse takes over, blended in between.
fn map_offset(screen_m: vec2<f32>) -> vec3<f32> {
    let far = mercator_inverse(u.map_center.xy + screen_m);
    let far_offset = far.xy - vec2(u.geo.y, u.geo.z);
    let weight = smoothstep(MAP_NEAR_RANGE_M.x, MAP_NEAR_RANGE_M.y, length(screen_m));
    return vec3(mix(map_near_offset(screen_m), far_offset, weight), far.z);
}

struct GlobeHit {
    valid: bool,
    point: vec3<f32>, // camera-relative; zero when there is no hit
};

// Ray vs sphere. Never branches on derivatives, so callers can use fwidth() freely.
fn cast_globe(ndc: vec2<f32>) -> GlobeHit {
    let radius = u.geo.x;
    let tan_half = u.projection.x;
    let dir = normalize(u.forward.xyz + u.right.xyz * (ndc.x * u.projection.y * tan_half) + u.up.xyz * (ndc.y * tan_half));
    let center = u.earth_center.xyz;
    let b = dot(dir, center);
    let cr = cross(dir, center);
    let disc = radius * radius - dot(cr, cr);
    let valid = disc > 0.0 && b > 0.0;
    // Stable root: t = q / (b + sqrt(disc)), with q = |c|^2 - R^2 computed in f64 on the CPU.
    let t = u.projection.z / (b + sqrt(max(disc, 0.0)));
    return GlobeHit(valid, select(vec3(0.0), dir * t, valid));
}

struct BackgroundOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

// The theme's background colour everywhere; writes the globe's depth so geometry on its far side is hidden.
@fragment
fn fs_background(in: VOut) -> BackgroundOut {
    let hit = cast_globe(in.ndc);
    let view_z = dot(hit.point, u.forward.xyz);
    let biased = view_z * (1.0 + SPHERE_DEPTH_BIAS_REL) + SPHERE_DEPTH_BIAS_ABS;
    let globe_depth = select(0.0, depth_for(biased), hit.valid);
    return BackgroundOut(vec4(u.background.rgb, 1.0), select(globe_depth, 0.0, is_map_mode()));
}

// Premultiplied-alpha grid overlay, drawn last. Normal style: the theme's grid colour (128 grey in the default theme) at 50 %. Negative style: the
// blend state inverts whatever is behind the line at 100 % (see pipelines.rs).
@fragment
fn fs_grid(in: VOut) -> @location(0) vec4<f32> {
    let hit = cast_globe(in.ndc);
    let globe = globe_offset(hit.point - u.nadir.xyz);
    let map = map_offset(in.ndc * 0.5 * u.map.xy * u.map.z);
    let offset = select(globe, map.xy, is_map_mode());
    let valid = select(hit.valid, map.z > 0.5, is_map_mode());
    let offset_deg = degrees(offset);
    let grad_deg = vec2(degrees_per_pixel(offset_deg.x, false), degrees_per_pixel(offset_deg.y, true));
    let lines = graticule(offset_deg, grad_deg) * select(0.0, 1.0, valid);

    let negative = u.style.x > 0.5;
    let alpha = clamp(lines, 0.0, 1.0) * select(GRID_ALPHA, 1.0, negative);
    return vec4(select(u.grid_color.rgb * alpha, vec3(alpha), negative), alpha);
}
