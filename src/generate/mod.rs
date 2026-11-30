//! Builds the starting world from a seed. Deterministic: the same seed gives the same world.
//!
//! The map has a sea in the south and a river that winds down to it through a big city. A smaller
//! town lies in the north east. Rail and motorways link them, and everything else is open land.

mod blocks;
mod city;
mod landscape;
mod layout;
mod names;
mod network;
mod noise;
mod roads;
mod zoning;

use city::{Plan, Zone};
use landscape::{Coast, Disc};
use layout::Layout;
use names::Names;
use noise::Noise;

use crate::geom::{Bounds, Point};
use crate::rng::Rng;
use crate::world::{DistrictKind, IdGen, RoadClass, World};

pub const MAP_WIDTH_M: f32 = 4000.0;
pub const MAP_HEIGHT_M: f32 = 3000.0;

/// Open land kept around a city, on top of its outer ring.
const CITY_MARGIN_M: f32 = 60.0;

use DistrictKind::{Centre, Commerce, Government, Housing, Industry, OldTown, Suburb};

/// The big city: a business centre, around it shops, government and the old town, then housing
/// and industry, then suburbs. Spoke 0 points north, so the industry (the middle sector of the
/// third zone) lies south, towards the river mouth.
const BIG_CITY: Plan = Plan {
    center: Point::new(1900.0, 1600.0),
    radii: &[0.0, 170.0, 300.0, 430.0, 570.0, 720.0, 860.0, 980.0],
    spokes: 12,
    zones: &[
        Zone { rings: 0..2, ward_spokes: 6, sectors: &[Centre] },
        Zone { rings: 2..4, ward_spokes: 2, sectors: &[Commerce, Government, OldTown] },
        Zone { rings: 4..5, ward_spokes: 2, sectors: &[Housing, Industry, Housing] },
        Zone { rings: 5..7, ward_spokes: 2, sectors: &[Suburb, Suburb, Suburb] },
    ],
    outer_ring: RoadClass::Highway,
};

const TOWN: Plan = Plan {
    center: Point::new(3250.0, 800.0),
    radii: &[0.0, 110.0, 250.0, 400.0],
    spokes: 8,
    zones: &[
        Zone { rings: 0..1, ward_spokes: 4, sectors: &[Centre] },
        Zone { rings: 1..3, ward_spokes: 2, sectors: &[Housing, Industry] },
    ],
    outer_ring: RoadClass::Avenue,
};

/// The state shared by all generation steps.
struct Generator {
    rng: Rng,
    noise: Noise,
    ids: IdGen,
    names: Names,
}

impl Generator {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let noise = Noise::new(rng.next_u64() as u32);
        let names = Names::new(&mut rng);
        Self { rng, noise, ids: IdGen::default(), names }
    }
}

/// Generates the starting world.
pub fn generate(seed: u64) -> World {
    let mut g = Generator::new(seed);
    let mut world = World::new(Bounds::new(0.0, 0.0, MAP_WIDTH_M, MAP_HEIGHT_M));
    let coast = Coast::new(g.noise);
    let layouts = [&BIG_CITY, &TOWN].map(|plan| Layout::new(&mut g.rng, plan.center, plan.radii, plan.spokes, g.noise));

    // Water and rail first: cities keep clear of them.
    landscape::add_sea(&mut g, &mut world, &coast);
    landscape::add_lake(&mut g, &mut world);
    landscape::add_river(&mut g, &mut world, &coast);
    network::add_rail(&mut g, &mut world);
    for (plan, layout) in [&BIG_CITY, &TOWN].into_iter().zip(&layouts) {
        city::add(&mut g, &mut world, plan, layout);
    }
    network::add_stations(&mut g, &mut world);
    network::add_highways(&mut g, &mut world, &layouts[0], &layouts[1]);

    let cities: Vec<Disc> = layouts.iter().map(|l| Disc { center: l.center(), radius: l.outer_radius() + CITY_MARGIN_M }).collect();
    landscape::add_greens(&mut g, &mut world, &coast, &cities);
    world
}
