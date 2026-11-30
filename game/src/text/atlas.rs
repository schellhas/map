//! A glyph cache backed by a texture atlas: characters are rasterised on first use, packed into
//! a big single-channel texture, and looked up by `(character, pixel size)`.

use std::collections::HashMap;

use glam::Vec2;

use super::font::Font;

/// Side of the (square) atlas texture in pixels.
pub const ATLAS_SIZE: u32 = 2048;
/// Empty pixels around each glyph so that filtering never samples a neighbour.
const PADDING: u32 = 1;
/// The atlas is emptied (at the start of a frame) once it is this full.
const RESET_FILL: f32 = 0.85;

/// Packs rectangles into rows ("shelves") of the atlas.
#[derive(Debug)]
pub struct ShelfPacker {
    size: u32,
    /// `(y, height, used width)` of each row.
    shelves: Vec<(u32, u32, u32)>,
    next_y: u32,
}

impl ShelfPacker {
    #[must_use]
    pub fn new(size: u32) -> Self {
        Self {
            size,
            shelves: Vec::new(),
            next_y: 0,
        }
    }

    /// Reserves a `width` x `height` rectangle and returns its top-left corner.
    pub fn pack(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        if width > self.size || height > self.size {
            return None;
        }
        for (y, shelf_height, used) in &mut self.shelves {
            if height <= *shelf_height && *used + width <= self.size {
                let x = *used;
                *used += width;
                return Some((x, *y));
            }
        }
        if self.next_y + height > self.size {
            return None;
        }
        let y = self.next_y;
        self.shelves.push((y, height, width));
        self.next_y += height;
        Some((0, y))
    }

    /// How much of the height is taken (0..=1).
    #[must_use]
    pub fn fill(&self) -> f32 {
        self.next_y as f32 / self.size as f32
    }

    pub fn reset(&mut self) {
        self.shelves.clear();
        self.next_y = 0;
    }
}

/// A glyph's bitmap to be copied into the atlas texture at `(x, y)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphUpload {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
}

/// Where a glyph is in the atlas and how to place it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphEntry {
    /// Texture coordinates of the bitmap: `[u0, v0, u1, v1]`.
    pub uv: [f32; 4],
    pub size: Vec2,
    /// Offset of the bitmap's top-left corner from the pen position on the baseline.
    pub offset: Vec2,
    pub advance: f32,
}

/// The area covered by the ink of a text, relative to the pen's start on the baseline (y grows
/// downwards).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Ink {
    #[must_use]
    pub fn centre(&self) -> Vec2 {
        Vec2::new(
            f32::midpoint(self.left, self.right),
            f32::midpoint(self.top, self.bottom),
        )
    }
}

pub struct GlyphCache {
    font: Font,
    packer: ShelfPacker,
    entries: HashMap<(char, u32), Option<GlyphEntry>>,
    pending: Vec<GlyphUpload>,
    /// Texture coordinates of a fully covered texel, for solid rectangles.
    solid: [f32; 2],
}

/// Side of the fully covered square reserved in the atlas.
const SOLID_SIZE: u32 = 2;

impl GlyphCache {
    #[must_use]
    pub fn new(font: Font) -> Self {
        let mut cache = Self {
            font,
            packer: ShelfPacker::new(ATLAS_SIZE),
            entries: HashMap::new(),
            pending: Vec::new(),
            solid: [0.0; 2],
        };
        cache.reserve_solid();
        cache
    }

    /// Reserves the fully covered square that solid rectangles sample.
    fn reserve_solid(&mut self) {
        let size = SOLID_SIZE + 2 * PADDING;
        let (x, y) = self
            .packer
            .pack(size, size)
            .expect("an empty atlas has room for a few texels");
        let (x, y) = (x + PADDING, y + PADDING);
        self.pending.push(GlyphUpload {
            x,
            y,
            width: SOLID_SIZE,
            height: SOLID_SIZE,
            coverage: vec![u8::MAX; (SOLID_SIZE * SOLID_SIZE) as usize],
        });
        let centre = |value: u32| (value as f32 + SOLID_SIZE as f32 / 2.0) / ATLAS_SIZE as f32;
        self.solid = [centre(x), centre(y)];
    }

