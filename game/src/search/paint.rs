//! The search box: a panel at the top of the window with the typed text and the best matches.

use glam::Vec2;

use super::index::Entry;
use super::{MAX_RESULTS, SearchBox, kind_word};
use crate::text::atlas::GlyphCache;
use crate::text::batch::TextBatch;
use crate::theme::Theme;
use crate::ui::canvas::{Rect, rgba};

// Sizes at interface scale 2 (an ordinary display); everything scales with the interface.
const PANEL_WIDTH: f32 = 640.0;
const MARGIN_TOP: f32 = 24.0;
const PADDING: f32 = 12.0;
const INPUT_ROW: f32 = 34.0;
const RESULT_ROW: f32 = 28.0;
const INPUT_TEXT: f32 = 20.0;
const RESULT_TEXT: f32 = 17.0;
const PANEL_ALPHA: f32 = 0.95;

/// What the box shows besides the typed text.
pub struct Matches<'a> {
    /// The names are still being read from the archive.
    pub indexing: bool,
    pub entries: &'a [Entry],
}

/// The line shown for `entry`: its local name, and the English name if that differs.
#[must_use]
pub fn title(entry: &Entry) -> String {
    match &entry.names.english {
        Some(english) if *english != entry.names.local => {
            format!("{}  ({english})", entry.names.local)
        }
        _ => entry.names.local.clone(),
    }
}

/// The panel's rectangle in a window of `viewport` pixels, for `rows` result rows.
#[must_use]
pub fn panel(viewport: Vec2, scale: f32, rows: usize) -> Rect {
    let unit = scale / 2.0;
    let width = (PANEL_WIDTH * unit).min(viewport.x * 0.92);
    Rect {
        x: (viewport.x - width) / 2.0,
        y: MARGIN_TOP * unit,
        w: width,
        h: (INPUT_ROW + rows as f32 * RESULT_ROW + 2.0 * PADDING) * unit,
    }
}

fn pixels(base: f32, scale: f32) -> u32 {
    (base * scale / 2.0).round().max(1.0) as u32
}

/// Draws the box into `text` (nothing if it is closed).
pub fn paint(
    search: &SearchBox,
    matches: &Matches<'_>,
    cache: &mut GlyphCache,
    text: &mut TextBatch,
    viewport: Vec2,
    scale: f32,
    theme: &Theme,
) {
    if !search.open {
        return;
    }
    let unit = scale / 2.0;
    let rows = matches
        .entries
        .len()
        .min(MAX_RESULTS)
        .max(usize::from(!search.query.is_empty()));
    let area = panel(viewport, scale, rows);
    let ui = &theme.ui;
    let (ink, dim, accent) = (rgba(ui.text, 1.0), rgba(ui.dim, 1.0), rgba(ui.accent, 1.0));
    text.rect(cache, area, rgba(ui.panel, PANEL_ALPHA));
    text.rect(cache, Rect { h: 2.0, ..area }, accent);

    let left = area.x + PADDING * unit;
    let input_px = pixels(INPUT_TEXT, scale);
    let baseline = |top: f32, row: f32, px: u32| top + row * unit / 2.0 + px as f32 * 0.35;
    let top = area.y + PADDING * unit;
    let input_pen = Vec2::new(left, baseline(top, INPUT_ROW, input_px));
    let shown = if search.query.is_empty() {
        text.text(
            cache,
            input_pen,
            0.0,
            input_px,
            "Type a name: a place, street, river, park ...",
            dim,
        );
        0.0
    } else {
        text.text(cache, input_pen, 0.0, input_px, &search.query, ink)
    };
    // the caret
    let caret = Rect {
        x: left + shown + 2.0 * unit,
        y: top + 6.0 * unit,
        w: 2.0 * unit,
        h: (INPUT_ROW - 12.0) * unit,
    };
    text.rect(cache, caret, accent);

    let result_px = pixels(RESULT_TEXT, scale);
    let rows_top = top + INPUT_ROW * unit;
    if matches.entries.is_empty() && !search.query.is_empty() {
        let note = if matches.indexing {
            "Reading the names ..."
        } else {
            "Nothing found"
        };
        text.text(
            cache,
            Vec2::new(left, baseline(rows_top, RESULT_ROW, result_px)),
            0.0,
            result_px,
            note,
            dim,
        );
    }
    for (index, entry) in matches.entries.iter().take(MAX_RESULTS).enumerate() {
        let top_of_row = rows_top + index as f32 * RESULT_ROW * unit;
        if index == search.selected {
            text.rect(
                cache,
                Rect {
                    x: area.x + 4.0 * unit,
                    y: top_of_row,
                    w: area.w - 8.0 * unit,
                    h: RESULT_ROW * unit,
                },
                rgba(ui.accent, 0.22),
            );
        }
        let pen_y = baseline(top_of_row, RESULT_ROW, result_px);
        text.text(
            cache,
            Vec2::new(left, pen_y),
            0.0,
            result_px,
            &title(entry),
            ink,
        );
        let word = kind_word(entry.kind);
        let word_width = cache.ink(word, result_px).map_or(0.0, |ink| ink.right);
        text.text(
            cache,
            Vec2::new(area.x + area.w - PADDING * unit - word_width, pen_y),
            0.0,
            result_px,
            word,
            dim,
        );
    }
    text.collect_uploads(cache);
}

