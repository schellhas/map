//! Anchoring data for the lat/lon grid drawn by the shader.
//!
//! A grid line sits at every multiple of a level's cell size. Computing
//! `lat / cell` in `f32` on the GPU is far too coarse near the ground, so the
//! CPU provides the camera's signed distance to its *nearest* line in cells,
//! in `f64`; the shader then only adds a small, precise offset to it. Using the
//! nearest line (rather than a `[0, 1)` fraction) keeps the value near zero
//! exactly where a coarse line crosses the view, so `f32` stays precise there.

/// Number of grid levels, each 10x finer than the previous one.
pub const LEVELS: usize = 8;
/// Cell size of the coarsest level, in degrees. Must match `globe.wgsl`.
pub const COARSEST_CELL_DEG: f64 = 10.0;
const DECADE: f64 = 10.0;

/// Cell size of `level` in degrees (level 0 is the coarsest).
#[must_use]
pub fn cell_deg(level: usize) -> f64 {
    (0..level).fold(COARSEST_CELL_DEG, |cell, _| cell / DECADE)
}

/// Signed distance of `degrees` to the nearest grid line of each level, in
/// cells, within `[-0.5, 0.5]`.
#[must_use]
pub fn phases(degrees: f64) -> [f64; LEVELS] {
    std::array::from_fn(|level| {
        let cells = degrees / cell_deg(level);
        cells - cells.round()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_shrink_by_decades() {
        assert!((cell_deg(0) - 10.0).abs() < 1e-12);
        assert!((cell_deg(1) - 1.0).abs() < 1e-12);
        assert!((cell_deg(7) - 1e-6).abs() < 1e-18);
    }

    #[test]
    fn phases_are_within_half_a_cell_even_for_negative_input() {
        for degrees in [-179.99, -0.000_001, 0.0, 52.371_234_5, 179.9] {
            for phase in phases(degrees) {
                assert!((-0.5..=0.5).contains(&phase), "{degrees} -> {phase}");
            }
        }
    }

    #[test]
    fn phase_matches_signed_remainder_within_cell() {
        let degrees = 53.075_812_3;
        for (level, phase) in phases(degrees).into_iter().enumerate() {
            let cell = cell_deg(level);
            let remainder = degrees.rem_euclid(cell);
            let expected = if remainder > cell / 2.0 {
                remainder - cell
            } else {
                remainder
            } / cell;
            assert!(
                (phase - expected).abs() < 1e-7,
                "level {level}: {phase} vs {expected}"
            );
        }
    }

    #[test]
    fn a_camera_on_a_line_has_exactly_zero_phase() {
        for degrees in [0.0, 10.0, -170.0, 180.0] {
            assert!(phases(degrees)[0].abs() < 1e-12);
        }
        assert!(phases(8.8)[1].abs() > 0.1);
    }

    #[test]
    fn longitude_wrap_keeps_every_phase() {
        for (a, b) in phases(179.123_456).into_iter().zip(phases(-180.876_544)) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn moving_one_cell_keeps_the_phase() {
        let base = 10.123_456_7;
        let a = phases(base)[3];
        let b = phases(base + cell_deg(3))[3];
        assert!((a - b).abs() < 1e-7);
    }
}
