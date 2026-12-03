//! The second font: DejaVu Sans Mono, a vector font, painted from glyph outlines. It uses the
//! same character grid as the pixel font (every character is `font::ADVANCE` font pixels wide and
//! `font::GLYPH_HEIGHT` high), so text takes the same room in both and no layout has to change.

use crate::font::{ADVANCE, GLYPH_HEIGHT};
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use std::collections::HashMap;
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// The font file is part of the program (see `assets/fonts/LICENSE-DejaVu.txt`).
const FONT_BYTES: &[u8] = include_bytes!("../../assets/fonts/DejaVuSansMono.ttf");
/// The size of the font's em square per font pixel, chosen so that capital letters are as high as
/// those of the pixel font (`GLYPH_HEIGHT` rows).
const EM_PER_FONT_PIXEL: f32 = 9.6;

/// The coverage of one character, as a small picture.
pub struct Glyph {
    /// Distance of the left edge of the picture from where the character is placed.
    pub left: i32,
    /// Distance of the top edge of the picture from the baseline (negative: above it).
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// How much of every pixel the letter covers, 0 to 255, row by row.
    pub coverage: Vec<u8>,
}

pub struct MonoFont {
    font: FontRef<'static>,
    cache: HashMap<(char, u32), Option<Glyph>>,
}

impl MonoFont {
    pub fn new() -> Self {
        Self { font: FontRef::try_from_slice(FONT_BYTES).expect("the built-in font file is a valid font"), cache: HashMap::new() }
    }

    fn px_scale(&self, scale: u32) -> PxScale {
        let em_px = EM_PER_FONT_PIXEL * scale as f32;
        // `PxScale` is the height of the font from its lowest to its highest point, not the em.
        let per_em = self.font.height_unscaled() / self.font.units_per_em().unwrap_or(1.0);
        PxScale::from(em_px * per_em)
    }

    /// The glyph of `c` at a size of `scale` screen pixels per font pixel (made once, then kept).
    /// `None` for characters that have no outline, like the space.
    pub fn glyph(&mut self, c: char, scale: u32) -> Option<&Glyph> {
        if !self.cache.contains_key(&(c, scale)) {
            let glyph = self.rasterise(c, scale);
            self.cache.insert((c, scale), glyph);
        }
        self.cache[&(c, scale)].as_ref()
    }

