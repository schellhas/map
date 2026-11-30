//! Errors of the land-polygon reader.

use std::io;

use shapefile::ShapeType;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LandError {
    #[error("cannot read the land archive: {0}")]
    Io(#[from] io::Error),
    #[error("invalid zip archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("invalid shapefile: {0}")]
    Shapefile(#[from] shapefile::Error),
    #[error("the archive contains no .shp file")]
    MissingShapefile,
    #[error("expected polygons, found {0} shapes")]
    UnexpectedShape(ShapeType),
}
