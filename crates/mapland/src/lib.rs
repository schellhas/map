//! Land masses from the OpenStreetMap land-polygon dataset as [`Kind::Land`] features.
//!
//! The dataset (`land-polygons-split-4326.zip`, EPSG:4326) is read straight out of the
//! zip archive and streamed piece by piece; nothing is extracted or collected.
//!
//! [`Kind::Land`]: mapdata::feature::Kind::Land

mod entry;
mod error;
mod reader;
mod rings;

#[cfg(test)]
mod fixtures;

pub use error::LandError;
pub use reader::LandReader;