    fn rasterise(&self, c: char, scale: u32) -> Option<Glyph> {
        let outlined = self.font.outline_glyph(self.font.glyph_id(c).with_scale_and_position(self.px_scale(scale), point(0.0, 0.0)))?;
        let bounds = outlined.px_bounds();
        let (width, height) = (bounds.width().ceil() as u32, bounds.height().ceil() as u32);
        let mut coverage = vec![0u8; (width * height) as usize];
        outlined.draw(|x, y, c| {
            if x < width && y < height {
                coverage[(y * width + x) as usize] = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        Some(Glyph { left: bounds.min.x.floor() as i32, top: bounds.min.y.floor() as i32, width, height, coverage })
    }

    /// How far a character is moved right so that it stands in the middle of its cell.
    fn centring(&self, scale: u32) -> f32 {
        let advance = self.font.as_scaled(self.px_scale(scale)).h_advance(self.font.glyph_id('M'));
        ((ADVANCE as u32 * scale) as f32 - advance) / 2.0
    }

    /// Paints `text` with its top left corner at (`x`, `y`) in the colour `rgba`.
    pub fn paint(&mut self, image: &mut Pixmap, x: f32, y: f32, text: &str, scale: u32, rgba: [u8; 4]) {
        let centring = self.centring(scale);
        let baseline = y + (GLYPH_HEIGHT as u32 * scale) as f32;
        for (i, c) in text.chars().enumerate() {
            let pen = x + (i as u32 * ADVANCE as u32 * scale) as f32 + centring;
            let Some(glyph) = self.glyph(c, scale) else { continue };
            for row in 0..glyph.height {
                for col in 0..glyph.width {
                    let coverage = glyph.coverage[(row * glyph.width + col) as usize];
                    if coverage > 0 {
                        let (px, py) = ((pen.round() as i32) + glyph.left + col as i32, (baseline.round() as i32) + glyph.top + row as i32);
                        blend(image, px, py, rgba, coverage);
                    }
                }
            }
        }
    }
}

impl Default for MonoFont {
    fn default() -> Self {
        Self::new()
    }
}

/// Lays a colour over one pixel, as strongly as `coverage` (and the colour's own alpha) says.
fn blend(image: &mut Pixmap, x: i32, y: i32, [r, g, b, a]: [u8; 4], coverage: u8) {
    let (width, height) = (image.width() as i32, image.height() as i32);
    if x < 0 || y < 0 || x >= width || y >= height {
        return;
    }
    let alpha = u32::from(a) * u32::from(coverage) / 255;
    let at = (y * width + x) as usize;
    let below = image.pixels()[at];
    let mix = |over: u8, under: u8| ((u32::from(over) * alpha + u32::from(under) * (255 - alpha)) / 255) as u8;
    // The picture holds premultiplied colours; it is opaque, so this is the same as plain ones.
    let (red, green, blue) = (mix(r, below.red()), mix(g, below.green()), mix(b, below.blue()));
    if let Some(pixel) = PremultipliedColorU8::from_rgba(red, green, blue, below.alpha().max(alpha as u8)) {
        image.pixels_mut()[at] = pixel;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [u8; 4] = [255, 255, 255, 255];

    fn blank() -> Pixmap {
        let mut image = Pixmap::new(200, 60).unwrap();
        image.fill(tiny_skia::Color::BLACK);
        image
    }

    fn lit(image: &Pixmap) -> Vec<(u32, u32)> {
        (0..image.height()).flat_map(|y| (0..image.width()).map(move |x| (x, y))).filter(|&(x, y)| image.pixel(x, y).is_some_and(|p| p.red() > 0)).collect()
    }

    #[test]
    fn the_font_file_loads_and_letters_have_pixels_but_a_space_has_none() {
        let mut font = MonoFont::new();
        assert!(font.glyph('A', 2).is_some_and(|g| g.coverage.iter().any(|&c| c > 200)));
        assert!(font.glyph(' ', 2).is_none());
    }

    #[test]
    fn capital_letters_are_as_high_as_in_the_pixel_font() {
        for scale in [1, 2, 4] {
            let mut font = MonoFont::new();
            let g = font.glyph('H', scale).unwrap();
            let rows = g.height as f32 / scale as f32;
            assert!((rows - GLYPH_HEIGHT as f32).abs() <= 1.5, "scale {scale}: {rows} rows");
            assert!(g.top < 0 && g.top + g.height as i32 <= 1, "a capital sits on the baseline");
        }
    }

    #[test]
    fn letters_with_tails_reach_below_the_baseline() {
        let mut font = MonoFont::new();
        let p = font.glyph('p', 3).unwrap();
        assert!(p.top + p.height as i32 > 3, "the tail of a p hangs below the baseline");
    }

    #[test]
    fn text_is_painted_where_it_is_asked_to_be_and_each_character_takes_one_cell() {
        let mut font = MonoFont::new();
        let (mut one, mut two) = (blank(), blank());
        font.paint(&mut one, 10.0, 10.0, "I", 2, WHITE);
        font.paint(&mut two, 10.0, 10.0, "II", 2, WHITE);
        let first = lit(&one);
        assert!(!first.is_empty() && first.iter().all(|&(x, y)| (10..10 + 14).contains(&x) && (8..40).contains(&y)));
        let second_only: Vec<_> = lit(&two).into_iter().filter(|p| !first.contains(p)).collect();
        let shift = second_only.iter().map(|p| p.0).min().unwrap() as i32 - first.iter().map(|p| p.0).min().unwrap() as i32;
        assert!((shift - (ADVANCE as i32 * 2)).abs() <= 1, "the second I is one cell to the right: {shift}");
    }

    #[test]
    fn the_colour_is_blended_by_coverage_and_alpha() {
        let mut image = blank();
        blend(&mut image, 1, 1, [200, 100, 0, 255], 255);
        let p = image.pixel(1, 1).unwrap();
        assert_eq!((p.red(), p.green(), p.blue()), (200, 100, 0));
        blend(&mut image, 2, 2, [200, 100, 0, 255], 128);
        let p = image.pixel(2, 2).unwrap();
        assert!((98..=102).contains(&p.red()) && (48..=52).contains(&p.green()));
        blend(&mut image, 3, 3, [200, 100, 0, 128], 255);
        assert!((98..=102).contains(&image.pixel(3, 3).unwrap().red()));
        blend(&mut image, -1, 5, WHITE, 255);
        blend(&mut image, 500, 5, WHITE, 255);
    }

    #[test]
    fn glyphs_are_made_once() {
        let mut font = MonoFont::new();
        font.glyph('a', 2);
        font.glyph('a', 2);
        font.glyph('a', 3);
        assert_eq!(font.cache.len(), 2);
    }
}
