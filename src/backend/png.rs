//! Headless backend: paints a draw list into an image with a software rasteriser, no window needed.

use crate::draw::{DrawList, Item};
use crate::geom::Point;
use crate::theme::{self, Role};
use std::path::Path;
use tiny_skia::{
    Color as SkColor, FillRule, LineCap, LineJoin, Paint, Path as SkPath, PathBuilder, Pixmap, Stroke,
    Transform,
};

/// Paints the list on the ground colour. Returns `None` for an image without pixels.
pub fn render(list: &DrawList, width_px: u32, height_px: u32) -> Option<Pixmap> {
    let mut image = Pixmap::new(width_px, height_px)?;
    image.fill(sk_color(Role::Ground));
    for item in list {
        paint(&mut image, item);
    }
    Some(image)
}

/// Renders the list and writes it as a PNG file.
pub fn save(list: &DrawList, width_px: u32, height_px: u32, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let image = render(list, width_px, height_px).ok_or("the image needs at least one pixel")?;
    image.save_png(path)?;
    Ok(())
}

fn paint(image: &mut Pixmap, item: &Item) {
    let mut paint = Paint::default();
    paint.set_color(sk_color(item.role()));
    paint.anti_alias = true;
    match item {
        Item::Fill { points, .. } => {
            if let Some(path) = path(points, true) {
                image.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        Item::Line { points, width_px, .. } => {
            if let Some(path) = path(points, false) {
                let stroke = Stroke {
                    width: *width_px,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                image.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }
}

fn path(points: &[Point], closed: bool) -> Option<SkPath> {
    let (first, rest) = points.split_first()?;
    let mut builder = PathBuilder::new();
    builder.move_to(first.x, first.y);
    for p in rest {
        builder.line_to(p.x, p.y);
    }
    if closed {
        builder.close();
    }
    builder.finish()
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
            role: Role::River,
            width_px: 6.0,
        }];
        let image = render(&list, 20, 20).unwrap();
        let theme::Color(r, g, b, _) = theme::color(Role::River);
        assert_eq!(pixel(&image, 10, 8), [r, g, b]);
        assert_ne!(pixel(&image, 10, 2), [r, g, b]);
    }

    #[test]
    fn an_image_without_pixels_is_refused() {
        assert!(render(&DrawList::new(), 0, 10).is_none());
    }
}