#[cfg(test)]
mod tests {
    use mapdata::{LonLat, Names, PlaceClass};
    use mapmesh::LabelKind;

    use super::*;
    use crate::text::font::Font;
    use crate::theme::ThemeId;

    fn entry(local: &str, english: Option<&str>) -> Entry {
        Entry {
            kind: LabelKind::Place(PlaceClass::City),
            names: Names {
                local: local.to_owned(),
                english: english.map(str::to_owned),
            },
            position: LonLat { lon: 0.0, lat: 0.0 },
            extent_deg: 0.0,
            outline: Vec::new(),
        }
    }

    fn run(search: &SearchBox, entries: &[Entry], indexing: bool) -> Option<TextBatch> {
        let font = Font::load_system().ok()?;
        let mut cache = GlyphCache::new(font);
        let viewport = Vec2::new(1280.0, 720.0);
        let mut text = TextBatch::new(viewport);
        let matches = Matches { indexing, entries };
        paint(
            search,
            &matches,
            &mut cache,
            &mut text,
            viewport,
            2.0,
            ThemeId::Command.theme(),
        );
        Some(text)
    }

    #[test]
    fn the_title_adds_the_english_name_only_when_it_differs() {
        assert_eq!(title(&entry("東京", Some("Tokyo"))), "東京  (Tokyo)");
        assert_eq!(title(&entry("Bremen", Some("Bremen"))), "Bremen");
        assert_eq!(title(&entry("Kyoto", None)), "Kyoto");
    }

    #[test]
    fn a_closed_box_draws_nothing() {
        let Some(text) = run(&SearchBox::default(), &[entry("A", None)], false) else {
            return;
        };
        assert_eq!(text.vertices(), []);
    }

    #[test]
    fn an_open_box_draws_more_with_more_results() {
        let mut search = SearchBox::default();
        search.open();
        search.type_text("a");
        let (Some(none), Some(two)) = (
            run(&search, &[], false),
            run(
                &search,
                &[entry("Ab", None), entry("Ac", Some("Ac-en"))],
                false,
            ),
        ) else {
            return;
        };
        assert!(two.vertices().len() > none.vertices().len());
    }

    #[test]
    fn the_panel_is_centred_and_never_wider_than_the_window() {
        let wide = panel(Vec2::new(1920.0, 1080.0), 2.0, 3);
        assert!((wide.x + wide.w / 2.0 - 960.0).abs() < 1e-3);
        let narrow = panel(Vec2::new(400.0, 600.0), 2.0, 3);
        assert!(narrow.w <= 400.0 * 0.92 + 1e-3 && narrow.x >= 0.0);
        assert!(
            panel(Vec2::new(1280.0, 720.0), 2.0, 5).h > panel(Vec2::new(1280.0, 720.0), 2.0, 1).h
        );
    }
}
