//! Nature: the sea, a lake, the river and the land cover. Every spot of the map is something: where
//! nothing else is, there is plain.

use super::names::{LAKE_NAME, RIVER_NAME, SEA_NAME};
use super::noise::Noise;
use super::site::Site;
use super::{Generator, MAP_HEIGHT_M, MAP_WIDTH_M};
use crate::geom::{Bounds, Point, Polygon};
use crate::world::{BankKind, Green, GreenKind, Lake, River, World};
use std::f32::consts::TAU;

/// The coast runs along the south of the map; this is its average distance from the north edge.
const COAST_Y_M: f32 = 2770.0;
const COAST_BEND_M: f32 = 70.0;
const COAST_STEP_M: f32 = 50.0;

const RIVER_MEANDER_M: f32 = 170.0;
const RIVER_STEP_M: f32 = 40.0;
/// The river ends this far inside the sea.
const RIVER_INTO_SEA_M: f32 = 25.0;

const BLOB_VERTICES: usize = 40;
/// How far the edge of a patch may go in or out, as a share of its radius.
const BLOB_WOBBLE: f32 = 0.32;
/// How many patches of land cover are scattered over the map.
const PATCHES: usize = 34;
const PLACEMENT_TRIES: usize = 600;
/// Open space kept between a patch and a city.
const CITY_CLEARANCE_M: f32 = 40.0;

/// The shore of the sea.
#[derive(Clone, Copy)]
pub struct Coast {
    noise: Noise,
}

impl Coast {
    pub fn new(noise: Noise) -> Self {
        Self { noise }
    }

    /// Distance of the shore from the north edge at `x`.
    pub fn y_at(&self, x: f32) -> f32 {
        COAST_Y_M + COAST_BEND_M * self.noise.fbm(x / 600.0 + 40.0, 7.0, 3)
    }
}

/// A round place on the map that land cover must keep away from (a city).
pub struct Disc {
    pub center: Point,
    pub radius: f32,
}

pub fn add_sea(g: &mut Generator, world: &mut World, coast: &Coast) {
    let steps = (MAP_WIDTH_M / COAST_STEP_M) as usize;
    let mut points: Vec<Point> = (0..=steps).map(|i| {
        let x = i as f32 * COAST_STEP_M;
        Point::new(x, coast.y_at(x))
    }).collect();
    points.extend([Point::new(MAP_WIDTH_M, MAP_HEIGHT_M), Point::new(0.0, MAP_HEIGHT_M)]);
    world.lakes.push(Lake {
        id: g.ids.issue(),
        name: SEA_NAME.to_string(),
        outline: Polygon::new(points),
        depth_m: 45.0,
        navigable: true,
        water_quality: 0.8,
    });
}

pub fn add_lake(g: &mut Generator, world: &mut World, site: &Site) {
    let outline = blob(g, site.lake_center, site.lake_radius_m);
    world.lakes.push(Lake {
        id: g.ids.issue(),
        name: LAKE_NAME.to_string(),
        outline,
        depth_m: g.rng.range(8.0, 16.0),
        navigable: false,
        water_quality: g.rng.range(0.7, 0.95),
    });
}

/// A river from the north edge, winding south into the sea.
pub fn add_river(g: &mut Generator, world: &mut World, coast: &Coast, site: &Site) {
    let phase = g.rng.range(0.0, TAU);
    let noise = g.noise;
    let mut path = Vec::new();
    let mut y = 0.0;
    loop {
        let x = site.river_x + RIVER_MEANDER_M * (y / 560.0 + phase).sin() + 60.0 * noise.value(y / 300.0, 11.0);
        path.push(Point::new(x, y));
        if y >= coast.y_at(x) + RIVER_INTO_SEA_M {
            break;
        }
        y += RIVER_STEP_M;
    }
    world.rivers.push(River {
        id: g.ids.issue(),
        name: RIVER_NAME.to_string(),
        path,
        flow_m3s: g.rng.range(80.0, 130.0),
        depth_m: g.rng.range(4.0, 6.0),
        width_m: g.rng.range(44.0, 56.0),
        navigable: true,
        bank: BankKind::Natural,
        water_quality: g.rng.range(0.6, 0.85),
    });
}

