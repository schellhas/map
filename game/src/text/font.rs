//! Loading a font and rasterising single characters.

use std::path::Path;

use ab_glyph::{Font as _, FontVec, GlyphId, PxScale, ScaleFont, point};
use anyhow::{Context, Result, bail};

/// Fonts looked for on the system, best first: `(path, index in the collection)`. Noto Sans CJK
/// covers Latin, Japanese, Chinese and Korean; collection index 0 is its Japanese variant.
const SYSTEM_FONTS: [(&str, u32); 4] = [
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
];

/// A character rendered as coverage values (0..=255), with its placement relative to the pen
/// position on the baseline (y grows downwards).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphBitmap {
    pub width: u32,
    pub height: u32,
    /// Offset of the bitmap's top-left corner from the pen position, in pixels.
    pub left: i32,
    pub top: i32,
    pub coverage: Vec<u8>,
}

pub struct Font(FontVec);

impl Font {
    /// The best font found on the system.
    ///
    /// # Errors
    /// Fails if none of the known font files exists.
    pub fn load_system() -> Result<Self> {
        for (path, index) in SYSTEM_FONTS {
            if Path::new(path).exists() {
                return Self::from_file(Path::new(path), index);
            }
        }
        bail!("no font found (looked for Noto Sans CJK and DejaVu Sans in /usr/share/fonts)")
    }

    /// Loads face `index` of the font file at `path`.
    ///
    /// # Errors
    /// Fails if the file cannot be read or is not a font.
    pub fn from_file(path: &Path, index: u32) -> Result<Self> {
        let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let font = FontVec::try_from_vec_and_index(data, index)
            .with_context(|| format!("{} is not a usable font", path.display()))?;
        Ok(Self(font))
    }

    fn glyph_id(&self, c: char) -> Option<GlyphId> {
        let id = self.0.glyph_id(c);
        (id.0 != 0).then_some(id)
    }

    /// Horizontal distance to the next character at `px` pixels per em.
    #[must_use]
    pub fn advance(&self, c: char, px: f32) -> f32 {
        self.glyph_id(c)
            .map_or(0.0, |id| self.0.as_scaled(PxScale::from(px)).h_advance(id))
    }

    /// `c` at `px` pixels per em; `None` if the font lacks it. Characters without ink (spaces)
    /// give an empty bitmap.
    #[must_use]
    pub fn rasterize(&self, c: char, px: f32) -> Option<GlyphBitmap> {
        let id = self.glyph_id(c)?;
        let glyph = id.with_scale_and_position(PxScale::from(px), point(0.0, 0.0));
        let Some(outlined) = self.0.outline_glyph(glyph) else {
            return Some(GlyphBitmap {
                width: 0,
                height: 0,
                left: 0,
                top: 0,
                coverage: Vec::new(),
            });
        };
        let bounds = outlined.px_bounds();
        let (width, height) = (bounds.width().ceil() as u32, bounds.height().ceil() as u32);
        let mut coverage = vec![0u8; (width * height) as usize];
        outlined.draw(|x, y, value| {
            if x < width && y < height {
                coverage[(y * width + x) as usize] = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        Some(GlyphBitmap {
            width,
            height,
            left: bounds.min.x.floor() as i32,
            top: bounds.min.y.floor() as i32,
            coverage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system font, or `None` on a machine without one (the test is then skipped).
    fn font() -> Option<Font> {
        Font::load_system().ok()
    }

    #[test]
    fn a_missing_file_is_a_clear_error() {
        let error = Font::from_file(Path::new("/nonexistent/font.ttf"), 0)
            .err()
            .unwrap();
        assert!(format!("{error:#}").contains("/nonexistent/font.ttf"));
    }

    #[test]
    fn latin_letters_have_ink_above_the_baseline() {
        let Some(font) = font() else { return };
        let a = font.rasterize('A', 20.0).unwrap();
        assert!(a.width > 5 && a.height > 8, "{a:?}");
        assert!(a.top < 0, "the letter sits above the baseline: {a:?}");
        assert!(a.coverage.iter().any(|&c| c > 200));
        assert!(font.advance('A', 20.0) > 8.0);
    }

    #[test]
    fn a_space_has_an_advance_but_no_ink() {
        let Some(font) = font() else { return };
        let space = font.rasterize(' ', 20.0).unwrap();
        assert_eq!((space.width, space.height), (0, 0));
        assert!(font.advance(' ', 20.0) > 2.0);
    }

    #[test]
    fn characters_the_font_lacks_are_skipped() {
        let Some(font) = font() else { return };
        assert!(font.rasterize('\u{10FFFF}', 20.0).is_none());
    }

    #[test]
    fn larger_sizes_give_larger_bitmaps() {
        let Some(font) = font() else { return };
        let small = font.rasterize('M', 12.0).unwrap();
        let large = font.rasterize('M', 36.0).unwrap();
        assert!(large.width > 2 * small.width && large.height > 2 * small.height);
    }

    #[test]
    fn japanese_is_covered_when_the_cjk_font_is_installed() {
        let Some(font) = font() else { return };
        if let Some(kanji) = font.rasterize('東', 24.0) {
            assert!(kanji.coverage.iter().filter(|&&c| c > 128).count() > 50);
        }
    }
}
