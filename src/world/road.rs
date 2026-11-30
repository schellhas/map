use super::Id;
use crate::geom::Point;

/// Ordered from the smallest to the biggest, which is also the order they are drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RoadClass {
    Alley,
    Street,
    Avenue,
    Highway,
}

impl RoadClass {
    /// Lanes in total, both directions together.
    pub fn lanes(self) -> u8 {
        match self {
            Self::Alley => 1,
            Self::Street => 2,
            Self::Avenue | Self::Highway => 4,
        }
    }

    /// Width in metres, sidewalks and parking included.
    pub fn width_m(self) -> f32 {
        match self {
            Self::Alley => 4.0,
            Self::Street => 8.0,
            Self::Avenue => 24.0,
            Self::Highway => 20.0,
        }
    }

    pub fn speed_limit_kmh(self) -> u16 {
        match self {
            Self::Alley => 20,
            Self::Street => 30,
            Self::Avenue => 50,
            Self::Highway => 100,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Dirt,
    Asphalt,
    Cobble,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    pub id: Id,
    pub name: String,
    pub class: RoadClass,
    pub lanes: u8,
    pub width_m: f32,
    pub speed_limit_kmh: u16,
    pub one_way: bool,
    pub surface: Surface,
    pub sidewalks: bool,
    pub bike_lanes: bool,
    pub parking: bool,
    /// 0 (ruined) to 1 (new).
    pub condition: f32,
    pub path: Vec<Point>,
}
