//! Smooth deterministic noise (value noise), so rivers, coasts and streets bend in a natural way.

#[derive(Clone, Copy, Debug)]
pub struct Noise {
    seed: u32,
}

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self { seed }
    }

    /// A pseudo random value in `[-1, 1]` for every point of the integer lattice.
    fn lattice(&self, x: i32, y: i32) -> f32 {
        let mut h = (x as u32).wrapping_mul(0x27D4_EB2D) ^ (y as u32).wrapping_mul(0x1656_67B1) ^ self.seed.wrapping_mul(0x9E37_79B1);
        h ^= h >> 15;
        h = h.wrapping_mul(0x85EB_CA6B);
        h ^= h >> 13;
        h = h.wrapping_mul(0xC2B2_AE35);
        h ^= h >> 16;
        h as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// Smooth noise in `[-1, 1]`; one lattice cell is one unit wide.
    pub fn value(&self, x: f32, y: f32) -> f32 {
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = (fade(x - ix), fade(y - iy));
        let (ix, iy) = (ix as i32, iy as i32);
        let top = lerp(self.lattice(ix, iy), self.lattice(ix + 1, iy), fx);
        let bottom = lerp(self.lattice(ix, iy + 1), self.lattice(ix + 1, iy + 1), fx);
        lerp(top, bottom, fy)
    }

    /// Several layers of `value`, each twice as fine and half as strong, in `[-1, 1]`.
    pub fn fbm(&self, x: f32, y: f32, octaves: u32) -> f32 {
        let (mut sum, mut amplitude, mut frequency, mut total) = (0.0, 1.0, 1.0, 0.0);
        for _ in 0..octaves {
            sum += amplitude * self.value(x * frequency, y * frequency);
            total += amplitude;
            amplitude *= 0.5;
            frequency *= 2.0;
        }
        sum / total
    }
}

fn fade(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_and_bounded() {
        let n = Noise::new(5);
        for i in 0..500 {
            let (x, y) = (i as f32 * 0.37, i as f32 * 0.91);
            assert_eq!(n.value(x, y), n.value(x, y));
            assert!((-1.0..=1.0).contains(&n.value(x, y)));
            assert!((-1.0..=1.0).contains(&n.fbm(x, y, 4)));
        }
    }

    #[test]
    fn noise_is_smooth() {
        let n = Noise::new(9);
        assert!((0..1000).all(|i| {
            let x = i as f32 * 0.01;
            (n.value(x, 3.3) - n.value(x + 0.01, 3.3)).abs() < 0.1
        }));
    }

    #[test]
    fn different_seeds_give_different_noise() {
        assert_ne!(Noise::new(1).value(0.5, 0.5), Noise::new(2).value(0.5, 0.5));
    }
}
