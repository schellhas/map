//! Text quads of one frame: textured rectangles that sample glyphs from the atlas.

use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use super::atlas::{GlyphCache, GlyphUpload};
use crate::ui::canvas::{Color, Rect};

/// One corner of a glyph quad: clip-space position, atlas coordinates, premultiplied colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct TextVertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// The glyph quads of a frame and the glyph bitmaps the atlas texture still needs.
#[derive(Debug, Default)]
pub struct TextBatch {
    viewport: Vec2,
    vertices: Vec<TextVertex>,
    uploads: Vec<GlyphUpload>,
}

impl TextBatch {
    /// An empty batch for a window of `viewport` pixels.
    #[must_use]
    pub fn new(viewport: Vec2) -> Self {
        Self {
            viewport,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn vertices(&self) -> &[TextVertex] {
        &self.vertices
    }

    #[must_use]
    pub fn uploads(&self) -> &[GlyphUpload] {
        &self.uploads
    }

    /// Takes over the bitmaps rasterised so far; call once the frame's text is laid out.
    pub fn collect_uploads(&mut self, cache: &mut GlyphCache) {
        self.uploads.extend(cache.take_uploads());
    }

    fn corner(&self, x: f32, y: f32, uv: [f32; 2], color: Color) -> TextVertex {
        let [red, green, blue, alpha] = color;
        TextVertex {
            position: [
                x / self.viewport.x * 2.0 - 1.0,
                1.0 - y / self.viewport.y * 2.0,
            ],
            uv,
            color: [red * alpha, green * alpha, blue * alpha, alpha],
        }
    }

    /// Draws a solid rectangle (plates and markers drawn between pieces of text).
    pub fn rect(&mut self, cache: &GlyphCache, rect: Rect, color: Color) {
        let uv = cache.solid_uv();
        let (x1, y1) = (rect.x + rect.w, rect.y + rect.h);
        let quad = [
            self.corner(rect.x, rect.y, uv, color),
            self.corner(x1, rect.y, uv, color),
            self.corner(x1, y1, uv, color),
            self.corner(rect.x, y1, uv, color),
        ];
        self.vertices
            .extend([quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]);
    }

    /// A solid quad with the given corners (in order around it).
    pub fn quad(&mut self, cache: &GlyphCache, corners: [Vec2; 4], color: Color) {
        let uv = cache.solid_uv();
        let [a, b, c, d] = corners.map(|p| self.corner(p.x, p.y, uv, color));
        self.vertices.extend([a, b, c, a, c, d]);
    }

    /// Draws `text` at `px` pixels per em with the pen starting at `origin` on the baseline,
    /// turned by `angle` radians (clockwise on the screen) around `origin`; returns the width
    /// drawn. Only unturned text is snapped to whole pixels, to keep it crisp.
    pub fn text(
        &mut self,
        cache: &mut GlyphCache,
        origin: Vec2,
        angle: f32,
        px: u32,
        text: &str,
        color: Color,
    ) -> f32 {
        let upright = angle.abs() < f32::EPSILON;
        let (sin, cos) = angle.sin_cos();
        let to_screen = |local: Vec2| {
            origin + Vec2::new(local.x * cos - local.y * sin, local.x * sin + local.y * cos)
        };
        let mut pen = 0.0;
        for c in text.chars() {
            let Some(glyph) = cache.glyph(c, px) else {
                continue;
            };
            if glyph.size.x > 0.0 && glyph.size.y > 0.0 {
                let mut top_left = Vec2::new(pen + glyph.offset.x, glyph.offset.y);
                if upright {
                    top_left = (origin + top_left).round() - origin;
                }
                let size = glyph.size;
                let corners = [
                    top_left,
                    top_left + Vec2::new(size.x, 0.0),
                    top_left + size,
                    top_left + Vec2::new(0.0, size.y),
                ]
                .map(to_screen);
                let [u0, v0, u1, v1] = glyph.uv;
                let uvs = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
                let quad =
                    [0, 1, 2, 3].map(|i| self.corner(corners[i].x, corners[i].y, uvs[i], color));
                self.vertices
                    .extend([quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]);
            }
            pen += glyph.advance;
        }
        pen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::font::Font;

    const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

    fn cache() -> Option<GlyphCache> {
        Font::load_system().ok().map(GlyphCache::new)
    }

    #[test]
    fn each_visible_character_is_one_quad() {
        let Some(mut cache) = cache() else { return };
        let mut batch = TextBatch::new(Vec2::new(400.0, 200.0));
        let width = batch.text(&mut cache, Vec2::new(10.0, 50.0), 0.0, 20, "A B", WHITE);
        assert_eq!(batch.vertices().len(), 2 * 6, "the space draws nothing");
        let mut advance = |c| cache.glyph(c, 20).unwrap().advance;
        assert!((width - (advance('A') + advance(' ') + advance('B'))).abs() < 1e-3);
    }

    #[test]
    fn quads_sit_above_the_baseline_in_clip_space() {
        let Some(mut cache) = cache() else { return };
        let mut batch = TextBatch::new(Vec2::new(400.0, 200.0));
        batch.text(&mut cache, Vec2::new(0.0, 100.0), 0.0, 20, "H", WHITE);
        let ys: Vec<f32> = batch.vertices().iter().map(|v| v.position[1]).collect();
        // the baseline is the vertical middle (clip y = 0); a capital H rises above it
        assert!(ys.iter().copied().fold(f32::MIN, f32::max) > 0.05);
        assert!(ys.iter().copied().fold(f32::MAX, f32::min) > -0.05);
    }

    #[test]
    fn uploads_are_handed_over_once() {
        let Some(mut cache) = cache() else { return };
        let mut batch = TextBatch::new(Vec2::new(100.0, 100.0));
        batch.text(&mut cache, Vec2::ZERO, 0.0, 16, "AB", WHITE);
        batch.collect_uploads(&mut cache);
        assert_eq!(batch.uploads().len(), 3, "two glyphs and the solid square");
        batch.collect_uploads(&mut cache);
        assert_eq!(batch.uploads().len(), 3);
    }

    #[test]
    fn a_solid_rectangle_samples_the_solid_texel() {
        let Some(cache) = cache() else { return };
        let mut batch = TextBatch::new(Vec2::new(100.0, 100.0));
        let rect = Rect {
            x: 10.0,
            y: 10.0,
            w: 20.0,
            h: 5.0,
        };
        batch.rect(&cache, rect, WHITE);
        assert_eq!(batch.vertices().len(), 6);
        let bits = |uv: [f32; 2]| uv.map(f32::to_bits);
        let solid = bits(cache.solid_uv());
        assert!(batch.vertices().iter().all(|v| bits(v.uv) == solid));
    }

    #[test]
    fn turned_text_is_a_rotation_of_unturned_text_around_the_origin() {
        let Some(mut cache) = cache() else { return };
        let origin = Vec2::new(200.0, 100.0);
        let mut flat = TextBatch::new(Vec2::new(400.0, 200.0));
        let mut turned = TextBatch::new(Vec2::new(400.0, 200.0));
        flat.text(&mut cache, origin, 0.0, 20, "H", WHITE);
        turned.text(
            &mut cache,
            origin,
            std::f32::consts::FRAC_PI_2,
            20,
            "H",
            WHITE,
        );
        assert_eq!(flat.vertices().len(), turned.vertices().len());
        let to_px = |v: &TextVertex| {
            Vec2::new((v.position[0] + 1.0) * 200.0, (1.0 - v.position[1]) * 100.0)
        };
        for (a, b) in flat.vertices().iter().zip(turned.vertices()) {
            let (a, b) = (to_px(a) - origin, to_px(b) - origin);
            // a quarter turn clockwise on the screen: (x, y) -> (-y, x)
            assert!((Vec2::new(-a.y, a.x) - b).length() < 0.01, "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_free_quad_is_solid_and_has_six_vertices() {
        let Some(cache) = cache() else { return };
        let mut batch = TextBatch::new(Vec2::new(100.0, 100.0));
        batch.quad(
            &cache,
            [
                Vec2::ZERO,
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 5.0),
                Vec2::new(0.0, 5.0),
            ],
            WHITE,
        );
        assert_eq!(batch.vertices().len(), 6);
    }

    #[test]
    fn colours_are_premultiplied() {
        let Some(mut cache) = cache() else { return };
        let mut batch = TextBatch::new(Vec2::new(100.0, 100.0));
        batch.text(
            &mut cache,
            Vec2::new(0.0, 50.0),
            0.0,
            16,
            "I",
            [1.0, 0.5, 0.0, 0.5],
        );
        assert_eq!(batch.vertices()[0].color, [0.5, 0.25, 0.0, 0.5]);
    }
}
