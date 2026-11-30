//! Builds the starting world from a seed. Deterministic: the same seed gives the same world.

mod city;
mod landscape;
mod names;
mod network;
mod roads;

use crate::geom::Bounds;
use crate::rng::Rng;
use crate::world::{IdGen, World};
use names::Names;

pub const MAP_WIDTH_M: f32 = 4000.0;
pub const MAP_HEIGHT_M: f32 = 3000.0;

/// The two cities, west and east of the river.
const CITY_SITES: [(f32, f32, f32, f32); 2] = [
    (300.0, 800.0, 1400.0, 1400.0),
    (2500.0, 800.0, 1400.0, 1400.0),
];

/// The state shared by all generation steps.
struct Generator {
    rng: Rng,
    ids: IdGen,
    names: Names,
}

impl Generator {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let names = Names::new(&mut rng);
        Self { rng, ids: IdGen::default(), names }
    }
}

/// Generates the starting world: two cities, a river, a rail line with two stations, a highway
/// between the cities and green areas of several kinds.
pub fn generate(seed: u64) -> World {
    let mut g = Generator::new(seed);
    let mut world = World::new(Bounds::new(0.0, 0.0, MAP_WIDTH_M, MAP_HEIGHT_M));
    let sites = CITY_SITES.map(|(x, y, w, h)| Bounds::new(x, y, w, h));

    for site in sites {
        city::add(&mut g, &mut world, site);
    }
    landscape::add_river(&mut g, &mut world);
    landscape::add_greens(&mut g, &mut world);
    network::add_highway(&mut g, &mut world, sites);
    network::add_rail(&mut g, &mut world);
    world
}
