//! GPU vertex format and mesh container.

use bytemuck::{Pod, Zeroable};

/// What a vertex is painted with: `[role, shade, 0, 0]` (see `style::paint`). The renderer's theme
/// turns the role into a colour.
pub type Paint = [u8; 4];

/// One mesh vertex. Both positions are relative to the owning chunk's centre.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    /// Globe position (ECEF axes), metres.
    pub position: [f32; 3],
    /// Flat-map position (Web Mercator plane), metres.
    pub map_position: [f32; 2],
    /// Height above the ground, metres (buildings; 0 elsewhere).
    pub height_m: f32,
    pub paint: Paint,
}

/// Indexed geometry; the topology (triangles or lines) is decided by the user.
#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Appends a vertex and returns its index.
    pub fn push_vertex(&mut self, vertex: Vertex) -> u32 {
        let index = self.vertices.len() as u32;
        self.vertices.push(vertex);
        index
    }

    /// Largest distance of any vertex from the chunk centre, in metres.
    #[must_use]
    pub fn max_extent(&self) -> f64 {
        self.vertices
            .iter()
            .map(|v| {
                let [x, y, z] = v.position.map(f64::from);
                (x * x + y * y + z * z).sqrt()
            })
            .fold(0.0, f64::max)
    }
}
