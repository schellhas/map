//! One city: its districts and wards, the street grid on the ward borders, an alley through every
//! ward and the buildings on both sides of the alley.

use super::Generator;
use crate::geom::{Bounds, Point, Rect};
use crate::world::{Building, City, District, Id, RoadClass, Usage, Ward, World};

const DISTRICTS_PER_CITY: usize = 2;
const WARD_COLS: usize = 2;
const WARD_ROWS: usize = 3;

/// Space kept free on every side of a ward for the street (half of the widest avenue).
const STREET_MARGIN_M: f32 = 14.0;
/// Free strip around the alley in the middle of a ward.
const ALLEY_GAP_M: f32 = 6.0;
/// One building lot: the building is smaller than its lot, so neighbours never touch.
const LOT_LENGTH_M: f32 = 44.0;
const LOT_DEPTH_M: f32 = 36.0;

/// What kind of buildings a part of the city has.
struct Character {
    occupancy: f32,
    max_floors: u8,
    uses: &'static [(Usage, u32)],
}

const CORE: Character = Character {
    occupancy: 0.85,
    max_floors: 12,
    uses: &[
        (Usage::Commerce, 30),
        (Usage::Office, 30),
        (Usage::Housing, 20),
        (Usage::Civic, 8),
        (Usage::Culture, 6),
        (Usage::Education, 3),
        (Usage::Health, 3),
    ],
};

const OUTSKIRTS: Character = Character {
    occupancy: 0.6,
    max_floors: 4,
    uses: &[
        (Usage::Housing, 70),
        (Usage::Industry, 10),
        (Usage::Commerce, 8),
        (Usage::Education, 4),
        (Usage::Health, 3),
        (Usage::Civic, 3),
        (Usage::Culture, 2),
    ],
};

/// The x and y positions of the street lines on the ward borders of a city.
pub(super) struct StreetGrid {
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
}

impl StreetGrid {
    pub fn of(bounds: Bounds) -> Self {
        Self {
            xs: lines(bounds.min.x, bounds.width(), DISTRICTS_PER_CITY * WARD_COLS),
            ys: lines(bounds.min.y, bounds.height(), WARD_ROWS),
        }
    }
}

fn lines(start: f32, length: f32, cells: usize) -> Vec<f32> {
    (0..=cells).map(|i| start + length * i as f32 / cells as f32).collect()
}

pub(super) fn add(g: &mut Generator, world: &mut World, bounds: Bounds) {
    let city = City {
        id: g.ids.issue(),
        name: g.names.city(),
        outline: bounds.to_polygon(),
    };
    for (index, area) in bounds.subdivide(DISTRICTS_PER_CITY, 1).into_iter().enumerate() {
        let district = District {
            id: g.ids.issue(),
            name: g.names.district(),
            city: city.id,
            outline: area.to_polygon(),
        };
        let character = if index == 0 { &CORE } else { &OUTSKIRTS };
        for ward_area in area.subdivide(WARD_COLS, WARD_ROWS) {
            add_ward(g, world, district.id, ward_area, character);
        }
        world.districts.push(district);
    }
    add_streets(g, world, bounds);
    world.cities.push(city);
}

fn add_ward(g: &mut Generator, world: &mut World, district: Id, area: Bounds, character: &Character) {
    let ward = Ward {
        id: g.ids.issue(),
        name: g.names.ward(),
        district,
        outline: area.to_polygon(),
    };
    let middle = area.center().y;
    let alley = vec![Point::new(area.min.x, middle), Point::new(area.max.x, middle)];
    let alley_name = format!("{} Alley", ward.name);
    world.roads.push(g.road(alley_name, RoadClass::Alley, alley));

    let inner = area.inset(STREET_MARGIN_M);
    let north = Bounds { max: Point::new(inner.max.x, middle - ALLEY_GAP_M), ..inner };
    let south = Bounds { min: Point::new(inner.min.x, middle + ALLEY_GAP_M), ..inner };
    for half in [north, south] {
        add_buildings(g, world, ward.id, half, character);
    }
    world.wards.push(ward);
}

/// Fills `area` with a grid of lots and builds on a share of them.
fn add_buildings(g: &mut Generator, world: &mut World, ward: Id, area: Bounds, character: &Character) {
    let cols = (area.width() / LOT_LENGTH_M) as usize;
    let rows = (area.height() / LOT_DEPTH_M) as usize;
    let lot_w = area.width() / cols as f32;
    let lot_h = area.height() / rows as f32;
    for row in 0..rows {
        for col in 0..cols {
            if g.rng.chance(character.occupancy) {
                let center = Point::new(
                    area.min.x + (col as f32 + 0.5) * lot_w,
                    area.min.y + (row as f32 + 0.5) * lot_h,
                );
                world.buildings.push(building(g, ward, center, character));
            }
        }
    }
}

fn building(g: &mut Generator, ward: Id, center: Point, character: &Character) -> Building {
    let usage = g.rng.pick_weighted(character.uses);
    let max_floors = if usage == Usage::Industry { character.max_floors.min(2) } else { character.max_floors };
    let floors = 1 + g.rng.below(usize::from(max_floors)) as u8;
    let footprint = Rect {
        center,
        length: g.rng.range(28.0, 40.0),
        depth: g.rng.range(20.0, 30.0),
        angle: 0.0,
    };
    let floor_area = footprint.area() * f32::from(floors);
    let age_years = g.rng.below(120) as u16;
    Building {
        id: g.ids.issue(),
        ward,
        footprint,
        floors,
        usage,
        capacity: (floor_area / usage.area_per_person()).round() as u32,
        age_years,
        condition: (1.0 - f32::from(age_years) / 150.0 + g.rng.range(-0.1, 0.1)).clamp(0.05, 1.0),
    }
}

/// The streets on the ward borders. The border between two districts is an avenue.
fn add_streets(g: &mut Generator, world: &mut World, bounds: Bounds) {
    let grid = StreetGrid::of(bounds);
    let last = grid.xs.len() - 1;
    for (i, &x) in grid.xs.iter().enumerate() {
        let is_district_border = i % WARD_COLS == 0 && i != 0 && i != last;
        let path = vec![Point::new(x, bounds.min.y), Point::new(x, bounds.max.y)];
        let (name, class) = if is_district_border {
            (g.names.avenue(), RoadClass::Avenue)
        } else {
            (g.names.street(), RoadClass::Street)
        };
        world.roads.push(g.road(name, class, path));
    }
    for &y in &grid.ys {
        let path = vec![Point::new(bounds.min.x, y), Point::new(bounds.max.x, y)];
        let name = g.names.street();
        world.roads.push(g.road(name, RoadClass::Street, path));
    }
}
