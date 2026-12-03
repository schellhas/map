//! Builds the starting world from a seed. Deterministic: the same seed gives the same world.
//!
//! The map has a sea in the south and a river that winds down to it through a big city. A smaller
//! town lies in the north east. Rail and motorways link them, and everything else is open land.

pub(crate) mod city;
pub(crate) mod districts;
mod field;
pub(crate) mod graph;
mod landscape;
pub(crate) mod lots;
pub(crate) mod names;
mod network;
pub(crate) mod noise;
mod region;
mod roads;
pub(crate) mod shapes;
#[cfg(test)]
pub(crate) use shapes::convex_hull;
mod site;
mod streamlines;
pub(crate) mod zoning;

use landscape::{Coast, Disc};
use names::Names;
use noise::Noise;
use site::Site;

use crate::geom::Bounds;
use crate::rng::Rng;
use crate::world::{IdGen, World};

pub const MAP_WIDTH_M: f32 = 4000.0;
pub const MAP_HEIGHT_M: f32 = 3000.0;

/// Open land kept around the city, on top of its radius.
const CITY_MARGIN_M: f32 = 60.0;

/// The state shared by all generation steps.
pub(crate) struct Generator {
    pub(crate) rng: Rng,
    pub(crate) noise: Noise,
    pub(crate) ids: IdGen,
    pub(crate) names: Names,
}

impl Generator {
    pub(crate) fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let noise = Noise::new(rng.next_u64() as u32);
        let names = Names::new(&mut rng);
        Self { rng, noise, ids: IdGen::default(), names }
    }
}

/// Generates the starting world.
pub fn generate(seed: u64) -> World {
    let mut g = Generator::new(seed);
    let site = Site::new(&mut g.rng);
    let mut world = World::new(Bounds::new(0.0, 0.0, MAP_WIDTH_M, MAP_HEIGHT_M));
    let coast = Coast::new(g.noise);
    let coast_y = coast.y_at(site.center.x);

    // Water, rail and motorway first: the city keeps clear of them.
    landscape::add_sea(&mut g, &mut world, &coast);
    landscape::add_lake(&mut g, &mut world, &site);
    landscape::add_river(&mut g, &mut world, &coast, &site);
    network::add_rail(&mut g, &mut world, &site, coast_y);
    network::add_highway(&mut g, &mut world, &site, coast_y);
    city::add(&mut g, &mut world, &site, coast);
    network::add_stations(&mut g, &mut world, &site);

    let city = Disc { center: site.center, radius: site.radius_m * 1.3 + CITY_MARGIN_M };
    landscape::add_greens(&mut g, &mut world, &coast, &site, &[city]);
    world
}

/// Only the sea, the lake and the river (for tests of the steps that follow them).
#[cfg(test)]
fn generate_water_only(seed: u64) -> (Site, World, Noise) {
    let mut g = Generator::new(seed);
    let site = Site::new(&mut g.rng);
    let mut world = World::new(Bounds::new(0.0, 0.0, MAP_WIDTH_M, MAP_HEIGHT_M));
    let coast = Coast::new(g.noise);
    landscape::add_sea(&mut g, &mut world, &coast);
    landscape::add_lake(&mut g, &mut world, &site);
    landscape::add_river(&mut g, &mut world, &coast, &site);
    (site, world, g.noise)
}
