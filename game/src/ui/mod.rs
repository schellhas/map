//! The interface drawn over the map: pixel font, menu, scale bar. Everything is built as
//! coloured rectangles on a [`canvas::Canvas`], which the renderer draws as the last layer.

pub mod canvas;
pub mod font;
pub mod hud;
pub mod menu;
pub mod scale_bar;
