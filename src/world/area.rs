use super::Id;
use crate::geom::Polygon;

/// The three levels of the name hierarchy, from big to small.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaLevel {
    City,
    District,
    Ward,
}

/// What a district is for. It decides what gets built there and how dense and tall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistrictKind {
    /// The business core: offices and the tallest buildings.
    Centre,
    /// Shops and offices around the core.
    Commerce,
    /// Parliament, ministries and courts: large public buildings.
    Government,
    /// The historic centre: dense, small plots, mixed use.
    OldTown,
    /// Dense and mid-rise housing.
    Housing,
    /// Factories and warehouses.
    Industry,
    /// Loose, low housing with gardens at the edge of the city.
    Suburb,
}

/// The whole settlement. Contains districts.
#[derive(Clone, Debug, PartialEq)]
pub struct City {
    pub id: Id,
    pub name: String,
    pub outline: Polygon,
}

/// A large part of a city. Contains wards.
#[derive(Clone, Debug, PartialEq)]
pub struct District {
    pub id: Id,
    pub name: String,
    pub kind: DistrictKind,
    pub city: Id,
    pub outline: Polygon,
}

/// The smallest named area, a few blocks. Every building belongs to exactly one ward.
#[derive(Clone, Debug, PartialEq)]
pub struct Ward {
    pub id: Id,
    pub name: String,
    pub district: Id,
    pub outline: Polygon,
}
