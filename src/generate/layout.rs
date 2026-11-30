//! The street layout of a city: rings and spokes, bent by noise so that nothing looks ruled.
//!
//! A city has a centre, `rings` concentric rings and `spokes` radial roads. A place is addressed by
//! `(u, v)`: `u` runs from 0 (the centre) to `rings` (the outer ring), `v` runs around the city
//! from 0 to `spokes`. Whole numbers are the ring and spoke lines. Everything that belongs to the
//! city (streets, ward and district outlines, building positions) is computed through `at`, so
//! all of it bends the same way and borders always match exactly.

use super::noise::Noise;
use crate::geom::{path_length, Point};
use crate::rng::Rng;
use std::f32::consts::TAU;

/// Samples per spoke along a ring, and per ring along a spoke. Both divide 1 exactly, so that the
/// border of a ward and the border of its neighbour use the very same points.
const V_STEP: f32 = 0.125;
const U_STEP: f32 = 0.25;

/// The big, slow bend of the rings and the small, quick windings of the streets.
const COARSE_WARP_M: f32 = 95.0;
const COARSE_WAVELENGTH_M: f32 = 800.0;
const FINE_WARP_M: f32 = 14.0;
const FINE_WAVELENGTH_M: f32 = 170.0;
/// How much a spoke may leave its even position, in spoke widths.
const SPOKE_JITTER: f32 = 0.18;
/// How far the spokes may twist away from straight, in radians, at the edge of the city.
const TWIST_RAD: f32 = 0.09;
/// How far a city may reach out further in one direction than in another, as a share of its radius.
const RADIAL_VARIATION: f32 = 0.2;

pub struct Layout {
    center: Point,
    radii: Vec<f32>,
    /// The angle of every spoke, in radians. Spoke 0 points north.
    angles: Vec<f32>,
    noise: Noise,
}

impl Layout {
    /// `radii` are the ring radii from the centre (first entry 0) to the outer edge in metres.
    pub fn new(rng: &mut Rng, center: Point, radii: &[f32], spokes: usize, noise: Noise) -> Self {
        let north = -TAU / 4.0;
        let angles = (0..spokes)
            .map(|j| {
                let jitter = if j == 0 { 0.0 } else { rng.range(-SPOKE_JITTER, SPOKE_JITTER) };
                north + TAU * (j as f32 + jitter) / spokes as f32
            })
            .collect();
        Self { center, radii: radii.to_vec(), angles, noise }
    }

    pub fn rings(&self) -> usize {
        self.radii.len() - 1
    }

    pub fn spokes(&self) -> usize {
        self.angles.len()
    }

    pub fn center(&self) -> Point {
        self.center
    }

    pub fn outer_radius(&self) -> f32 {
        *self.radii.last().expect("a layout has rings")
    }

    /// The point at ring position `u` and spoke position `v` (`v` wraps around).
    pub fn at(&self, u: f32, v: f32) -> Point {
        let radius = self.radius(u);
        // Spokes curve a little, the more so the further out they are.
        let angle = self.angle(v) + TWIST_RAD * (radius / self.outer_radius()) * self.noise.value(radius / 220.0, 5.0);
        // The city reaches further out in some directions than in others, more so the further out.
        let reach = 1.0 + RADIAL_VARIATION * self.noise.value(angle.cos() * 1.3 + 7.0, angle.sin() * 1.3 + 3.0) * (radius / self.outer_radius());
        let r = radius * reach;
        let base = Point::new(self.center.x + r * angle.cos(), self.center.y + r * angle.sin());
        // The bend grows from nothing in the middle to its full size at the edge.
        let strength = (radius / self.outer_radius()).clamp(0.0, 1.0);
        let (dx, dy) = self.warp(base);
        Point::new(base.x + dx * strength, base.y + dy * strength)
    }

    /// The direction (radians) in which the ring runs at `(u, v)`.
    pub fn heading(&self, u: f32, v: f32) -> f32 {
        let (a, b) = (self.at(u, v - 0.01), self.at(u, v + 0.01));
        (b.y - a.y).atan2(b.x - a.x)
    }

    /// The spoke position that points most nearly towards `target`.
    pub fn facing(&self, target: Point) -> f32 {
        let angle = (target.y - self.center.y).atan2(target.x - self.center.x);
        (angle - self.angles[0]).rem_euclid(TAU) / TAU * self.spokes() as f32
    }

    /// The ring `u`, from spoke position `v0` to `v1`.
    pub fn arc(&self, u: f32, v0: f32, v1: f32) -> Vec<Point> {
        sample(v0, v1, V_STEP).map(|v| self.at(u, v)).collect()
    }

    /// The spoke `v`, from ring position `u0` to `u1`.
    pub fn spoke(&self, v: f32, u0: f32, u1: f32) -> Vec<Point> {
        sample(u0, u1, U_STEP).map(|u| self.at(u, v)).collect()
    }

    /// Length of the ring `u` between `v0` and `v1`, and of the spoke `v` between `u0` and `u1`.
    pub fn arc_length(&self, u: f32, v0: f32, v1: f32) -> f32 {
        path_length(&self.arc(u, v0, v1))
    }

    pub fn spoke_length(&self, v: f32, u0: f32, u1: f32) -> f32 {
        path_length(&self.spoke(v, u0, u1))
    }

    /// The closed outline of the part between rings `u0`..`u1` and spokes `v0`..`v1`.
    pub fn outline(&self, u0: f32, u1: f32, v0: f32, v1: f32) -> Vec<Point> {
        let mut points = self.arc(u0, v0, v1);
        points.extend(self.spoke(v1, u0, u1));
        points.extend(self.arc(u1, v1, v0));
        points.extend(self.spoke(v0, u1, u0));
        points.dedup_by(|a, b| a.distance(*b) < 1e-3);
        if points.len() > 1 && points[0].distance(points[points.len() - 1]) < 1e-3 {
            points.pop();
        }
        points
    }

