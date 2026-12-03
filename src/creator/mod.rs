//! The map creator: logic for making maps by choosing settings (the automatic mode), and for
//! keeping the maps. Pure code like the rest of the game; the screens that use it are in `shell`.

pub mod blocks;
pub mod delaunay;
pub mod edit_graph;
pub mod fill;
pub mod grid;
pub mod mix;
pub mod network;
pub mod points;
pub mod store;
