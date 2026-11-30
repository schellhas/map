//! The 2D camera: where the world is on the screen.

use crate::geom::{Bounds, Point};

const MIN_SCALE: f32 = 0.02;
const MAX_SCALE: f32 = 40.0;

/// Maps world metres to screen pixels. `center` is the world point in the middle of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: Point,
    /// Pixels per metre.
    pub scale: f32,
    pub width_px: f32,
    pub height_px: f32,
}

impl View {
    /// A view that shows all of `bounds`.
    pub fn fit(bounds: Bounds, width_px: f32, height_px: f32) -> Self {
        let scale = (width_px / bounds.width()).min(height_px / bounds.height());
        Self { center: bounds.center(), scale, width_px, height_px }
    }

    pub fn to_screen(&self, p: Point) -> Point {
        Point::new(
            (p.x - self.center.x) * self.scale + self.width_px / 2.0,
            (p.y - self.center.y) * self.scale + self.height_px / 2.0,
        )
    }

    pub fn to_world(&self, p: Point) -> Point {
        Point::new(
            (p.x - self.width_px / 2.0) / self.scale + self.center.x,
            (p.y - self.height_px / 2.0) / self.scale + self.center.y,
        )
    }

    /// Drags the world by a screen distance.
    pub fn pan(&mut self, dx_px: f32, dy_px: f32) {
        self.center.x -= dx_px / self.scale;
        self.center.y -= dy_px / self.scale;
    }

    /// Zooms by `factor` so that the world point under `screen` stays under it.
    pub fn zoom_at(&mut self, screen: Point, factor: f32) {
        let anchor = self.to_world(screen);
        self.scale = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        let moved = self.to_world(screen);
        self.center.x += anchor.x - moved.x;
        self.center.y += anchor.y - moved.y;
    }

    /// The part of the world that is on the screen.
    pub fn visible(&self) -> Bounds {
        Bounds {
            min: self.to_world(Point::new(0.0, 0.0)),
            max: self.to_world(Point::new(self.width_px, self.height_px)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-2;

    fn view() -> View {
        View::fit(Bounds::new(0.0, 0.0, 4000.0, 3000.0), 800.0, 600.0)
    }

    fn assert_near(a: Point, b: Point) {
        assert!(a.distance(b) < EPS, "{a:?} is not near {b:?}");
    }

    #[test]
    fn fit_shows_the_whole_map() {
        let v = view();
        assert!((v.scale - 0.2).abs() < 1e-6);
        assert_near(v.to_screen(Point::new(0.0, 0.0)), Point::new(0.0, 0.0));
        assert_near(v.to_screen(Point::new(4000.0, 3000.0)), Point::new(800.0, 600.0));
    }

    #[test]
    fn screen_and_world_round_trip() {
        let mut v = view();
        v.pan(37.0, -12.0);
        v.zoom_at(Point::new(100.0, 200.0), 3.0);
        let p = Point::new(1234.0, 567.0);
        assert_near(v.to_world(v.to_screen(p)), p);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut v = view();
        let cursor = Point::new(300.0, 120.0);
        let before = v.to_world(cursor);
        v.zoom_at(cursor, 4.0);
        assert_near(v.to_world(cursor), before);
    }

    #[test]
    fn panning_follows_the_mouse() {
        let mut v = view();
        let p = Point::new(1000.0, 1000.0);
        let before = v.to_screen(p);
        v.pan(25.0, -10.0);
        assert_near(v.to_screen(p), Point::new(before.x + 25.0, before.y - 10.0));
    }

    #[test]
    fn zoom_is_limited() {
        let mut v = view();
        v.zoom_at(Point::new(0.0, 0.0), 1e6);
        assert_eq!(v.scale, MAX_SCALE);
        v.zoom_at(Point::new(0.0, 0.0), 1e-9);
        assert_eq!(v.scale, MIN_SCALE);
    }
}
