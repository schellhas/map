//! Map data model and OpenStreetMap ingestion.
//!
//! OSM tags are classified into the layers the game needs (roads, buildings,
//! green areas, water, administrative borders, named places) and turned into simple
//! geometries in longitude/latitude degrees.
//!
//! Two readers produce the same features: [`reader::read_pbf`] holds everything in memory
//! (regional extracts), [`stream::stream_pbf`] keeps node coordinates on disk and hands
//! features out one by one (planet scale).

pub mod assemble;
pub mod blocks;
pub mod classify;
pub mod durable;
pub mod feature;
pub mod meter;
pub mod node_set;
pub mod node_store;
pub mod places;
pub mod positional;
pub mod reader;
pub mod relations;
pub mod stream;
pub mod sweep;
pub mod tags;

pub use feature::{Bbox, Feature, Geometry, Kind, LonLat, Names, PlaceClass, Polygon, RoadClass};