/// Plain everywhere, with forests, farmland, scrub, swamp and rock scattered over it, but not on
/// cities, the sea or the lake. The delta of the river is swamp.
pub fn add_greens(g: &mut Generator, world: &mut World, coast: &Coast, site: &Site, avoid: &[Disc]) {
    let around = Surroundings { coast, site, avoid };
    let mut patches: Vec<(GreenKind, Polygon)> = Vec::new();
    let mouth = world.rivers.first().and_then(|r| r.path.last().copied());
    if let Some(mouth) = mouth {
        patches.push((GreenKind::Swamp, blob(g, Point::new(mouth.x, mouth.y - 90.0), 150.0)));
    }
    // Farmland around the cities, the rest anywhere.
    for disc in avoid {
        for _ in 0..4 {
            let angle = g.rng.range(0.0, TAU);
            let distance = disc.radius + g.rng.range(250.0, 650.0);
            let center = Point::new(disc.center.x + distance * angle.cos(), disc.center.y + distance * angle.sin());
            let radius = g.rng.range(170.0, 300.0);
            place(g, &around, &mut patches, Patch { kind: GreenKind::Farmland, center, radius });
        }
    }
    let mut tries = 0;
    while patches.len() < PATCHES && tries < PLACEMENT_TRIES {
        tries += 1;
        let kind = g.rng.pick_weighted(&[
            (GreenKind::LightForest, 30),
            (GreenKind::DenseForest, 22),
            (GreenKind::Meadow, 22),
            (GreenKind::Scrub, 14),
            (GreenKind::Farmland, 8),
            (GreenKind::Rocky, 8),
            (GreenKind::Swamp, 4),
        ]);
        let radius = g.rng.range(110.0, 330.0);
        let center = Point::new(g.rng.range(radius, MAP_WIDTH_M - radius), g.rng.range(radius, MAP_HEIGHT_M - radius));
        place(g, &around, &mut patches, Patch { kind, center, radius });
    }

    // The plain first, then the big patches, so smaller ones are drawn on top.
    patches.sort_by(|a, b| b.1.area().total_cmp(&a.1.area()));
    let plain = Bounds::new(0.0, 0.0, MAP_WIDTH_M, MAP_HEIGHT_M).to_polygon();
    for (kind, outline) in std::iter::once((GreenKind::Plain, plain)).chain(patches) {
        let (fertility, wetness) = (vary(g, kind.base_fertility()), vary(g, kind.base_wetness()));
        world.greens.push(Green { id: g.ids.issue(), kind, outline, buildable: kind.buildable(), fertility, wetness });
    }
}

/// Adds the patch if it is on dry land and clear of all cities.
/// A patch of land cover that may be placed.
struct Patch {
    kind: GreenKind,
    center: Point,
    radius: f32,
}

/// What a patch has to keep clear of.
struct Surroundings<'a> {
    coast: &'a Coast,
    site: &'a Site,
    avoid: &'a [Disc],
}

fn place(g: &mut Generator, around: &Surroundings, patches: &mut Vec<(GreenKind, Polygon)>, patch: Patch) {
    let Patch { kind, center, radius } = patch;
    let (coast, site, avoid) = (around.coast, around.site, around.avoid);
    // The ragged edge may reach out further than the radius.
    let reach = radius * (1.0 + BLOB_WOBBLE);
    let in_bounds = center.x - reach >= 0.0 && center.x + reach <= MAP_WIDTH_M && center.y - reach >= 0.0;
    let on_land = center.y + reach < coast.y_at(center.x) - 10.0;
    let clear_of_cities = avoid.iter().all(|d| d.center.distance(center) > d.radius + radius + CITY_CLEARANCE_M);
    let clear_of_lake = site.lake_center.distance(center) > site.lake_radius_m + radius + 20.0;
    if in_bounds && on_land && clear_of_cities && clear_of_lake {
        patches.push((kind, blob(g, center, radius)));
    }
}

/// A roundish outline with an irregular edge.
fn blob(g: &mut Generator, center: Point, radius: f32) -> Polygon {
    let noise = g.noise;
    Polygon::new(
        (0..BLOB_VERTICES)
            .map(|i| {
                let angle = TAU * i as f32 / BLOB_VERTICES as f32;
                let wobble = noise.fbm(center.x * 0.01 + angle.cos() * 1.6, center.y * 0.01 + angle.sin() * 1.6, 3);
                let r = radius * (1.0 + BLOB_WOBBLE * wobble);
                Point::new(center.x + r * angle.cos(), center.y + r * angle.sin())
            })
            .collect(),
    )
}

fn vary(g: &mut Generator, base: f32) -> f32 {
    (base + g.rng.range(-0.1, 0.1)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_coast_stays_in_the_south() {
        let coast = Coast::new(Noise::new(4));
        assert!((0..=80).all(|i| {
            let y = coast.y_at(i as f32 * 50.0);
            y > COAST_Y_M - COAST_BEND_M - 1.0 && y < COAST_Y_M + COAST_BEND_M + 1.0
        }));
    }

    #[test]
    fn blobs_are_roundish_and_irregular() {
        let mut g = Generator::new(1);
        let center = Point::new(500.0, 500.0);
        let outline = blob(&mut g, center, 200.0);
        let radii: Vec<f32> = outline.points.iter().map(|p| p.distance(center)).collect();
        assert!(radii.iter().all(|r| (100.0..=300.0).contains(r)));
        assert!(radii.iter().cloned().fold(0.0, f32::max) - radii.iter().cloned().fold(f32::MAX, f32::min) > 10.0);
        assert!(outline.contains(center));
    }
}
