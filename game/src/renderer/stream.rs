//! A vertex buffer that is refilled every frame (interface shapes, text quads).

use std::marker::PhantomData;

use bytemuck::Pod;

const INITIAL_CAPACITY: usize = 4096;

pub struct VertexStream<T> {
    label: &'static str,
    buffer: wgpu::Buffer,
    capacity: usize,
    count: u32,
    _vertex: PhantomData<T>,
}

fn create_buffer(
    device: &wgpu::Device,
    label: &'static str,
    capacity: usize,
    stride: usize,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (capacity * stride) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl<T: Pod> VertexStream<T> {
    pub fn new(device: &wgpu::Device, label: &'static str) -> Self {
        Self {
            label,
            buffer: create_buffer(device, label, INITIAL_CAPACITY, std::mem::size_of::<T>()),
            capacity: INITIAL_CAPACITY,
            count: 0,
            _vertex: PhantomData,
        }
    }

    /// Replaces the vertices of the previous frame.
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, vertices: &[T]) {
        if vertices.len() > self.capacity {
            self.capacity = vertices.len().next_power_of_two();
            self.buffer =
                create_buffer(device, self.label, self.capacity, std::mem::size_of::<T>());
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(vertices));
        self.count = vertices.len() as u32;
    }

    /// Draws the uploaded vertices as triangles with the pipeline already set on `pass`.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.count > 0 {
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..self.count, 0..1);
        }
    }
}
