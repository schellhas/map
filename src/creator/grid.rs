//! The grid of the manual map creator: the sizes the player can choose, snapping a point to the
//! grid, and which grid lines to draw. Pure code.

use crate::geom::Point;

/// The sizes of the grid the player can choose, in metres (as asked for: 1, 2, 4, 8, 10, 16, 20, 30,
/// 32, 40, 50, 60, 64, 70, 80, 90, 100, 128, 256, 512).
pub const SIZES_M: [u32; 20] = [1, 2, 4, 8, 10, 16, 20, 30, 32, 40, 50, 60, 64, 70, 80, 90, 100, 128, 256, 512];

/// The index in `SIZES_M` that a new editor starts with (20 m).
pub const DEFAULT_SIZE_INDEX: usize = 6;

/// Grid lines closer together than this on the screen are not drawn one by one (the grid would be a
/// grey haze): every second, fourth ... line is drawn instead.
pub const MIN_LINE_SPACING_PX: f32 = 8.0;

/// The point of the grid with squares of `size_m` that is nearest to `p`.
pub fn snap(p: Point, size_m: f32) -> Point {
    Point::new((p.x / size_m).round() * size_m, (p.y / size_m).round() * size_m)
}

/// The distance between drawn grid lines, in metres: `size_m` times a power of two, as small as
/// possible but with at least `MIN_LINE_SPACING_PX` between lines on the screen at `scale` (pixels
/// per metre). Because it is a multiple of the size, every drawn line is a line of the grid.
pub fn draw_step(size_m: f32, scale: f32) -> f32 {
    let mut step = size_m;
    while step * scale < MIN_LINE_SPACING_PX {
        step *= 2.0;
    }
    step
}

/// The multiples of `step` between `from` and `to` (both included if they are multiples).
pub fn lines(from: f32, to: f32, step: f32) -> Vec<f32> {
    let first = (from / step).ceil() as i64;
    let last = (to / step).floor() as i64;
    (first..=last).map(|i| i as f32 * step).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sizes_are_exactly_the_asked_for_ones_in_ascending_order() {
        assert_eq!(SIZES_M, [1, 2, 4, 8, 10, 16, 20, 30, 32, 40, 50, 60, 64, 70, 80, 90, 100, 128, 256, 512]);
        assert!(SIZES_M.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(SIZES_M[DEFAULT_SIZE_INDEX], 20);
    }

    #[test]
    fn a_point_snaps_to_the_nearest_grid_point() {
        assert_eq!(snap(Point::new(13.0, 27.0), 10.0), Point::new(10.0, 30.0));
        assert_eq!(snap(Point::new(4.9, 5.1), 10.0), Point::new(0.0, 10.0));
        assert_eq!(snap(Point::new(-13.0, -27.0), 10.0), Point::new(-10.0, -30.0));
        assert_eq!(snap(Point::new(0.4, 0.6), 1.0), Point::new(0.0, 1.0));
        assert_eq!(snap(Point::new(300.0, 200.0), 512.0), Point::new(512.0, 0.0));
    }

    #[test]
    fn snapping_twice_changes_nothing_and_a_point_on_the_grid_stays() {
        for size in SIZES_M {
            let size = size as f32;
            for p in [Point::new(123.4, 567.8), Point::new(-33.3, 0.1), Point::new(1000.0, -2000.0)] {
                let once = snap(p, size);
                assert_eq!(snap(once, size), once);
                assert!((once.x - p.x).abs() <= size / 2.0 + 1e-3 && (once.y - p.y).abs() <= size / 2.0 + 1e-3, "size {size}");
                assert!((once.x / size).fract().abs() < 1e-4 && (once.y / size).fract().abs() < 1e-4);
            }
        }
    }

    #[test]
    fn the_drawn_lines_are_not_closer_than_the_minimum_and_are_lines_of_the_grid() {
        for size in SIZES_M {
            for scale in [0.02, 0.1, 0.5, 2.0, 10.0] {
                let step = draw_step(size as f32, scale);
                assert!(step * scale >= MIN_LINE_SPACING_PX, "size {size} scale {scale}");
                let ratio = step / size as f32;
                assert!(ratio >= 1.0 && (ratio.log2().fract()).abs() < 1e-4, "a power of two times the size: {ratio}");
            }
        }
        assert_eq!(draw_step(20.0, 10.0), 20.0, "close up every line is drawn");
        assert_eq!(draw_step(1.0, 1.0), 8.0, "far out only every eighth");
    }

    #[test]
    fn lines_are_the_multiples_of_the_step_inside_the_range() {
        assert_eq!(lines(0.0, 50.0, 20.0), [0.0, 20.0, 40.0]);
        assert_eq!(lines(-25.0, 25.0, 10.0), [-20.0, -10.0, 0.0, 10.0, 20.0]);
        assert_eq!(lines(1.0, 9.0, 10.0), Vec::<f32>::new());
        assert_eq!(lines(10.0, 10.0, 10.0), [10.0]);
    }
}
