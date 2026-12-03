//! Screen furniture that is not part of the world: the info panel and the selection box.

use crate::draw::{DrawList, Item};
use crate::font;
use crate::geom::{Bounds, Point};
use crate::theme::Role;

pub const PANEL_WIDTH_PX: f32 = 420.0;
const PANEL_PADDING_PX: f32 = 12.0;
const TEXT_SCALE: u32 = 2;
const LINE_GAP_PX: f32 = 4.0;
const FPS_PADDING_PX: f32 = 6.0;
/// The height of the frame rate counter; the panel starts below it.
pub const FPS_HEIGHT_PX: f32 = 7.0 * TEXT_SCALE as f32 + 2.0 * FPS_PADDING_PX;

/// The frame rate in the top right corner: bright green text, nothing behind it. It is one item.
pub fn fps_counter(fps: u32, screen_width_px: f32) -> DrawList {
    let text = format!("fps: {fps}");
    let width = font::text_width(&text, TEXT_SCALE) as f32;
    vec![Item::Text { pos: Point::new(screen_width_px - width - FPS_PADDING_PX, FPS_PADDING_PX), text, role: Role::Fps, scale: TEXT_SCALE }]
}

/// A panel on the right edge of the screen, `top_px` from the top, with one line of text per entry.
pub fn panel(lines: &[String], screen_width_px: f32, top_px: f32) -> DrawList {
    if lines.is_empty() {
        return DrawList::new();
    }
    let line_height = font::text_height(TEXT_SCALE) as f32 + LINE_GAP_PX;
    let height = lines.len() as f32 * line_height - LINE_GAP_PX + 2.0 * PANEL_PADDING_PX;
    let x = screen_width_px - PANEL_WIDTH_PX;
    let mut list = vec![Item::Fill {
        points: rectangle(Bounds::new(x, top_px, PANEL_WIDTH_PX, height)),
        role: Role::Panel,
    }];
    list.extend(lines.iter().enumerate().map(|(i, line)| Item::Text {
        pos: Point::new(x + PANEL_PADDING_PX, top_px + PANEL_PADDING_PX + i as f32 * line_height),
        text: line.clone(),
        role: Role::PanelText,
        scale: TEXT_SCALE,
    }));
    list
}

/// The rectangle that is dragged with Shift held down.
pub fn selection_box(a: Point, b: Point) -> DrawList {
    let corners = rectangle(Bounds::enclosing(&[a, b]));
    vec![
        Item::Fill { points: corners.clone(), role: Role::SelectionBox },
        Item::Line { points: corners, role: Role::Selection, width_px: 1.0, closed: true },
    ]
}

fn rectangle(b: Bounds) -> Vec<Point> {
    b.to_polygon().points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_lines_no_panel() {
        assert!(panel(&[], 1000.0, 0.0).is_empty());
    }

    #[test]
    fn the_panel_sits_on_the_right_edge_and_holds_all_lines() {
        let lines = vec!["Title".to_string(), "Line two".to_string()];
        let list = panel(&lines, 1000.0, 30.0);
        assert_eq!(list.len(), 3);
        let Item::Fill { points, .. } = &list[0] else { panic!("no background") };
        assert_eq!(points[0], Point::new(1000.0 - PANEL_WIDTH_PX, 30.0));
        assert_eq!(points[1].x, 1000.0);
    }

    #[test]
    fn the_frame_rate_is_green_text_without_a_background_in_the_top_right_corner() {
        let list = fps_counter(60, 1000.0);
        assert_eq!(list.len(), 1, "just the text, no plate");
        let Item::Text { text, role, pos, .. } = &list[0] else { panic!("no text") };
        assert_eq!((text.as_str(), *role), ("fps: 60", Role::Fps));
        assert_eq!(crate::theme::color(Role::Fps), crate::theme::Color(0, 255, 0, 255));
        assert!(pos.y >= 0.0 && pos.x + font::text_width(text, TEXT_SCALE) as f32 <= 1000.0);
    }

    #[test]
    fn there_is_a_single_space_after_the_colon_and_the_right_edge_stays_put() {
        let edge = |fps| {
            let list = fps_counter(fps, 1000.0);
            let Item::Text { text, pos, .. } = &list[0] else { panic!("no text") };
            assert!(text.starts_with("fps: ") && !text.starts_with("fps:  "), "{text:?}");
            pos.x + font::text_width(text, TEXT_SCALE) as f32
        };
        assert_eq!(edge(5), edge(144));
        assert_eq!(fps_counter(5, 1000.0).iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).next(), Some("fps: 5"));
    }

    #[test]
    fn the_longest_info_line_fits_the_panel() {
        let longest = "x".repeat(33);
        let text_right = PANEL_PADDING_PX + font::text_width(&longest, TEXT_SCALE) as f32;
        assert!(text_right <= PANEL_WIDTH_PX);
    }

    #[test]
    fn the_selection_box_works_in_any_drag_direction() {
        let list = selection_box(Point::new(50.0, 80.0), Point::new(10.0, 20.0));
        let Item::Fill { points, .. } = &list[0] else { panic!("no fill") };
        assert_eq!((points[0], points[2]), (Point::new(10.0, 20.0), Point::new(50.0, 80.0)));
    }
}
