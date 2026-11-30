//! The data of the game world: plain structs, no behaviour that needs a window.

mod area;
mod building;
mod green;
mod id;
mod rail;
mod river;
mod road;

pub use area::{City, District, Ward};
pub use building::{Building, Usage, FLOOR_HEIGHT_M};
pub use green::{Green, GreenKind};
pub use id::{Id, IdGen};
pub use rail::{Rail, RailKind, Station, StationKind};
pub use river::{BankKind, River};
pub use road::{Road, RoadClass, Surface};

use crate::geom::Bounds;

/// Everything on the map. Areas nest as City > District > Ward; linear objects belong to the map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    pub bounds: Bounds,
    pub cities: Vec<City>,
    pub districts: Vec<District>,
    pub wards: Vec<Ward>,
    pub buildings: Vec<Building>,
    pub roads: Vec<Road>,
    pub rivers: Vec<River>,
    pub rails: Vec<Rail>,
    pub stations: Vec<Station>,
    pub greens: Vec<Green>,
}

impl World {
    pub fn new(bounds: Bounds) -> Self {
        Self { bounds, ..Self::default() }
    }

    pub fn districts_of(&self, city: Id) -> impl Iterator<Item = &District> {
        self.districts.iter().filter(move |d| d.city == city)
    }

    pub fn wards_of(&self, district: Id) -> impl Iterator<Item = &Ward> {
        self.wards.iter().filter(move |w| w.district == district)
    }

    pub fn buildings_in(&self, ward: Id) -> impl Iterator<Item = &Building> {
        self.buildings.iter().filter(move |b| b.ward == ward)
    }
}
