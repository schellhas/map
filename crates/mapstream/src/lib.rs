//! Decides which map tiles to show and keep in memory. Pure logic: no GPU, no file I/O.
//!
//! - [`culling`]: is a bounding sphere visible from a camera?
//! - [`select`]: which tiles of an index cover the current view at the right detail?
//! - [`residency`]: which tiles to load, draw and evict, frame by frame.

pub mod culling;
pub mod residency;
pub mod select;