    /// Texture coordinates that sample full coverage.
    #[must_use]
    pub fn solid_uv(&self) -> [f32; 2] {
        self.solid
    }

    /// Call before laying out a frame: empties a nearly full atlas. Glyphs used by the previous
    /// frame are rasterised again on demand.
    pub fn begin_frame(&mut self) {
        if self.packer.fill() > RESET_FILL {
            self.packer.reset();
            self.entries.clear();
            self.pending.clear();
            self.reserve_solid();
        }
    }

    /// The glyph for `c` at `px` pixels per em; `None` if the font lacks it or the atlas is full.
    pub fn glyph(&mut self, c: char, px: u32) -> Option<GlyphEntry> {
        if let Some(entry) = self.entries.get(&(c, px)) {
            return *entry;
        }
        let entry = self.rasterize(c, px);
        self.entries.insert((c, px), entry);
        entry
    }

    fn rasterize(&mut self, c: char, px: u32) -> Option<GlyphEntry> {
        let size = px as f32;
        let bitmap = self.font.rasterize(c, size)?;
        let advance = self.font.advance(c, size);
        let (x, y) = if bitmap.width == 0 || bitmap.height == 0 {
            (0, 0)
        } else {
            let (x, y) = self
                .packer
                .pack(bitmap.width + 2 * PADDING, bitmap.height + 2 * PADDING)?;
            let (x, y) = (x + PADDING, y + PADDING);
            self.pending.push(GlyphUpload {
                x,
                y,
                width: bitmap.width,
                height: bitmap.height,
                coverage: bitmap.coverage,
            });
            (x, y)
        };
        let to_uv = |value: u32| value as f32 / ATLAS_SIZE as f32;
        Some(GlyphEntry {
            uv: [
                to_uv(x),
                to_uv(y),
                to_uv(x + bitmap.width),
                to_uv(y + bitmap.height),
            ],
            size: Vec2::new(bitmap.width as f32, bitmap.height as f32),
            offset: Vec2::new(bitmap.left as f32, bitmap.top as f32),
            advance,
        })
    }

    /// The box around everything `text` draws at `px` pixels per em; `None` if nothing is drawn.
    pub fn ink(&mut self, text: &str, px: u32) -> Option<Ink> {
        let mut pen = 0.0;
        let mut ink: Option<Ink> = None;
        for c in text.chars() {
            let Some(glyph) = self.glyph(c, px) else {
                continue;
            };
            if glyph.size.x > 0.0 && glyph.size.y > 0.0 {
                let (left, top) = (pen + glyph.offset.x, glyph.offset.y);
                let (right, bottom) = (left + glyph.size.x, top + glyph.size.y);
                ink = Some(ink.map_or(
                    Ink {
                        left,
                        top,
                        right,
                        bottom,
                    },
                    |i| Ink {
                        left: i.left.min(left),
                        top: i.top.min(top),
                        right: i.right.max(right),
                        bottom: i.bottom.max(bottom),
                    },
                ));
            }
            pen += glyph.advance;
        }
        ink
    }

