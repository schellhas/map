//! A screen with a title at the top and a list of buttons below it: the main menu and the
//! settings are both one. Pure code like the rest of the game: it decides the layout, the
//! highlighted entry and which entry a position belongs to, and makes a draw list. The window
//! only forwards the mouse and the keyboard.

use crate::draw::{DrawList, Item};
use crate::font;
use crate::geom::{Bounds, Point};
use crate::theme::Role;

/// The title is this many times bigger than the text of the entries.
const TITLE_TO_TEXT: u32 = 3;
/// Sizes are multiples of the text scale `t` (screen pixels per font pixel).
const BUTTON_HEIGHT_T: f32 = 15.0;
const GAP_T: f32 = 4.0;
/// Space between the title and the first entry.
const TITLE_GAP_T: f32 = 14.0;
/// Space above the title, as a share of the screen height.
const TOP_SHARE: f32 = 0.1;
const SIDE_MARGIN_PX: f32 = 20.0;
const MAX_TEXT_SCALE: u32 = 4;

/// Where everything is on a screen of a given size.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Screen pixels per font pixel of an entry; the title uses `TITLE_TO_TEXT` times as many.
    pub text_scale: u32,
    pub title: Point,
    pub buttons: Vec<Bounds>,
}

impl Layout {
    /// The biggest text size at which the title and the buttons fit the width and everything fits
    /// the height. `button_width_t` is the width of a button in text scales.
    pub fn new(width_px: f32, height_px: f32, title: &str, rows: usize, button_width_t: f32) -> Self {
        let title_width = |t: u32| font::text_width(title, t * TITLE_TO_TEXT) as f32;
        let total_height = |t: f32| TOP_SHARE * height_px + 7.0 * t * TITLE_TO_TEXT as f32 + TITLE_GAP_T * t + rows as f32 * (BUTTON_HEIGHT_T + GAP_T) * t;
        let fits = |t: u32| {
            let widest = title_width(t).max(button_width_t * t as f32);
            widest + 2.0 * SIDE_MARGIN_PX <= width_px && total_height(t as f32) <= height_px
        };
        let t = (1..=MAX_TEXT_SCALE).rev().find(|&t| fits(t)).unwrap_or(1);
        let unit = t as f32;
        let title_at = Point::new((width_px - title_width(t)) / 2.0, TOP_SHARE * height_px);
        let first_y = title_at.y + 7.0 * unit * TITLE_TO_TEXT as f32 + TITLE_GAP_T * unit;
        let (w, h) = (button_width_t * unit, BUTTON_HEIGHT_T * unit);
        let buttons = (0..rows).map(|i| Bounds::new((width_px - w) / 2.0, first_y + i as f32 * (h + GAP_T * unit), w, h)).collect();
        Self { text_scale: t, title: title_at, buttons }
    }
}

pub struct List {
    title: String,
    labels: Vec<String>,
    button_width_t: f32,
    layout: Layout,
    width_px: f32,
    height_px: f32,
    highlighted: usize,
}

impl List {
    pub fn new(title: &str, labels: Vec<String>, button_width_t: f32, width_px: f32, height_px: f32) -> Self {
        let layout = Layout::new(width_px, height_px, title, labels.len(), button_width_t);
        Self { title: title.to_string(), labels, button_width_t, layout, width_px, height_px, highlighted: 0 }
    }

    pub fn resize(&mut self, width_px: f32, height_px: f32) {
        self.layout = Layout::new(width_px, height_px, &self.title, self.labels.len(), self.button_width_t);
        (self.width_px, self.height_px) = (width_px, height_px);
    }

    /// Changes the text of the entries (not their number).
    pub fn set_labels(&mut self, labels: Vec<String>) {
        debug_assert_eq!(labels.len(), self.labels.len());
        self.labels = labels;
    }

    pub fn highlighted(&self) -> usize {
        self.highlighted
    }

    pub fn highlight(&mut self, index: usize) {
        self.highlighted = index.min(self.labels.len().saturating_sub(1));
    }

