//! Headless output: the picture as a PNG file, no window needed.

use super::raster;
use crate::draw::DrawList;
use std::path::Path;

/// Renders the list and writes it as a PNG file.
pub fn save(list: &DrawList, width_px: u32, height_px: u32, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let image = raster::render(list, width_px, height_px).ok_or("the image needs at least one pixel")?;
    image.save_png(path)?;
    Ok(())
}
