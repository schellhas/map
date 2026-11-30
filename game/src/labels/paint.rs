//! Drawing the placed labels: a plate that fits the ink exactly, a marker for places, the name
//! (turned along roads and rivers), and a coloured border on what is selected.

use glam::Vec2;

use super::placement::{Layout, Placed, marker_radius};
use super::selection::SelectionSet;
use crate::text::atlas::GlyphCache;
use crate::text::batch::TextBatch;
use crate::theme::Theme;
use crate::ui::canvas::{Rect, rgba};
use mapmesh::Role;

/// Opacity of the plate behind a name.
const PLATE_ALPHA: f32 = 0.88;
/// Thickness of the border of a selected label, in pixels.
const BORDER: f32 = 1.0;

/// A line of `BORDER` thickness from `a` to `b`, as a quad.
fn edge(a: Vec2, b: Vec2) -> [Vec2; 4] {
    let normal = (b - a).perp().normalize_or_zero() * (BORDER / 2.0);
    [a + normal, b + normal, b - normal, a - normal]
}

/// Adds plate, border, marker and text of every label in `placed` to `text`, in that order.
pub fn paint(
    placed: &[Placed<'_>],
    selected: &SelectionSet,
    cache: &mut GlyphCache,
    text: &mut TextBatch,
    theme: &Theme,
) {
    let plate_color = rgba(theme.ui.panel, PLATE_ALPHA);
    let ink = rgba(theme.ui.text, 1.0);
    let marker = rgba(theme.ui.accent, 1.0);
    let highlight = rgba(theme.color(Role::Highlight), 1.0);
    for label in placed {
        let corners = label.plate.corners();
        text.quad(cache, corners, plate_color);
        if selected.contains(label.label) {
            for i in 0..4 {
                text.quad(cache, edge(corners[i], corners[(i + 1) % 4]), highlight);
            }
        }
        if label.layout == Layout::Marker {
            let radius = marker_radius(label.px);
            text.rect(
                cache,
                Rect {
                    x: label.anchor.x - radius,
                    y: label.anchor.y - radius,
                    w: radius * 2.0,
                    h: radius * 2.0,
                },
                marker,
            );
        }
        text.text(
            cache,
            label.plate.origin,
            label.plate.angle,
            label.px,
            label.text,
            ink,
        );
    }
    text.collect_uploads(cache);
}

#[cfg(test)]
mod tests {
    use mapdata::{LonLat, Names, PlaceClass};
    use mapmesh::{Label, LabelKind};

    use super::*;
    use crate::labels::placement::Plate;
    use crate::labels::selection::Selection;
    use crate::text::atlas::Ink;
    use crate::text::font::Font;
    use crate::theme::ThemeId;

    fn label(kind: LabelKind) -> Label {
        Label {
            kind,
            names: Names {
                local: "I".to_owned(),
                english: None,
            },
            anchor: Some(LonLat { lon: 0.0, lat: 0.0 }),
            along: None,
            outline: Vec::new(),
        }
    }

    fn placed(label: &Label, layout: Layout) -> Placed<'_> {
        Placed {
            label,
            text: "I",
            px: 20,
            layout,
            anchor: Vec2::new(300.0, 300.0),
            plate: Plate {
                origin: Vec2::new(310.0, 304.0),
                angle: 0.0,
                ink: Ink {
                    left: 0.0,
                    top: -14.0,
                    right: 4.0,
                    bottom: 0.0,
                },
            },
        }
    }

    fn run(placed: &[Placed<'_>], selected: &SelectionSet) -> Option<TextBatch> {
        let font = Font::load_system().ok()?;
        let mut cache = GlyphCache::new(font);
        let mut text = TextBatch::new(Vec2::new(800.0, 600.0));
        paint(
            placed,
            selected,
            &mut cache,
            &mut text,
            ThemeId::Atlas.theme(),
        );
        Some(text)
    }

    #[test]
    fn a_place_draws_plate_marker_and_text() {
        let place = label(LabelKind::Place(PlaceClass::City));
        let Some(text) = run(&[placed(&place, Layout::Marker)], &SelectionSet::default()) else {
            return;
        };
        assert_eq!(text.vertices().len(), 3 * 6, "plate, marker and one glyph");
    }

    #[test]
    fn other_labels_have_no_marker() {
        let lake = label(LabelKind::Lake);
        let Some(text) = run(&[placed(&lake, Layout::Centered)], &SelectionSet::default()) else {
            return;
        };
        assert_eq!(text.vertices().len(), 2 * 6, "plate and one glyph");
    }

    #[test]
    fn a_selected_label_gets_a_four_sided_border_between_plate_and_text() {
        let lake = label(LabelKind::Lake);
        let mut selection = SelectionSet::default();
        selection.add(Selection::of(&lake));
        let Some(text) = run(&[placed(&lake, Layout::Centered)], &selection) else {
            return;
        };
        assert_eq!(text.vertices().len(), (1 + 4 + 1) * 6);
        let mut other = SelectionSet::default();
        other.add(Selection::of(&label(LabelKind::River)));
        let Some(text) = run(&[placed(&lake, Layout::Centered)], &other) else {
            return;
        };
        assert_eq!(
            text.vertices().len(),
            2 * 6,
            "someone else's selection draws no border"
        );
    }

    #[test]
    fn nothing_placed_draws_nothing() {
        let Some(text) = run(&[], &SelectionSet::default()) else {
            return;
        };
        assert_eq!(text.vertices(), []);
    }

    #[test]
    fn an_edge_is_a_one_pixel_wide_strip() {
        let [a, b, c, d] = edge(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        assert!(
            ((a - d).length() - BORDER).abs() < 1e-5 && ((b - c).length() - BORDER).abs() < 1e-5
        );
        assert!(((b - a).length() - 10.0).abs() < 1e-5);
    }
}
