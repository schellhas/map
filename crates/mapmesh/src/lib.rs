//! Turns map features into GPU-ready meshes, grouped into spatial chunks.
//!
//! Pure CPU geometry (no GPU types): triangulation, building extrusion and
//! line strips. Vertex positions are stored *relative to their chunk centre*
//! so `f32` stays precise, and every vertex carries both its globe position
//! (ECEF) and its flat-map position (Web Mercator).

pub mod buildings;
pub mod chunking;
pub mod ground;
pub mod label;
pub mod lines;
pub mod polygon;
pub mod space;
pub mod style;
pub mod vertex;

pub use chunking::{Chunk, build_chunk, build_chunks, centroid, highlight_chunk};
pub use label::{Label, LabelKind};
pub use style::Role;
pub use vertex::{MeshData, Paint, Vertex};
