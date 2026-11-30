//! Where streets may go: the city region and the places they cannot cross.

use super::landscape::Coast;
use super::noise::Noise;
use super::shapes::nearest_on_path;
use super::site::Site;
use crate::geom::{Point, Polygon};
use crate::world::World;

/// The edge of the city wobbles by this share of its radius.
const EDGE_WOBBLE: f32 = 0.3;
const EDGE_WOBBLE_SCALE_M: f32 = 650.0;
/// Streets stay this far from the shore and from the sea.
const SHORE_MARGIN_M: f32 = 25.0;
/// Small streets also stop this far from the bank of the river.
const RIVER_BANK_MARGIN_M: f32 = 8.0;
/// Streets stay this far inside the map.
const MAP_MARGIN_M: f32 = 30.0;

pub struct Region<'a> {
    site: &'a Site,
    coast: Coast,
    noise: Noise,
    lakes: Vec<Polygon>,
    /// The river's path and half its width.
    river: Option<(Vec<Point>, f32)>,
    map: (f32, f32),
}

impl<'a> Region<'a> {
    /// `world` must already hold the water. The sea is the lake that the coast describes.
    pub fn new(site: &'a Site, coast: Coast, noise: Noise, world: &World) -> Self {
        let lakes = world.lakes.iter().filter(|l| !is_sea(l.outline.points.as_slice())).map(|l| l.outline.clone()).collect();
        let river = world.rivers.first().map(|r| (r.path.clone(), r.width_m / 2.0));
        Self { site, coast, noise, lakes, river, map: (world.bounds.max.x, world.bounds.max.y) }
    }

    pub fn on_land(&self, p: Point) -> bool {
        p.x > MAP_MARGIN_M && p.y > MAP_MARGIN_M && p.x < self.map.0 - MAP_MARGIN_M && p.y < self.coast.y_at(p.x) - SHORE_MARGIN_M && !self.lakes.iter().any(|l| l.contains(p))
    }

    /// The city: a wobbling disc around the centre, on land.
    pub fn in_city(&self, p: Point) -> bool {
        let wobble = 1.0 + EDGE_WOBBLE * self.noise.fbm(p.x / EDGE_WOBBLE_SCALE_M + 9.0, p.y / EDGE_WOBBLE_SCALE_M + 4.0, 2);
        p.distance(self.site.center) < self.site.radius_m * wobble && self.on_land(p)
    }

    /// Big roads may cross the river (on bridges), small streets stop at its bank.
    pub fn passable_for_big_roads(&self, p: Point) -> bool {
        self.on_land(p)
    }

    pub fn passable_for_streets(&self, p: Point) -> bool {
        self.on_land(p) && !self.river.as_ref().is_some_and(|(path, half)| nearest_on_path(path, p).is_some_and(|(_, d)| d < half + RIVER_BANK_MARGIN_M))
    }

    pub fn river_path(&self) -> Option<&[Point]> {
        self.river.as_ref().map(|(path, _)| path.as_slice())
    }
}

/// The sea is the water body that reaches the bottom edge of the map.
fn is_sea(outline: &[Point]) -> bool {
    outline.iter().any(|p| p.y >= 2999.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{generate_water_only, MAP_HEIGHT_M};
    use crate::rng::Rng;

    fn setup(seed: u64) -> (Site, World, Noise) {
        let (site, world, noise) = generate_water_only(seed);
        let _ = Rng::new(seed);
        (site, world, noise)
    }

    #[test]
    fn the_city_is_a_region_around_the_centre_on_land() {
        for seed in 0..10 {
            let (site, world, noise) = setup(seed);
            let region = Region::new(&site, Coast::new(noise), noise, &world);
            assert!(region.in_city(site.center) || !region.on_land(site.center), "seed {seed}");
            assert!(!region.in_city(Point::new(site.center.x + site.radius_m * 2.0, site.center.y)));
            assert!(!region.in_city(Point::new(site.center.x, MAP_HEIGHT_M - 5.0)), "the sea is no city");
        }
    }

    #[test]
    fn small_streets_stop_at_the_river_but_big_roads_may_cross_it() {
        for seed in 0..10 {
            let (site, world, noise) = setup(seed);
            let region = Region::new(&site, Coast::new(noise), noise, &world);
            let river = region.river_path().expect("a river");
            let mid = river[river.len() / 3];
            assert!(region.passable_for_big_roads(mid), "seed {seed}");
            assert!(!region.passable_for_streets(mid), "seed {seed}");
        }
    }

    #[test]
    fn the_lake_blocks_everything() {
        let (site, world, noise) = setup(2);
        let region = Region::new(&site, Coast::new(noise), noise, &world);
        assert!(!region.on_land(site.lake_center));
        assert!(!region.passable_for_big_roads(site.lake_center));
    }
}