    /// The entry under a screen position.
    pub fn index_at(&self, p: Point) -> Option<usize> {
        self.layout.buttons.iter().position(|b| b.contains(p))
    }

    /// The mouse moved: the entry under it (if any) is highlighted. True if that changed something.
    pub fn hover(&mut self, p: Point) -> bool {
        match self.index_at(p) {
            Some(i) if i != self.highlighted => {
                self.highlighted = i;
                true
            }
            _ => false,
        }
    }

    pub fn up(&mut self) {
        self.highlighted = (self.highlighted + self.labels.len() - 1) % self.labels.len();
    }

    pub fn down(&mut self) {
        self.highlighted = (self.highlighted + 1) % self.labels.len();
    }

    /// The middle of an entry's button.
    pub fn center_of(&self, index: usize) -> Point {
        self.layout.buttons[index].center()
    }

    pub fn draw(&self) -> DrawList {
        let t = self.layout.text_scale;
        let mut list = vec![Item::Text { pos: self.layout.title, text: self.title.clone(), role: Role::Title, scale: t * TITLE_TO_TEXT }];
        for (i, (label, bounds)) in self.labels.iter().zip(&self.layout.buttons).enumerate() {
            let role = if i == self.highlighted { Role::ButtonActive } else { Role::Button };
            list.push(Item::Fill { points: bounds.to_polygon().points, role });
            let (w, h) = (font::text_width(label, t) as f32, font::text_height(t) as f32);
            let pos = Point::new(bounds.min.x + (bounds.width() - w) / 2.0, bounds.min.y + (bounds.height() - h) / 2.0);
            list.push(Item::Text { pos, text: label.clone(), role: Role::PanelText, scale: t });
        }
        list
    }

    /// The lower edge of the last button (where something can be written below the list).
    pub fn bottom(&self) -> f32 {
        self.layout.buttons.last().map_or(self.layout.title.y, |b| b.max.y)
    }

    /// The text scale that the list is drawn in.
    pub fn text_scale(&self) -> u32 {
        self.layout.text_scale
    }

    pub fn size(&self) -> (f32, f32) {
        (self.width_px, self.height_px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(f32, f32); 6] = [(1920.0, 1080.0), (1280.0, 800.0), (800.0, 600.0), (640.0, 480.0), (400.0, 300.0), (1000.0, 200.0)];
    const TITLE: &str = "Oberbefehlshaber";

    fn labels(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("Entry {i}")).collect()
    }

    fn list(width: f32, height: f32) -> List {
        List::new(TITLE, labels(6), 120.0, width, height)
    }

    #[test]
    fn the_title_is_centred_at_the_top_and_the_entries_are_centred_below_it() {
        for (w, h) in SIZES {
            let layout = Layout::new(w, h, TITLE, 6, 120.0);
            let title_w = font::text_width(TITLE, layout.text_scale * TITLE_TO_TEXT) as f32;
            assert!((layout.title.x + title_w / 2.0 - w / 2.0).abs() < 0.01, "{w}x{h}");
            assert!(layout.title.y < h / 4.0);
            for b in &layout.buttons {
                assert!((b.center().x - w / 2.0).abs() < 0.01 && b.min.y > layout.title.y, "{w}x{h}");
            }
        }
    }

    #[test]
    fn entries_are_stacked_equally_without_overlap() {
        let layout = Layout::new(1280.0, 800.0, TITLE, 6, 120.0);
        assert_eq!(layout.buttons.len(), 6);
        for pair in layout.buttons.windows(2) {
            assert!(pair[1].min.y > pair[0].max.y, "a gap between entries");
            assert_eq!(pair[0].width(), pair[1].width());
            assert_eq!(pair[0].height(), pair[1].height());
        }
    }

    #[test]
    fn everything_fits_on_the_screen_when_the_screen_is_big_enough() {
        for (w, h) in [(1920.0, 1080.0), (1280.0, 800.0), (800.0, 600.0), (640.0, 480.0), (400.0, 300.0)] {
            for rows in [6, 7] {
                let layout = Layout::new(w, h, TITLE, rows, 120.0);
                let title_w = font::text_width(TITLE, layout.text_scale * TITLE_TO_TEXT) as f32;
                assert!(layout.title.x >= 0.0 && layout.title.x + title_w <= w, "{w}x{h}: title");
                assert!(layout.buttons.iter().all(|b| b.min.x >= 0.0 && b.max.x <= w && b.min.y >= 0.0 && b.max.y <= h), "{w}x{h}: {rows} entries");
            }
        }
    }

