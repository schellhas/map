//! Light: a small, fast, fully playable city game on a flat 2D map.
//!
//! The crate is layered so that every part can be tested without a window or a GPU:
//! `geom` and `rng` are the basics, `world` holds the data, `generate` builds the starting world.

pub mod generate;
pub mod geom;
pub mod rng;
pub mod world;

pub use generate::generate;
pub use world::World;
