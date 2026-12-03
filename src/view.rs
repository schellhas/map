//! The 2D camera: where the world is on the screen.

use crate::geom::{Bounds, Point};
use crate::world::AreaLevel;

const MIN_SCALE: f32 = 0.02;
const MAX_SCALE: f32 = 40.0;
/// Below this scale (pixels per metre) cities are shown, from here to `WARD_SCALE` districts, then wards.
const DISTRICT_SCALE: f32 = 0.2;
const WARD_SCALE: f32 = 0.5;
const MIN_SHOWN_M: f32 = 120.0;
const SHOWN_FILL: f32 = 0.66;

/// Maps world metres to screen pixels. `center` is the world point in the middle of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: Point,
    /// Pixels per metre.
    pub scale: f32,
    pub width_px: f32,
    pub height_px: f32,
    /// The centre of the view cannot leave this area, so the map cannot be lost.
    pub limits: Bounds,
}

impl View {
    /// A view that shows all of `bounds`.
    pub fn fit(bounds: Bounds, width_px: f32, height_px: f32) -> Self {
        let scale = (width_px / bounds.width()).min(height_px / bounds.height());
        Self { center: bounds.center(), scale, width_px, height_px, limits: bounds }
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
        self.keep_in_limits();
    }

    /// Zooms by `factor` so that the world point under `screen` stays under it.
    pub fn zoom_at(&mut self, screen: Point, factor: f32) {
        let anchor = self.to_world(screen);
        self.scale = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        let moved = self.to_world(screen);
        self.center.x += anchor.x - moved.x;
        self.center.y += anchor.y - moved.y;
        self.keep_in_limits();
    }

    /// Centres `area` and zooms so that it fills about two thirds of the screen. Tiny areas (a
    /// single station) are shown with a minimum size around them.
    pub fn show(&mut self, area: Bounds) {
        let (w, h) = (area.width().max(MIN_SHOWN_M), area.height().max(MIN_SHOWN_M));
        let fit = (self.width_px / w).min(self.height_px / h) * SHOWN_FILL;
        self.scale = fit.clamp(MIN_SCALE, MAX_SCALE);
        self.center = area.center();
        self.keep_in_limits();
    }

    /// Zooms and moves so that all of `bounds` is seen in `region` of the screen (filling `fill`, a
    /// share of 0 to 1, of it), with the middle of the map in the middle of the region. The centre
    /// of the view may then lie anywhere: the limits are the map, which the centre is kept in.
    pub fn fit_in(&mut self, bounds: Bounds, region: Bounds, fill: f32) {
        let scale = ((region.width() / bounds.width()).min(region.height() / bounds.height()) * fill).clamp(MIN_SCALE, MAX_SCALE);
        let screen_middle = Point::new(self.width_px / 2.0, self.height_px / 2.0);
        self.scale = scale;
        self.limits = bounds;
        self.center = Point::new(bounds.center().x + (screen_middle.x - region.center().x) / scale, bounds.center().y + (screen_middle.y - region.center().y) / scale);
    }

    fn keep_in_limits(&mut self) {
        self.center.x = self.center.x.clamp(self.limits.min.x, self.limits.max.x);
        self.center.y = self.center.y.clamp(self.limits.min.y, self.limits.max.y);
    }

    /// Which named areas are shown (and picked) at this zoom: cities far out, wards close up.
    pub fn area_level(&self) -> AreaLevel {
        if self.scale < DISTRICT_SCALE {
            AreaLevel::City
        } else if self.scale < WARD_SCALE {
            AreaLevel::District
        } else {
            AreaLevel::Ward
        }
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
    fn show_centres_and_fits_an_area() {
        let mut v = view();
        let area = Bounds::new(1000.0, 1000.0, 400.0, 200.0);
        v.show(area);
        assert_near(v.center, area.center());
        let on_screen = v.to_screen(area.max);
        assert!(on_screen.x < v.width_px && on_screen.y < v.height_px);
        v.show(Bounds::new(5.0, 5.0, 0.0, 0.0));
        assert!(v.scale.is_finite() && v.scale <= MAX_SCALE);
    }

    #[test]
    fn the_area_level_follows_the_zoom() {
        let mut v = view();
        v.scale = 0.05;
        assert_eq!(v.area_level(), AreaLevel::City);
        v.scale = 0.3;
        assert_eq!(v.area_level(), AreaLevel::District);
        v.scale = 2.0;
        assert_eq!(v.area_level(), AreaLevel::Ward);
    }

    #[test]
    fn the_view_cannot_leave_the_map() {
        let mut v = view();
        v.pan(-1e7, 1e7);
        assert_eq!(v.center, Point::new(4000.0, 0.0));
        v.zoom_at(Point::new(0.0, 0.0), 2.0);
        assert!(v.limits.contains(v.center));
    }

    #[test]
    fn a_map_is_fitted_into_a_part_of_the_screen() {
        let mut v = view();
        let region = Bounds::new(300.0, 0.0, 500.0, 600.0);
        let map = Bounds::new(0.0, 0.0, 1000.0, 500.0);
        v.fit_in(map, region, 0.9);
        let (a, b) = (v.to_screen(map.min), v.to_screen(map.max));
        assert!(a.x >= region.min.x && b.x <= region.max.x && a.y >= 0.0 && b.y <= 600.0);
        assert!(((a.x + b.x) / 2.0 - region.center().x).abs() < 0.01 && ((a.y + b.y) / 2.0 - region.center().y).abs() < 0.01);
        assert!(((b.x - a.x) / region.width() - 0.9).abs() < 0.01, "it is as wide as asked for");
        assert_eq!(v.limits, map);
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
