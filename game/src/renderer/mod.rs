//! wgpu (Vulkan) renderer. Per frame, in one pass:
//! background -> ground fills -> buildings -> lines -> grid overlay -> interface.
//!
//! [`Gpu`] draws a frame into any texture; [`Renderer`] shows it in a window, [`Headless`]
//! renders into memory (screenshots, tests of the picture).

mod chunks;
mod headless;
mod interface;
mod pipelines;
mod shaders;
mod stream;
mod text;

use std::sync::Arc;

use anyhow::{Context, Result};
use glam::DVec2;
use mapcore::camera::CameraView;
use mapmesh::Chunk;
use maptiles::TileId;
use winit::window::Window;

use crate::settings::Settings;
use crate::text::batch::TextBatch;
use crate::ui::canvas::{Canvas, UiVertex};
use crate::uniforms::FrameUniforms;
use chunks::{ChunkStore, Layer};
use pipelines::{DEPTH_FORMAT, Pipelines};
use stream::VertexStream;
use text::TextLayer;

pub use headless::Headless;

/// Every pixel is overwritten by the themed background pass; this is never seen.
const CLEAR_COLOR: wgpu::Color = wgpu::Color::BLACK;
/// Reversed-Z: 0 is the far plane.
const CLEAR_DEPTH: f32 = 0.0;

/// Everything one frame shows.
pub struct Frame<'a> {
    pub view: &'a CameraView,
    pub settings: Settings,
    /// Tiles to draw (those that are uploaded).
    pub tiles: &'a [TileId],
    /// Names drawn over the map.
    pub text: &'a TextBatch,
    /// Interface drawn over the map and the names.
    pub interface: &'a Canvas,
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue)> {
    println!("GPU: {}", adapter.get_info().name);
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .context("requesting device")
}

/// The GPU side of drawing: pipelines, uploaded tiles and the per-frame uniforms.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Pipelines,
    uniform_buffer: wgpu::Buffer,
    frame_bind_group: wgpu::BindGroup,
    chunks: ChunkStore,
    overlay: VertexStream<UiVertex>,
    text: TextLayer,
}

impl Gpu {
    fn new(device: wgpu::Device, queue: wgpu::Queue, color_format: wgpu::TextureFormat) -> Self {
        let pipelines = Pipelines::new(&device, color_format);
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame uniforms"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame bind group"),
            layout: &pipelines.frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        Self {
            chunks: ChunkStore::new(&device),
            overlay: VertexStream::new(&device, "interface vertices"),
            text: TextLayer::new(&device, &pipelines.atlas_layout),
            device,
            queue,
            pipelines,
            uniform_buffer,
            frame_bind_group,
        }
    }

    /// Uploads the geometry of tile `id`; it is drawn when the tile is in a frame's draw list.
    pub fn upload_tile(&mut self, id: TileId, chunk: &Chunk) {
        self.chunks.insert(&self.device, id, chunk);
    }

    /// Releases the GPU memory of tile `id`.
    pub fn remove_tile(&mut self, id: TileId) {
        self.chunks.remove(id);
    }

    /// Shows `chunk`'s lines over the map as the highlight (nothing for `None`).
    pub fn set_highlight(&mut self, chunk: Option<&Chunk>) {
        self.chunks.set_highlight(&self.device, chunk);
    }

    /// Draws `frame` into `target`, using `depth` as the depth buffer.
    fn draw(&mut self, target: &wgpu::TextureView, depth: &wgpu::TextureView, frame: &Frame<'_>) {
        self.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&FrameUniforms::new(frame.view, frame.settings)),
        );
        self.chunks
            .prepare(&self.device, &self.queue, frame.view, frame.tiles);
        self.text.upload(&self.device, &self.queue, frame.text);
        self.overlay
            .upload(&self.device, &self.queue, frame.interface.vertices());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(CLEAR_COLOR),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(CLEAR_DEPTH),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.frame_bind_group, &[]);

            pass.set_pipeline(&self.pipelines.background);
            pass.draw(0..3, 0..1);

            for (pipeline, layer) in [
                (&self.pipelines.ground, Layer::Ground),
                (&self.pipelines.buildings, Layer::Buildings),
                (&self.pipelines.lines, Layer::Lines),
            ] {
                pass.set_pipeline(pipeline);
                self.chunks.draw(&mut pass, layer);
            }
            pass.set_pipeline(&self.pipelines.highlight);
            self.chunks.draw_highlight(&mut pass);

            pass.set_pipeline(if frame.settings.grid_negative {
                &self.pipelines.grid_negative
            } else {
                &self.pipelines.grid_normal
            });
            pass.draw(0..3, 0..1);

            pass.set_pipeline(&self.pipelines.text);
            self.text.draw(&mut pass);

            pass.set_pipeline(&self.pipelines.overlay);
            self.overlay.draw(&mut pass);
        }
        self.queue.submit(Some(encoder.finish()));
    }
}

/// A window with a swap chain.
pub struct Renderer {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    gpu: Gpu,
}

impl Renderer {
    pub fn new(window: Arc<Window>) -> Result<Self> {
        let instance = create_instance();
        let surface = instance
            .create_surface(window.clone())
            .context("creating surface")?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context("no compatible Vulkan adapter")?;
        let (device, queue) = request_device(&adapter)?;

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context("surface unsupported by adapter")?;
        // All colours in the engine are display-space values, so render into a non-sRGB
        // format: the GPU must not gamma-encode them a second time.
        let formats = surface.get_capabilities(&adapter).formats;
        config.format = formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);

        Ok(Self {
            depth_view: create_depth_view(&device, config.width, config.height),
            gpu: Gpu::new(device, queue, config.format),
            window,
            surface,
            config,
        })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn viewport(&self) -> DVec2 {
        DVec2::new(f64::from(self.config.width), f64::from(self.config.height))
    }

    pub fn upload_tile(&mut self, id: TileId, chunk: &Chunk) {
        self.gpu.upload_tile(id, chunk);
    }

    pub fn remove_tile(&mut self, id: TileId) {
        self.gpu.remove_tile(id);
    }

    pub fn set_highlight(&mut self, chunk: Option<&Chunk>) {
        self.gpu.set_highlight(chunk);
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gpu.device, &self.config);
        self.depth_view = create_depth_view(&self.gpu.device, width, height);
    }

    /// Draws one frame into the window.
    pub fn render(&mut self, frame: &Frame<'_>) {
        let surface_texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                return;
            }
            _ => return, // timeout / occluded: skip this frame
        };
        let target = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.gpu.draw(&target, &self.depth_view, frame);
        self.window.pre_present_notify();
        self.gpu.queue.present(surface_texture);
    }
}
