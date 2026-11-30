// Interface shapes: clip-space triangles with premultiplied colours (see ui/canvas.rs).

struct Vertex {
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs(v: Vertex) -> VOut {
    return VOut(vec4(v.position, 0.0, 1.0), v.color);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    return in.color;
}
