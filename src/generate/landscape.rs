//! Nature: the river and the green areas.

use super::{names::RIVER_NAME, Generator, MAP_HEIGHT_M};
use crate::geom::{Point, Polygon};
use crate::world::{BankKind, Green, GreenKind, River, World};
use std::f32::consts::TAU;

const RIVER_CENTER_X: f32 = 2025.0;
const RIVER_MEANDER_M: f32 = 70.0;
const RIVER_STEP_M: f32 = 100.0;

const PATCH_VERTICES: usize = 28;

/// A green area: its kind, its centre and its rough radius in metres.
struct Patch {
    kind: GreenKind,
    x: f32,
    y: f32,
    radius: f32,
}

const PATCHES: [Patch; 6] = [
    Patch { kind: GreenKind::LightForest, x: 900.0, y: 350.0, radius: 330.0 },
    Patch { kind: GreenKind::DenseForest, x: 3200.0, y: 400.0, radius: 300.0 },
    Patch { kind: GreenKind::Swamp, x: 2000.0, y: 2750.0, radius: 160.0 },
    Patch { kind: GreenKind::Meadow, x: 700.0, y: 2750.0, radius: 180.0 },
    Patch { kind: GreenKind::Farmland, x: 3000.0, y: 2750.0, radius: 200.0 },
    Patch { kind: GreenKind::Scrub, x: 1800.0, y: 300.0, radius: 120.0 },
];

/// A river that runs from the north edge to the south edge between the two cities.
pub(super) fn add_river(g: &mut Generator, world: &mut World) {
    let phase = g.rng.range(0.0, TAU);
    let steps = (MAP_HEIGHT_M / RIVER_STEP_M) as usize;
    let path = (0..=steps)
        .map(|i| {
            let y = i as f32 * RIVER_STEP_M;
            Point::new(RIVER_CENTER_X + RIVER_MEANDER_M * (y / 400.0 + phase).sin(), y)
        })
        .collect();
    world.rivers.push(River {
        id: g.ids.issue(),
        name: RIVER_NAME.to_string(),
        path,
        flow_m3s: g.rng.range(60.0, 110.0),
        depth_m: g.rng.range(3.0, 5.0),
        width_m: g.rng.range(35.0, 45.0),
        navigable: true,
        bank: BankKind::Natural,
        water_quality: g.rng.range(0.6, 0.9),
    });
}

pub(super) fn add_greens(g: &mut Generator, world: &mut World) {
    for patch in &PATCHES {
        let outline = blob(g, patch);
        world.greens.push(Green {
            id: g.ids.issue(),
            kind: patch.kind,
            outline,
            buildable: patch.kind.buildable(),
            fertility: vary(g, patch.kind.base_fertility()),
            wetness: vary(g, patch.kind.base_wetness()),
        });
    }
}

/// A roundish outline with a ragged edge.
fn blob(g: &mut Generator, patch: &Patch) -> Polygon {
    Polygon::new(
        (0..PATCH_VERTICES)
            .map(|i| {
                let angle = TAU * i as f32 / PATCH_VERTICES as f32;
                let radius = patch.radius * g.rng.range(0.8, 1.0);
                Point::new(patch.x + radius * angle.cos(), patch.y + radius * angle.sin())
            })
            .collect(),
    )
}

fn vary(g: &mut Generator, base: f32) -> f32 {
    (base + g.rng.range(-0.1, 0.1)).clamp(0.0, 1.0)
}
