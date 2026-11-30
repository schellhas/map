//! Paints a draw list into an image with a software rasteriser (`tiny-skia`). Both the window and
//! the PNG export use it, so what the tests see is what the player sees.

use crate::draw::{DrawList, Item};
use crate::font;
use crate::geom::Point;
use crate::theme::{self, Role};
use tiny_skia::{
    Color as SkColor, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};

/// Shapes up to this many pixels wide are painted without smoothing their edges.
const TINY_PX: f32 = 20.0;

/// Paints the list on the ground colour. Returns `None` for an image without pixels.
pub fn render(list: &DrawList, width_px: u32, height_px: u32) -> Option<Pixmap> {
    let mut image = Pixmap::new(width_px, height_px)?;
    image.fill(sk_color(Role::Ground));
    let mut rest = list.as_slice();
    while let Some(first) = rest.first() {
        let run = run_length(rest, first);
        paint(&mut image, &rest[..run]);
        rest = &rest[run..];
    }
    Some(image)
}

/// How many items from the start of `items` can be painted as one: the same kind, role and line
/// width. Opaque shapes of the same colour look the same painted together or one by one, but
/// together they are much cheaper to paint. Text and see-through shapes are painted singly.
fn run_length(items: &[Item], first: &Item) -> usize {
    if theme::color(first.role()).3 != 255 {
        return 1;
    }
    let same = |item: &&Item| match (first, item) {
        (Item::Fill { role: a, points: pa }, Item::Fill { role: b, points: pb }) => a == b && is_tiny(pa) == is_tiny(pb),
        (Item::Line { role: a, width_px: wa, closed: ca, .. }, Item::Line { role: b, width_px: wb, closed: cb, .. }) => a == b && wa == wb && ca == cb,
        _ => false,
    };
    items.iter().take_while(same).count().max(1)
}

