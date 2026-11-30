// Map label text: quads sampling a single-channel glyph atlas (see text/batch.rs). The vertex
// colour is premultiplied; the atlas holds coverage.

@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;

struct Vertex {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs(v: Vertex) -> VOut {
    return VOut(vec4(v.position, 0.0, 1.0), v.uv, v.color);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    return in.color * textureSample(atlas, atlas_sampler, in.uv).r;
}