    /// The bitmaps rasterised since the last call, to be copied into the texture.
    pub fn take_uploads(&mut self) -> Vec<GlyphUpload> {
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_fill_a_row_then_start_the_next() {
        let mut packer = ShelfPacker::new(100);
        assert_eq!(packer.pack(60, 10), Some((0, 0)));
        assert_eq!(
            packer.pack(30, 8),
            Some((60, 0)),
            "fits beside it in the same row"
        );
        assert_eq!(packer.pack(50, 10), Some((0, 10)), "no room left: next row");
        assert_eq!(packer.pack(40, 10), Some((50, 10)));
    }

    #[test]
    fn a_rectangle_taller_than_its_row_opens_a_new_one() {
        let mut packer = ShelfPacker::new(100);
        packer.pack(10, 10);
        assert_eq!(packer.pack(10, 20), Some((0, 10)));
    }

    #[test]
    fn a_full_atlas_and_oversized_rectangles_are_refused() {
        let mut packer = ShelfPacker::new(20);
        assert_eq!(packer.pack(21, 5), None);
        assert!(packer.pack(20, 10).is_some() && packer.pack(20, 10).is_some());
        assert_eq!(packer.pack(1, 1), None);
        assert!((packer.fill() - 1.0).abs() < 1e-6);
        packer.reset();
        assert_eq!(packer.pack(5, 5), Some((0, 0)));
    }

    fn cache() -> Option<GlyphCache> {
        Font::load_system().ok().map(GlyphCache::new)
    }

    #[test]
    fn a_glyph_is_rasterised_once_and_uploaded_once() {
        let Some(mut cache) = cache() else { return };
        cache.take_uploads(); // the solid square
        let first = cache.glyph('A', 16).unwrap();
        let second = cache.glyph('A', 16).unwrap();
        assert_eq!(first, second);
        let uploads = cache.take_uploads();
        assert_eq!(uploads.len(), 1);
        assert_eq!(
            uploads[0].coverage.len() as u32,
            uploads[0].width * uploads[0].height
        );
        assert_eq!(cache.take_uploads(), []);
        cache.glyph('A', 24).unwrap();
        assert_eq!(
            cache.take_uploads().len(),
            1,
            "another size is another glyph"
        );
    }

    #[test]
    fn texture_coordinates_point_into_the_atlas() {
        let Some(mut cache) = cache() else { return };
        let entry = cache.glyph('g', 20).unwrap();
        let [u0, v0, u1, v1] = entry.uv;
        assert!(0.0 <= u0 && u0 < u1 && u1 <= 1.0 && 0.0 <= v0 && v0 < v1 && v1 <= 1.0);
        assert!((entry.size.x - (u1 - u0) * ATLAS_SIZE as f32).abs() < 1e-3);
    }

    #[test]
    fn the_solid_square_is_fully_covered_and_inside_the_atlas() {
        let Some(mut cache) = cache() else { return };
        let [u, v] = cache.solid_uv();
        assert!(0.0 < u && u < 1.0 && 0.0 < v && v < 1.0);
        let uploads = cache.take_uploads();
        assert_eq!(uploads.len(), 1);
        assert!(uploads[0].coverage.iter().all(|&c| c == u8::MAX));
        let texel = |value: f32| (value * ATLAS_SIZE as f32) as u32;
        assert!(texel(u) >= uploads[0].x && texel(u) < uploads[0].x + uploads[0].width);
        assert!(texel(v) >= uploads[0].y && texel(v) < uploads[0].y + uploads[0].height);
    }

    #[test]
    fn the_ink_box_wraps_exactly_the_drawn_glyphs() {
        let Some(mut cache) = cache() else { return };
        assert_eq!(cache.ink("", 20), None);
        assert_eq!(cache.ink("  ", 20), None, "spaces have no ink");
        let one = cache.ink("H", 20).unwrap();
        assert!(one.left >= 0.0 && one.right > one.left && one.top < 0.0 && one.bottom >= 0.0);
        let two = cache.ink("HH", 20).unwrap();
        let advance = cache.glyph('H', 20).unwrap().advance;
        assert!((two.right - one.right - advance).abs() < 1e-3);
        assert!((two.top - one.top).abs() < 1e-6, "same height");
        let tall = cache.ink("Hg", 20).unwrap();
        assert!(tall.bottom > one.bottom, "the descender of g reaches lower");
    }

    #[test]
    fn a_nearly_full_atlas_is_emptied_at_the_start_of_a_frame() {
        let Some(mut cache) = cache() else { return };
        cache.glyph('A', 16).unwrap();
        cache
            .packer
            .pack(ATLAS_SIZE, (ATLAS_SIZE as f32 * 0.9) as u32);
        cache.begin_frame();
        assert!(cache.packer.fill() < 0.01);
        assert_eq!(cache.take_uploads().len(), 1, "only the solid square again");
        cache.glyph('A', 16).unwrap();
        assert_eq!(
            cache.take_uploads().len(),
            1,
            "rasterised again after the reset"
        );
    }
}
