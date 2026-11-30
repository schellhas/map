//! Streaming of map tiles from an archive into the renderer.
//!
//! The pure decisions (which tiles, what to keep) live in the `mapstream` crate;
//! this module runs them each frame and does the loading on worker threads.

mod loader;
mod streamer;

pub use streamer::{StreamUpdate, TileStreamer};