/// Paints items that `run_length` says belong together.
fn paint(image: &mut Pixmap, run: &[Item]) {
    let mut paint = Paint::default();
    paint.set_color(sk_color(run[0].role()));
    paint.anti_alias = true;
    match &run[0] {
        Item::Fill { points, .. } => {
            paint.anti_alias = !is_tiny(points);
            let mut builder = PathBuilder::new();
            for item in run {
                if let Item::Fill { points, .. } = item {
                    add_subpath(&mut builder, points, true);
                }
            }
            if let Some(path) = builder.finish() {
                image.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        Item::Line { width_px, closed, .. } => {
            let mut builder = PathBuilder::new();
            for item in run {
                if let Item::Line { points, .. } = item {
                    add_subpath(&mut builder, points, *closed);
                }
            }
            if let Some(path) = builder.finish() {
                let stroke = Stroke { width: *width_px, line_cap: LineCap::Round, line_join: LineJoin::Miter, ..Stroke::default() };
                image.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        Item::Text { pos, text, scale, .. } => {
            // Font pixels are whole squares: no anti-aliasing keeps the letters sharp.
            paint.anti_alias = false;
            let size = *scale as f32;
            for (x, y) in font::text_pixels(text) {
                if let Some(square) = Rect::from_xywh(pos.x + x as f32 * size, pos.y + y as f32 * size, size, size) {
                    image.fill_rect(square, &paint, Transform::identity(), None);
                }
            }
        }
    }
}

/// A box of a few pixels: smoothing its edges costs more than it shows, so it is painted without.
fn is_tiny(points: &[Point]) -> bool {
    let b = crate::geom::Bounds::enclosing(points);
    points.len() <= 4 && b.width().max(b.height()) <= TINY_PX
}

fn add_subpath(builder: &mut PathBuilder, points: &[Point], closed: bool) {
    let Some((first, rest)) = points.split_first() else { return };
    builder.move_to(first.x, first.y);
    for p in rest {
        builder.line_to(p.x, p.y);
    }
    if closed {
        builder.close();
    }
}

fn sk_color(role: Role) -> SkColor {
    let theme::Color(r, g, b, a) = theme::color(role);
    SkColor::from_rgba8(r, g, b, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{GreenKind, Usage};

    fn pixel(image: &Pixmap, x: u32, y: u32) -> [u8; 3] {
        let p = image.pixel(x, y).expect("pixel in image");
        [p.red(), p.green(), p.blue()]
    }

    fn square(x: f32, y: f32, size: f32) -> Vec<Point> {
        vec![
            Point::new(x, y),
            Point::new(x + size, y),
            Point::new(x + size, y + size),
            Point::new(x, y + size),
        ]
    }

    #[test]
    fn an_empty_list_is_the_ground_colour() {
        let image = render(&DrawList::new(), 8, 8).unwrap();
        let theme::Color(r, g, b, _) = theme::color(Role::Ground);
        assert_eq!(pixel(&image, 4, 4), [r, g, b]);
    }

    #[test]
    fn a_filled_square_covers_its_pixels_only() {
        let role = Role::Green(GreenKind::Meadow);
        let list = vec![Item::Fill { points: square(2.0, 2.0, 4.0), role }];
        let image = render(&list, 10, 10).unwrap();
        let theme::Color(r, g, b, _) = theme::color(role);
        assert_eq!(pixel(&image, 4, 4), [r, g, b]);
        assert_ne!(pixel(&image, 8, 8), [r, g, b]);
    }

    #[test]
    fn later_items_are_painted_over_earlier_ones() {
        let list = vec![
            Item::Fill { points: square(0.0, 0.0, 10.0), role: Role::Green(GreenKind::Meadow) },
            Item::Fill { points: square(0.0, 0.0, 10.0), role: Role::Building(Usage::Housing) },
        ];
        let image = render(&list, 10, 10).unwrap();
        let theme::Color(r, g, b, _) = theme::color(Role::Building(Usage::Housing));
        assert_eq!(pixel(&image, 5, 5), [r, g, b]);
    }

    #[test]
    fn a_line_has_its_width() {
        let list = vec![Item::Line {
            points: vec![Point::new(0.0, 10.0), Point::new(20.0, 10.0)],
            role: Role::Water,
            width_px: 6.0,
            closed: false,
        }];
        let image = render(&list, 20, 20).unwrap();
        let theme::Color(r, g, b, _) = theme::color(Role::Water);
        assert_eq!(pixel(&image, 10, 8), [r, g, b]);
        assert_ne!(pixel(&image, 10, 2), [r, g, b]);
    }

    #[test]
    fn text_is_painted_in_whole_font_pixels() {
        let role = Role::PanelText;
        let list = vec![Item::Text { pos: Point::new(2.0, 2.0), text: "I".to_string(), role, scale: 2 }];
        let image = render(&list, 20, 20).unwrap();
        let theme::Color(r, g, b, _) = theme::color(role);
        // The top bar of the letter I is the three middle font pixels of the first row.
        assert_eq!(pixel(&image, 2 + 2 * 2, 2), [r, g, b]);
        assert_ne!(pixel(&image, 2, 2), [r, g, b]);
    }

    #[test]
    fn a_closed_line_connects_the_end_to_the_start() {
        let points = vec![Point::new(2.0, 2.0), Point::new(18.0, 2.0), Point::new(18.0, 18.0), Point::new(2.0, 18.0)];
        let line = |closed| vec![Item::Line { points: points.clone(), role: Role::Selection, width_px: 2.0, closed }];
        let theme::Color(r, g, b, _) = theme::color(Role::Selection);
        assert_eq!(pixel(&render(&line(true), 20, 20).unwrap(), 2, 10), [r, g, b]);
        assert_ne!(pixel(&render(&line(false), 20, 20).unwrap(), 2, 10), [r, g, b]);
    }

    #[test]
    fn an_image_without_pixels_is_refused() {
        assert!(render(&DrawList::new(), 0, 10).is_none());
    }
}
