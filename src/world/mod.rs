//! The data of the game world: plain structs, no behaviour that needs a window.

mod area;
mod building;
pub mod format;
mod green;
mod id;
mod junction;
mod lake;
mod rail;
mod river;
mod road;

pub use area::{AreaLevel, City, District, DistrictKind, Ward};
pub use building::{Building, Footprint, Usage, FLOOR_HEIGHT_M};
pub use green::{Green, GreenKind};
pub use id::{Id, IdGen};
pub use junction::Junction;
pub use lake::Lake;
pub use rail::{Rail, RailKind, Station, StationKind, TRACK_SPACING_M};
pub use river::{BankKind, River};
pub use road::{Road, RoadClass, Surface, LANE_WIDTH_M};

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
    pub junctions: Vec<Junction>,
    pub rivers: Vec<River>,
    pub lakes: Vec<Lake>,
    pub rails: Vec<Rail>,
    pub stations: Vec<Station>,
    pub greens: Vec<Green>,
}

impl World {
    pub fn new(bounds: Bounds) -> Self {
        Self { bounds, ..Self::default() }
    }

    // Every list is sorted by id (ids are issued in order), so a lookup is a binary search.
    pub fn city(&self, id: Id) -> Option<&City> {
        find(&self.cities, id, |o| o.id)
    }

    pub fn district(&self, id: Id) -> Option<&District> {
        find(&self.districts, id, |o| o.id)
    }

    pub fn ward(&self, id: Id) -> Option<&Ward> {
        find(&self.wards, id, |o| o.id)
    }

    pub fn building(&self, id: Id) -> Option<&Building> {
        find(&self.buildings, id, |o| o.id)
    }

    pub fn road(&self, id: Id) -> Option<&Road> {
        find(&self.roads, id, |o| o.id)
    }

    pub fn river(&self, id: Id) -> Option<&River> {
        find(&self.rivers, id, |o| o.id)
    }

    pub fn junction(&self, id: Id) -> Option<&Junction> {
        find(&self.junctions, id, |o| o.id)
    }

    pub fn lake(&self, id: Id) -> Option<&Lake> {
        find(&self.lakes, id, |o| o.id)
    }

    pub fn rail(&self, id: Id) -> Option<&Rail> {
        find(&self.rails, id, |o| o.id)
    }

    pub fn station(&self, id: Id) -> Option<&Station> {
        find(&self.stations, id, |o| o.id)
    }

    pub fn green(&self, id: Id) -> Option<&Green> {
        find(&self.greens, id, |o| o.id)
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

fn find<T>(items: &[T], id: Id, id_of: impl Fn(&T) -> Id) -> Option<&T> {
    items.binary_search_by_key(&id, id_of).ok().map(|i| &items[i])
}
