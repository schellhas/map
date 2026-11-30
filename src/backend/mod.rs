//! Backends: they paint a draw list. They are the only code that knows about pixels, files and
//! windows.

pub mod png;
pub mod raster;
pub mod window;