    #[test]
    fn wide_buttons_make_the_text_smaller_on_a_narrow_screen() {
        let narrow = Layout::new(700.0, 900.0, "Settings", 6, 120.0);
        let wide = Layout::new(700.0, 900.0, "Settings", 6, 200.0);
        assert!(wide.text_scale < narrow.text_scale);
        assert!(wide.buttons.iter().all(|b| b.max.x <= 700.0));
    }

    #[test]
    fn a_big_screen_gets_big_text_and_a_small_one_small_text() {
        assert!(Layout::new(1920.0, 1080.0, TITLE, 6, 120.0).text_scale > Layout::new(400.0, 300.0, TITLE, 6, 120.0).text_scale);
    }

    #[test]
    fn the_mouse_highlights_the_entry_under_it_and_only_reports_changes() {
        let mut list = list(1280.0, 800.0);
        let third = list.center_of(2);
        assert!(list.hover(third));
        assert_eq!(list.highlighted(), 2);
        assert!(!list.hover(third), "nothing changed");
        assert!(!list.hover(Point::new(1.0, 1.0)), "off the entries the highlight stays");
        assert_eq!(list.highlighted(), 2);
        assert_eq!(list.index_at(third), Some(2));
        assert_eq!(list.index_at(Point::new(1.0, 1.0)), None);
    }

    #[test]
    fn the_arrow_keys_move_the_highlight_and_wrap_round() {
        let mut list = list(1280.0, 800.0);
        list.up();
        assert_eq!(list.highlighted(), 5);
        list.down();
        assert_eq!(list.highlighted(), 0);
        list.down();
        assert_eq!(list.highlighted(), 1);
        list.highlight(99);
        assert_eq!(list.highlighted(), 5, "never past the last entry");
    }

    #[test]
    fn a_resize_keeps_the_highlight_and_moves_the_entries() {
        let mut list = list(1280.0, 800.0);
        list.down();
        list.resize(640.0, 480.0);
        assert_eq!(list.highlighted(), 1);
        assert_eq!(list.layout, Layout::new(640.0, 480.0, TITLE, 6, 120.0));
        assert_eq!(list.size(), (640.0, 480.0));
    }

    #[test]
    fn the_picture_has_the_title_every_entry_and_one_active_button() {
        let list = list(1280.0, 800.0);
        let picture = list.draw();
        let texts: Vec<&str> = picture.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect();
        assert_eq!(texts[0], TITLE);
        assert_eq!(&texts[1..], ["Entry 0", "Entry 1", "Entry 2", "Entry 3", "Entry 4", "Entry 5"]);
        assert_eq!(picture.iter().filter(|i| i.role() == Role::ButtonActive).count(), 1);
        assert_eq!(picture.iter().filter(|i| i.role() == Role::Button).count(), 5);
    }

    #[test]
    fn changed_labels_are_drawn() {
        let mut list = list(1280.0, 800.0);
        list.set_labels((0..6).map(|i| format!("Other {i}")).collect());
        assert!(list.draw().iter().any(|i| matches!(i, Item::Text { text, .. } if text == "Other 3")));
    }

    #[test]
    fn the_text_of_an_entry_sits_in_the_middle_of_its_button() {
        let list = list(1280.0, 800.0);
        let picture = list.draw();
        let Item::Text { pos, text, scale, .. } = &picture[2] else { panic!("no text") };
        let button = list.layout.buttons[0];
        let w = font::text_width(text, *scale) as f32;
        assert!((pos.x + w / 2.0 - button.center().x).abs() < 0.01);
        assert!((pos.y + font::text_height(*scale) as f32 / 2.0 - button.center().y).abs() < 0.01);
    }
}
