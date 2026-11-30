//! Text with a real font: loading, a glyph atlas and quads for the renderer. (The small pixel
//! font of the menu lives in `ui::font`; this is for map labels, which need every script.)

pub mod atlas;
pub mod batch;
pub mod font;
