use super::Id;
use crate::geom::Polygon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GreenKind {
    /// The open land that covers everything that is nothing else.
    Plain,
    Meadow,
    LightForest,
    DenseForest,
    Swamp,
    Farmland,
    Scrub,
    Rocky,
    /// A public park inside a city.
    Park,
}

impl GreenKind {
    /// Whether anything may be built here at all.
    pub fn buildable(self) -> bool {
        !matches!(self, Self::Swamp | Self::DenseForest | Self::Rocky | Self::Park)
    }

    /// Typical fertility, 0 to 1.
    pub fn base_fertility(self) -> f32 {
        match self {
            Self::Farmland => 0.9,
            Self::Meadow | Self::Park => 0.7,
            Self::Plain => 0.6,
            Self::Rocky => 0.05,
            Self::LightForest | Self::DenseForest => 0.5,
            Self::Swamp => 0.3,
            Self::Scrub => 0.2,
        }
    }

    /// Typical wetness, 0 (dry) to 1 (water-logged).
    pub fn base_wetness(self) -> f32 {
        match self {
            Self::Swamp => 0.95,
            Self::DenseForest => 0.5,
            Self::Meadow | Self::LightForest | Self::Farmland | Self::Park | Self::Plain => 0.4,
            Self::Scrub | Self::Rocky => 0.2,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Green {
    pub id: Id,
    pub kind: GreenKind,
    pub outline: Polygon,
    pub buildable: bool,
    pub fertility: f32,
    pub wetness: f32,
}
