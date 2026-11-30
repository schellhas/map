//! Where things are on this map: decided by the seed, so every seed makes a different place.

use crate::geom::Point;
use crate::rng::Rng;

use super::{MAP_HEIGHT_M, MAP_WIDTH_M};

/// The big city lies at the river, somewhere in the middle of the map.
const RIVER_X_RANGE_M: (f32, f32) = (1500.0, 2500.0);
const CITY_OFFSET_FROM_RIVER_M: f32 = 260.0;
const CITY_Y_RANGE_M: (f32, f32) = (1300.0, 1650.0);
const CITY_RADIUS_RANGE_M: (f32, f32) = (950.0, 1150.0);
const LAKE_RADIUS_RANGE_M: (f32, f32) = (150.0, 260.0);
/// Open land between the city and the lake.
const LAKE_GAP_RANGE_M: (f32, f32) = (380.0, 520.0);
/// Margin that keeps the lake on the map.
const EDGE_MARGIN_M: f32 = 150.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    /// The middle of the city and its rough radius.
    pub center: Point,
    pub radius_m: f32,
    /// The main direction of the streets, in radians.
    pub grid_angle: f32,
    /// Where the river enters from the north edge.
    pub river_x: f32,
    pub lake_center: Point,
    pub lake_radius_m: f32,
    /// The motorway passes the city on the south (1) or the north (-1).
    pub highway_side: f32,
}

impl Site {
    pub fn new(rng: &mut Rng) -> Self {
        let river_x = rng.range(RIVER_X_RANGE_M.0, RIVER_X_RANGE_M.1);
        let center = Point::new(river_x + rng.range(-CITY_OFFSET_FROM_RIVER_M, CITY_OFFSET_FROM_RIVER_M), rng.range(CITY_Y_RANGE_M.0, CITY_Y_RANGE_M.1));
        let radius_m = rng.range(CITY_RADIUS_RANGE_M.0, CITY_RADIUS_RANGE_M.1);
        // The lake lies on the side with more room.
        let side = if center.x < MAP_WIDTH_M / 2.0 { 1.0 } else { -1.0 };
        let lake_radius_m = rng.range(LAKE_RADIUS_RANGE_M.0, LAKE_RADIUS_RANGE_M.1);
        let lake_x = (center.x + side * (radius_m + lake_radius_m + rng.range(LAKE_GAP_RANGE_M.0, LAKE_GAP_RANGE_M.1))).clamp(lake_radius_m + EDGE_MARGIN_M, MAP_WIDTH_M - lake_radius_m - EDGE_MARGIN_M);
        let lake_center = Point::new(lake_x, rng.range(lake_radius_m + EDGE_MARGIN_M, MAP_HEIGHT_M * 0.6));
        Self {
            center,
            radius_m,
            grid_angle: rng.range(0.0, std::f32::consts::FRAC_PI_2),
            river_x,
            lake_center,
            lake_radius_m,
            highway_side: if rng.chance(0.5) { 1.0 } else { -1.0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_site_and_other_seeds_other_ones() {
        let site = |seed| Site::new(&mut Rng::new(seed));
        assert_eq!(site(1), site(1));
        assert_ne!(site(1), site(2));
    }

    #[test]
    fn the_city_and_the_lake_always_fit_on_the_map_and_do_not_overlap() {
        for seed in 0..200 {
            let s = Site::new(&mut Rng::new(seed));
            assert!(s.center.x - s.radius_m > -100.0 && s.center.x + s.radius_m < MAP_WIDTH_M + 100.0, "seed {seed}: {s:?}");
            assert!(s.lake_center.x - s.lake_radius_m > 0.0 && s.lake_center.x + s.lake_radius_m < MAP_WIDTH_M, "seed {seed}");
            assert!(s.lake_center.y - s.lake_radius_m > 0.0, "seed {seed}");
            assert!(s.center.distance(s.lake_center) > s.radius_m + s.lake_radius_m, "seed {seed}: the lake lies in the city");
        }
    }
}
