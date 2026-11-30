//! Render pipelines. One shared bind group layout (the frame uniforms).

use mapmesh::Vertex;

use super::chunks::InstanceData;
use super::{interface, shaders, text};

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32, 3 => Unorm8x4];
const INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![4 => Float32x3, 5 => Float32x2];

pub fn vertex_layouts() -> [wgpu::VertexBufferLayout<'static>; 2] {
    [
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        },
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceData>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &INSTANCE_ATTRIBUTES,
        },
    ]
}

/// Premultiplied alpha: `src + dst * (1 - src_alpha)`.
const BLEND_NORMAL: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::OVER,
};

/// `lerp(dst, 1 - dst, alpha)`: the grid inverts what is behind it.
const BLEND_NEGATIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::OneMinusDst,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::OVER,
};

pub struct Pipelines {
    pub frame_layout: wgpu::BindGroupLayout,
    pub background: wgpu::RenderPipeline,
    pub ground: wgpu::RenderPipeline,
    pub buildings: wgpu::RenderPipeline,
    pub lines: wgpu::RenderPipeline,
    /// The outline of the selected thing: lines drawn over everything.
    pub highlight: wgpu::RenderPipeline,
    pub grid_normal: wgpu::RenderPipeline,
    pub grid_negative: wgpu::RenderPipeline,
    /// Interface shapes (no frame uniforms).
    pub overlay: wgpu::RenderPipeline,
    /// Map label text (its own bind group: the glyph atlas).
    pub text: wgpu::RenderPipeline,
    pub atlas_layout: wgpu::BindGroupLayout,
}

struct Spec<'a> {
    label: &'a str,
    module: &'a wgpu::ShaderModule,
    vertex_entry: &'a str,
    fragment_entry: &'a str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    topology: wgpu::PrimitiveTopology,
    depth_compare: wgpu::CompareFunction,
    depth_write: bool,
    blend: Option<wgpu::BlendState>,
}

fn create_frame_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("frame layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

fn create_module(device: &wgpu::Device, label: &str, source: String) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    color_format: wgpu::TextureFormat,
    spec: &Spec,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: spec.module,
            entry_point: Some(spec.vertex_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: spec.buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: spec.module,
            entry_point: Some(spec.fragment_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: spec.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: spec.topology,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(spec.depth_write),
            depth_compare: Some(spec.depth_compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// A screen-space layer drawn over the map: alpha-blended triangles, no depth, its own shader.
struct FlatSpec<'a> {
    label: &'a str,
    shader: &'a str,
    /// The layer's own resources (the frame uniforms are not bound).
    bind_group: Option<&'a wgpu::BindGroupLayout>,
    vertex: wgpu::VertexBufferLayout<'a>,
}

fn create_flat_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    spec: &FlatSpec<'_>,
) -> wgpu::RenderPipeline {
    let module = create_module(device, spec.label, spec.shader.to_owned());
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(spec.label),
        bind_group_layouts: &[spec.bind_group],
        immediate_size: 0,
    });
    let buffers = [Some(spec.vertex.clone())];
    create_pipeline(
        device,
        &layout,
        color_format,
        &Spec {
            label: spec.label,
            module: &module,
            vertex_entry: "vs",
            fragment_entry: "fs",
            buffers: &buffers,
            topology: wgpu::PrimitiveTopology::TriangleList,
            depth_compare: wgpu::CompareFunction::Always,
            depth_write: false,
            blend: Some(BLEND_NORMAL),
        },
    )
}

impl Pipelines {
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        let frame_layout = create_frame_layout(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("frame pipeline layout"),
            bind_group_layouts: &[Some(&frame_layout)],
            immediate_size: 0,
        });
        let sphere = create_module(device, "sphere shader", shaders::sphere());
        let data = create_module(device, "data shader", shaders::data());
        let build = |spec: &Spec| create_pipeline(device, &layout, color_format, spec);
        let atlas_layout = text::atlas_layout(device);

        let mesh_buffers = vertex_layouts().map(Some);
        let always = wgpu::CompareFunction::Always;
        let triangles = wgpu::PrimitiveTopology::TriangleList;
        let fullscreen = |label, fragment_entry, depth_write, blend| Spec {
            label,
            module: &sphere,
            vertex_entry: "vs",
            fragment_entry,
            buffers: &[],
            topology: triangles,
            depth_compare: always,
            depth_write,
            blend,
        };
        let mesh = |label, vertex_entry, topology, depth_write| Spec {
            label,
            module: &data,
            vertex_entry,
            fragment_entry: "fs_main",
            buffers: &mesh_buffers,
            topology,
            depth_compare: wgpu::CompareFunction::GreaterEqual,
            depth_write,
            blend: None,
        };

        Self {
            background: build(&fullscreen("background", "fs_background", true, None)),
            ground: build(&mesh("ground", "vs_fill", triangles, false)),
            buildings: build(&mesh("buildings", "vs_fill", triangles, true)),
            lines: build(&mesh(
                "lines",
                "vs_line",
                wgpu::PrimitiveTopology::LineList,
                false,
            )),
            highlight: build(&Spec {
                depth_compare: wgpu::CompareFunction::Always,
                ..mesh(
                    "highlight",
                    "vs_line",
                    wgpu::PrimitiveTopology::LineList,
                    false,
                )
            }),
            grid_normal: build(&fullscreen(
                "grid normal",
                "fs_grid",
                false,
                Some(BLEND_NORMAL),
            )),
            grid_negative: build(&fullscreen(
                "grid negative",
                "fs_grid",
                false,
                Some(BLEND_NEGATIVE),
            )),
            overlay: create_flat_pipeline(
                device,
                color_format,
                &FlatSpec {
                    label: "interface",
                    shader: shaders::UI,
                    bind_group: None,
                    vertex: interface::vertex_layout(),
                },
            ),
            text: create_flat_pipeline(
                device,
                color_format,
                &FlatSpec {
                    label: "text",
                    shader: shaders::TEXT,
                    bind_group: Some(&atlas_layout),
                    vertex: text::vertex_layout(),
                },
            ),
            atlas_layout,
            frame_layout,
        }
    }
}
