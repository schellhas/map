// Map data: chunk meshes on the globe or on the flat map. Prepended with common.wgsl.
//
// Vertices are stored relative to their chunk centre, so f32 stays precise. The per-chunk
// instance supplies the chunk centre relative to the camera (globe) and to the map centre (map).

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) map_position: vec2<f32>,
    @location(2) height: f32,
    @location(3) paint: vec4<f32>, // x: role (palette slot) / 255, y: brightness / 255 in hundredths
};

struct Instance {
    @location(4) origin: vec3<f32>,
    @location(5) map_origin: vec2<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

// On the flat map there is no real depth: layers are ordered by these fixed values.
const MAP_FILL_DEPTH: f32 = 0.5;
const MAP_LINE_DEPTH: f32 = 0.6;
// Heights order buildings on the flat map: along a line of sight the higher point is the nearer one.
// Must stay below the gap between fills and lines (0.1) for the tallest building (~900 m).
const MAP_HEIGHT_DEPTH: f32 = 1.0e-5;
const BRIGHTNESS_UNIT: f32 = 100.0;
// On the flat map a building is seen in perspective from straight above the screen centre: a roof
// at height h leans away from the centre by h / (altitude - h) of its distance from it. The
// clearance keeps the factor finite for buildings taller than the camera is high.
const MAP_MIN_CLEARANCE: f32 = 0.2;
// Lines are lifted off the ground so they never z-fight with fills; the lift grows with distance
// because depth precision shrinks with it.
const LINE_LIFT_REL: f32 = 3.0e-7;
const LINE_LIFT_ABS: f32 = 0.02;

// The theme's colour of the vertex's role, scaled by its brightness.
fn paint_color(paint: vec4<f32>) -> vec4<f32> {
    let role = u32(round(paint.x * 255.0));
    let brightness = paint.y * 255.0 / BRIGHTNESS_UNIT;
    return vec4(min(u.palette[role].rgb * brightness, vec3(1.0)), 1.0);
}

fn place(v: Vertex, i: Instance, map_depth: f32, lift_off_ground: bool) -> vec4<f32> {
    if (is_map_mode()) {
        let offset = i.map_origin + v.map_position;
        // Height in map metres (the projection stretches lengths by u.style.w); zero when the
        // buildings are drawn strictly from above (u.style.z == 0).
        let height = v.height * u.style.z * u.style.w;
        let altitude = u.earth_center.w;
        let lean = height / max(altitude - height, altitude * MAP_MIN_CLEARANCE);
        return project_map(offset * (1.0 + lean), map_depth + v.height * MAP_HEIGHT_DEPTH);
    }
    var p = i.origin + v.position;
    // Strictly from above: sink the building back into the ground along the local vertical.
    p -= normalize(p - u.earth_center.xyz) * v.height * (1.0 - u.style.z);
    if (lift_off_ground) {
        p += normalize(p - u.earth_center.xyz) * (length(p) * LINE_LIFT_REL + LINE_LIFT_ABS);
    }
    return project_globe(p);
}

@vertex
fn vs_fill(v: Vertex, i: Instance) -> VOut {
    return VOut(place(v, i, MAP_FILL_DEPTH, false), paint_color(v.paint));
}

@vertex
fn vs_line(v: Vertex, i: Instance) -> VOut {
    return VOut(place(v, i, MAP_LINE_DEPTH, true), paint_color(v.paint));
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    return in.color;
}
