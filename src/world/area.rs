use super::Id;
use crate::geom::Polygon;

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