    fn radius(&self, u: f32) -> f32 {
        let u = u.clamp(0.0, self.rings() as f32);
        let i = (u.floor() as usize).min(self.rings() - 1);
        self.radii[i] + (self.radii[i + 1] - self.radii[i]) * (u - i as f32)
    }

    fn angle(&self, v: f32) -> f32 {
        let spokes = self.spokes();
        let v = v.rem_euclid(spokes as f32);
        let j = (v.floor() as usize).min(spokes - 1);
        let next = if j + 1 == spokes { self.angles[0] + TAU } else { self.angles[j + 1] };
        self.angles[j] + (next - self.angles[j]) * (v - j as f32)
    }

    fn warp(&self, p: Point) -> (f32, f32) {
        let (coarse, fine) = (1.0 / COARSE_WAVELENGTH_M, 1.0 / FINE_WAVELENGTH_M);
        let n = &self.noise;
        (
            COARSE_WARP_M * n.value(p.x * coarse, p.y * coarse) + FINE_WARP_M * n.value(p.x * fine + 17.3, p.y * fine + 4.1),
            COARSE_WARP_M * n.value(p.x * coarse + 91.7, p.y * coarse + 33.9) + FINE_WARP_M * n.value(p.x * fine + 52.2, p.y * fine + 78.4),
        )
    }
}

/// The values from `from` to `to` in steps of `step` (`to` is included). Counts down if `to < from`.
fn sample(from: f32, to: f32, step: f32) -> impl Iterator<Item = f32> {
    let n = ((to - from).abs() / step).round() as usize;
    let sign = if to >= from { 1.0 } else { -1.0 };
    (0..=n).map(move |k| from + sign * k as f32 * step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Polygon;

    fn layout() -> Layout {
        let mut rng = Rng::new(1);
        Layout::new(&mut rng, Point::new(1000.0, 1000.0), &[0.0, 100.0, 250.0, 400.0], 8, Noise::new(3))
    }

    #[test]
    fn the_centre_is_one_point_for_every_spoke() {
        let l = layout();
        let first = l.at(0.0, 0.0);
        assert!((0..8).all(|j| l.at(0.0, j as f32).distance(first) < 1e-3));
    }

    #[test]
    fn going_all_the_way_around_comes_back() {
        let l = layout();
        assert!(l.at(2.0, 0.0).distance(l.at(2.0, 8.0)) < 1e-3);
    }

    #[test]
    fn rings_lie_further_out_the_bigger_u_is() {
        let l = layout();
        for v in 0..8 {
            let d = |u: f32| l.at(u, v as f32).distance(l.center());
            assert!(d(1.0) < d(2.0) && d(2.0) < d(3.0));
        }
    }

    #[test]
    fn the_layout_is_bent_not_a_perfect_circle() {
        let l = layout();
        let radii: Vec<f32> = (0..8).map(|v| l.at(3.0, v as f32).distance(l.center())).collect();
        let (lo, hi) = radii.iter().fold((f32::MAX, f32::MIN), |(lo, hi), r| (lo.min(*r), hi.max(*r)));
        assert!(hi - lo > 20.0, "the outer ring is too round: {lo}..{hi}");
        assert!(hi - lo < 300.0, "the outer ring is torn: {lo}..{hi}");
    }

    #[test]
    fn neighbouring_parts_share_their_border_exactly() {
        let l = layout();
        let left = l.outline(1.0, 2.0, 0.0, 2.0);
        let right = l.outline(1.0, 2.0, 2.0, 4.0);
        let shared = l.spoke(2.0, 1.0, 2.0);
        assert!(shared.iter().all(|p| left.contains(p) && right.contains(p)));
    }

    #[test]
    fn parts_tile_without_gaps() {
        let l = layout();
        let whole = Polygon::new(l.outline(1.0, 3.0, 0.0, 8.0)).area();
        let parts: f32 = (1..3)
            .flat_map(|u| (0..4).map(move |j| (u, j * 2)))
            .map(|(u, j)| Polygon::new(l.outline(u as f32, u as f32 + 1.0, j as f32, j as f32 + 2.0)).area())
            .sum();
        assert!((whole - parts).abs() < whole * 1e-3, "{whole} vs {parts}");
    }

    #[test]
    fn the_part_around_the_centre_has_no_duplicate_points() {
        let l = layout();
        let outline = l.outline(0.0, 1.0, 0.0, 4.0);
        assert!(outline.windows(2).all(|w| w[0].distance(w[1]) > 1e-3));
    }

    #[test]
    fn facing_finds_the_spoke_towards_a_target() {
        let l = layout();
        // Spoke 0 points north, so east is a quarter turn: spoke 2 of 8.
        assert!((l.facing(Point::new(2000.0, 1000.0)) - 2.0).abs() < 0.01);
        assert!(l.facing(Point::new(1000.0, 0.0)) < 0.01 || l.facing(Point::new(1000.0, 0.0)) > 7.99);
    }

    #[test]
    fn heading_follows_the_ring() {
        let l = layout();
        // East of the centre the ring runs south (y grows), roughly 90 degrees.
        let h = l.heading(2.0, 2.0);
        assert!((h - TAU / 4.0).abs() < 0.5, "{h}");
    }

    #[test]
    fn sampling_counts_up_and_down() {
        assert_eq!(sample(0.0, 1.0, 0.25).collect::<Vec<_>>(), vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(sample(1.0, 0.5, 0.25).collect::<Vec<_>>(), vec![1.0, 0.75, 0.5]);
    }
}
