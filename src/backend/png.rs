//! Headless output: the picture as a PNG file, no window needed.

use super::raster::Renderer;
use crate::draw::DrawList;
use crate::settings::FontChoice;
use std::path::Path;

/// Renders the list with the given font and writes it as a PNG file.
pub fn save(list: &DrawList, width_px: u32, height_px: u32, font: FontChoice, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let image = Renderer::new().render(list, width_px, height_px, font).ok_or("the image needs at least one pixel")?;
    image.save_png(path)?;
    Ok(())
}
