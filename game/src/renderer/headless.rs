//! Rendering without a window: one frame into memory, for screenshots.

use anyhow::{Context, Result, ensure};
use glam::DVec2;
use mapmesh::Chunk;
use maptiles::TileId;

use super::{Frame, Gpu, create_depth_view, create_instance, request_device};

/// Display-space colours are written as they are, so no sRGB format.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const BYTES_PER_PIXEL: u32 = 4;

pub struct Headless {
    gpu: Gpu,
    color: wgpu::Texture,
    depth_view: wgpu::TextureView,
    width: u32,
    height: u32,
}

/// Rows copied from a texture must start at multiples of this many bytes.
fn padded_row_bytes(width: u32) -> u32 {
    let unpadded = width * BYTES_PER_PIXEL;
    unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

impl Headless {
    /// A renderer for pictures of `width` x `height` pixels.
    ///
    /// # Errors
    /// Fails if no Vulkan device is available.
    pub fn new(width: u32, height: u32) -> Result<Self> {
        let instance = create_instance();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .context("no Vulkan adapter")?;
        let (device, queue) = request_device(&adapter)?;
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Ok(Self {
            depth_view: create_depth_view(&device, width, height),
            gpu: Gpu::new(device, queue, FORMAT),
            color,
            width,
            height,
        })
    }

    pub fn viewport(&self) -> DVec2 {
        DVec2::new(f64::from(self.width), f64::from(self.height))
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

    /// Draws `frame` and returns its pixels as tightly packed RGBA rows, top row first.
    ///
    /// # Errors
    /// Fails if the GPU buffer cannot be read back.
    pub fn render(&mut self, frame: &Frame<'_>) -> Result<Vec<u8>> {
        let target = self
            .color
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.gpu.draw(&target, &self.depth_view, frame);

        let padded = padded_row_bytes(self.width);
        let readback = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture readback"),
            size: u64::from(padded) * u64::from(self.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            self.color.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit(Some(encoder.finish()));

        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("waiting for the picture")?;
        receiver
            .recv()
            .context("picture readback was dropped")?
            .context("mapping the picture")?;

        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .context("reading the picture")?;
        let row = (self.width * BYTES_PER_PIXEL) as usize;
        ensure!(mapped.len() >= row * self.height as usize, "short readback");
        let mut pixels = Vec::with_capacity(row * self.height as usize);
        for line in mapped.chunks(padded as usize).take(self.height as usize) {
            pixels.extend_from_slice(&line[..row]);
        }
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_padded_to_the_copy_alignment() {
        assert_eq!(padded_row_bytes(64), 256);
        assert_eq!(padded_row_bytes(65), 512);
        assert_eq!(padded_row_bytes(1), 256);
        assert_eq!(padded_row_bytes(1280), 5120);
    }
}
