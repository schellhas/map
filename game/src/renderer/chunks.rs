//! GPU storage for map chunks and per-frame culling.

use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;

use mapcore::camera::CameraView;
use mapmesh::{Chunk, MeshData};
use mapstream::culling::{Bounds, is_visible};
use maptiles::TileId;
use wgpu::util::DeviceExt;

/// Per-chunk data for one frame: the chunk centre relative to the camera / map centre.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InstanceData {
    origin: [f32; 3],
    map_origin: [f32; 2],
}

/// Which of a chunk's meshes to draw.
#[derive(Clone, Copy, Debug)]
pub enum Layer {
    Ground,
    Buildings,
    Lines,
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

impl GpuMesh {
    fn upload(device: &wgpu::Device, label: &str, mesh: &MeshData) -> Option<Self> {
        if mesh.is_empty() {
            return None;
        }
        let buffer = |usage, contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        Some(Self {
            vertices: buffer(
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&mesh.vertices),
            ),
            indices: buffer(
                wgpu::BufferUsages::INDEX,
                bytemuck::cast_slice(&mesh.indices),
            ),
            index_count: mesh.indices.len() as u32,
        })
    }
}

struct GpuChunk {
    bounds: Bounds,
    ground: Option<GpuMesh>,
    buildings: Option<GpuMesh>,
    lines: Option<GpuMesh>,
}

impl GpuChunk {
    fn mesh(&self, layer: Layer) -> Option<&GpuMesh> {
        match layer {
            Layer::Ground => self.ground.as_ref(),
            Layer::Buildings => self.buildings.as_ref(),
            Layer::Lines => self.lines.as_ref(),
        }
    }
}

const INITIAL_INSTANCE_CAPACITY: usize = 256;

/// All uploaded tiles plus the instance buffer of the tiles drawn this frame.
pub struct ChunkStore {
    chunks: HashMap<TileId, GpuChunk>,
    /// The outline of the selected thing, drawn over everything else.
    highlight: Option<GpuChunk>,
    visible: Vec<TileId>,
    instances: wgpu::Buffer,
    capacity: usize,
}

fn create_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("chunk instances"),
        size: (capacity * std::mem::size_of::<InstanceData>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl ChunkStore {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            chunks: HashMap::new(),
            highlight: None,
            visible: Vec::new(),
            instances: create_instance_buffer(device, INITIAL_INSTANCE_CAPACITY),
            capacity: INITIAL_INSTANCE_CAPACITY,
        }
    }

    /// Uploads the meshes of tile `id`, replacing any earlier upload of it.
    pub fn insert(&mut self, device: &wgpu::Device, id: TileId, chunk: &Chunk) {
        self.chunks.insert(id, Self::upload(device, chunk));
    }

    fn upload(device: &wgpu::Device, chunk: &Chunk) -> GpuChunk {
        GpuChunk {
            bounds: Bounds {
                center_ecef: chunk.space.center_ecef,
                center_plane: chunk.space.center_plane,
                radius_m: chunk.radius_m,
            },
            ground: GpuMesh::upload(device, "ground", &chunk.ground),
            buildings: GpuMesh::upload(device, "buildings", &chunk.buildings),
            lines: GpuMesh::upload(device, "lines", &chunk.lines),
        }
    }

    /// Shows `chunk` as the highlight (nothing for `None`).
    pub fn set_highlight(&mut self, device: &wgpu::Device, chunk: Option<&Chunk>) {
        self.highlight = chunk.map(|chunk| Self::upload(device, chunk));
    }

    /// Releases the GPU memory of tile `id`.
    pub fn remove(&mut self, id: TileId) {
        self.chunks.remove(&id);
    }

    /// Culls the tiles in `draw` against `view` and writes their per-frame instance data.
    /// Tiles without uploaded geometry are skipped.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &CameraView,
        draw: &[TileId],
    ) {
        self.visible.clear();
        self.visible.extend(draw.iter().copied().filter(|id| {
            self.chunks
                .get(id)
                .is_some_and(|c| is_visible(&c.bounds, view))
        }));
        // One more instance than tiles: the highlight, in the last slot.
        if self.visible.len() + 1 > self.capacity {
            self.capacity = (self.visible.len() + 1).next_power_of_two();
            self.instances = create_instance_buffer(device, self.capacity);
        }
        let instance = |b: &Bounds| {
            let origin = b.center_ecef + view.earth_center;
            let map_origin = b.center_plane - view.map_center;
            InstanceData {
                origin: [origin.x as f32, origin.y as f32, origin.z as f32],
                map_origin: [map_origin.x as f32, map_origin.y as f32],
            }
        };
        let data: Vec<InstanceData> = self
            .visible
            .iter()
            .map(|id| instance(&self.chunks[id].bounds))
            .chain(self.highlight.iter().map(|h| instance(&h.bounds)))
            .collect();
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&data));
    }

    /// Draws `layer` of every visible tile with the pipeline already set on `pass`.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, layer: Layer) {
        for (slot, id) in self.visible.iter().enumerate() {
            if let Some(mesh) = self.chunks[id].mesh(layer) {
                self.draw_mesh(pass, mesh, slot);
            }
        }
    }

    /// Draws the highlight (its lines) with the pipeline already set on `pass`.
    pub fn draw_highlight(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(mesh) = self.highlight.as_ref().and_then(|h| h.lines.as_ref()) {
            self.draw_mesh(pass, mesh, self.visible.len());
        }
    }

    /// Draws `mesh` with the instance data in `slot`.
    fn draw_mesh(&self, pass: &mut wgpu::RenderPass<'_>, mesh: &GpuMesh, slot: usize) {
        let slot = slot as u32;
        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.index_count, 0, slot..slot + 1);
    }
}
