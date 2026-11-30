//! Collects interface shapes (rectangles and text) as triangles in clip space.

use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use super::font::{self, ADVANCE};
use crate::theme::Rgb;

/// Straight (non-premultiplied) RGBA, display space.
pub type Color = [f32; 4];

/// An opaque or translucent colour from a theme colour.
#[must_use]
pub fn rgba(rgb: Rgb, alpha: f32) -> Color {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    [r, g, b, alpha]
}

/// A screen rectangle in pixels, origin top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    #[must_use]
    pub fn contains(&self, point: Vec2) -> bool {
        point.x >= self.x
            && point.x < self.x + self.w
            && point.y >= self.y
            && point.y < self.y + self.h
    }
}

/// One corner of an interface triangle: clip-space position and premultiplied colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiVertex {
    pub position: [f32; 2],
    pub color: [f32; 4],
}

/// The interface of one frame.
#[derive(Debug)]
pub struct Canvas {
    viewport: Vec2,
    vertices: Vec<UiVertex>,
}

impl Canvas {
    /// An empty canvas for a window of `viewport` pixels.
    #[must_use]
    pub fn new(viewport: Vec2) -> Self {
        Self {
            viewport,
            vertices: Vec::new(),
        }
    }

    #[must_use]
    pub fn viewport(&self) -> Vec2 {
        self.viewport
    }

    #[must_use]
    pub fn vertices(&self) -> &[UiVertex] {
        &self.vertices
    }

    fn corner(&self, x: f32, y: f32, color: Color) -> UiVertex {
        let [red, green, blue, alpha] = color;
        UiVertex {
            position: [
                x / self.viewport.x * 2.0 - 1.0,
                1.0 - y / self.viewport.y * 2.0,
            ],
            color: [red * alpha, green * alpha, blue * alpha, alpha],
        }
    }

    pub fn rect(&mut self, rect: Rect, color: Color) {
        let (x0, y0, x1, y1) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
        let [a, b, c, d] =
            [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| self.corner(x, y, color));
        self.vertices.extend([a, b, c, a, c, d]);
    }

    /// Draws `text` with its top-left corner at `origin`; one font pixel is `scale` screen pixels.
    /// Returns the width drawn, in screen pixels.
    pub fn text(&mut self, origin: Vec2, scale: f32, text: &str, color: Color) -> f32 {
        for (index, c) in text.chars().enumerate() {
            let Some(glyph) = font::glyph(c) else {
                continue;
            };
            let left = origin.x + (index * ADVANCE) as f32 * scale;
            for (row, pixels) in glyph.iter().enumerate() {
                self.glyph_row(left, origin.y + row as f32 * scale, scale, pixels, color);
            }
        }
        font::text_width(text) as f32 * scale
    }

    /// One glyph row, with adjacent lit pixels merged into a single rectangle.
    fn glyph_row(&mut self, left: f32, top: f32, scale: f32, pixels: &str, color: Color) {
        let mut run_start = None;
        for (column, pixel) in pixels.chars().chain(std::iter::once('.')).enumerate() {
            match (pixel == '#', run_start) {
                (true, None) => run_start = Some(column),
                (false, Some(start)) => {
                    self.rect(
                        Rect {
                            x: left + start as f32 * scale,
                            y: top,
                            w: (column - start) as f32 * scale,
                            h: scale,
                        },
                        color,
                    );
                    run_start = None;
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

    fn canvas() -> Canvas {
        Canvas::new(Vec2::new(200.0, 100.0))
    }

    #[test]
    fn a_rectangle_is_two_triangles_in_clip_space() {
        let mut c = canvas();
        c.rect(
            Rect {
                x: 0.0,
                y: 0.0,
                w: 200.0,
                h: 100.0,
            },
            WHITE,
        );
        let v = c.vertices();
        assert_eq!(v.len(), 6);
        assert_eq!(v[0].position, [-1.0, 1.0], "top-left corner");
        assert_eq!(v[2].position, [1.0, -1.0], "bottom-right corner");
    }

    #[test]
    fn colours_are_premultiplied() {
        let mut c = canvas();
        c.rect(
            Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
            [1.0, 0.5, 0.0, 0.5],
        );
        assert_eq!(c.vertices()[0].color, [0.5, 0.25, 0.0, 0.5]);
    }

    #[test]
    fn a_hash_run_becomes_one_rectangle_per_row() {
        let mut c = canvas();
        c.glyph_row(0.0, 0.0, 1.0, "##.##", WHITE);
        assert_eq!(c.vertices().len(), 12, "two runs, six vertices each");
        let mut full = canvas();
        full.glyph_row(0.0, 0.0, 1.0, "#####", WHITE);
        assert_eq!(full.vertices().len(), 6);
    }

    #[test]
    fn text_reports_its_width_and_skips_unknown_characters() {
        let mut c = canvas();
        let width = c.text(Vec2::ZERO, 2.0, "A\u{1F600}", WHITE);
        assert!((width - 2.0 * 2.0 * ADVANCE as f32).abs() < 1e-6);
        let mut only_a = canvas();
        only_a.text(Vec2::ZERO, 2.0, "A", WHITE);
        assert_eq!(c.vertices(), only_a.vertices());
    }

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect {
            x: 10.0,
            y: 10.0,
            w: 5.0,
            h: 5.0,
        };
        assert!(r.contains(Vec2::new(10.0, 10.0)) && r.contains(Vec2::new(14.9, 14.9)));
        assert!(!r.contains(Vec2::new(15.0, 12.0)) && !r.contains(Vec2::new(9.9, 12.0)));
    }
}
