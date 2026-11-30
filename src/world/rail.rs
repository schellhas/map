use super::Id;
use crate::geom::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailKind {
    Tram,
    Regional,
    Freight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rail {
    pub id: Id,
    pub kind: RailKind,
    /// How many tracks run side by side.
    pub tracks: u8,
    pub electrified: bool,
    pub speed_limit_kmh: u16,
    /// 0 (ruined) to 1 (new).
    pub condition: f32,
    pub path: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StationKind {
    Halt,
    Regional,
    Terminus,
    Freight,
}

/// A station sits on a rail.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub id: Id,
    pub name: String,
    pub rail: Id,
    pub position: Point,
    pub kind: StationKind,
    pub platforms: u8,
    pub passengers_per_hour: u32,
}
