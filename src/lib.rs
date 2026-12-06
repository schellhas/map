//! Light: a small, fast, fully playable city game on a flat 2D map.
//!
//! The crate is layered so that everything but the backends can be tested without a window or a
//! GPU: `geom` and `rng` are the basics, `world` holds the data, `generate` builds the starting
//! world, `view` is the camera, `draw` makes a draw list and `backend` paints it.

pub mod backend;
pub mod creator;
pub mod draw;
pub mod examples;
pub mod font;
pub mod form;
pub mod game;
pub mod generate;
pub mod info;
pub mod list;
pub mod menu;
pub mod pages;
pub mod pacing;
pub mod geom;
pub mod rng;
pub mod select;
pub mod settings;
pub mod shell;
pub mod theme;
pub mod ui;
pub mod view;
pub mod world;

pub use generate::generate;
pub use world::World;
