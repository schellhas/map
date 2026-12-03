use super::Id;
use crate::geom::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Usage {
    Housing,
    Health,
    Office,
    Education,
    Commerce,
    Industry,
    Culture,
    Civic,
}

impl Usage {
    /// Floor area in m² that one person (a resident, a worker or a visitor) needs.
    pub fn area_per_person(self) -> f32 {
        match self {
            Self::Housing => 40.0,
            Self::Health | Self::Education => 25.0,
            Self::Office | Self::Civic => 20.0,
            Self::Commerce | Self::Culture => 30.0,
            Self::Industry => 60.0,
        }
    }
}

/// Height of one floor in metres.
pub const FLOOR_HEIGHT_M: f32 = 3.2;

#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    pub id: Id,
    pub ward: Id,
    pub footprint: Rect,
    pub floors: u8,
    pub usage: Usage,
    /// People living, working or visiting at the same time.
    pub capacity: u32,
    pub age_years: u16,
    /// 0 (ruin) to 1 (like new).
    pub condition: f32,
    /// How well off the place is, 0 (shabby, cheap) to 1 (posh, expensive): the prices of shops
    /// and rents follow it.
    pub quality: f32,
}

impl Building {
    pub fn height_m(&self) -> f32 {
        f32::from(self.floors) * FLOOR_HEIGHT_M
    }
}
