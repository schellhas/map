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

/// Width of one driving lane in metres.
pub const LANE_WIDTH_M: f32 = 3.5;

impl RoadClass {
    /// Lanes in total, both directions together.
    pub fn lanes(self) -> u8 {
        match self {
            Self::Alley => 1,
            Self::Street => 2,
            Self::Avenue => 4,
            Self::Highway => 8,
        }
    }

    /// Width in metres, sidewalks and parking included.
    pub fn width_m(self) -> f32 {
        match self {
            Self::Alley => 4.0,
            Self::Street => 8.0,
            Self::Avenue => 24.0,
            Self::Highway => 36.0,
        }
    }

    /// Width in metres with `lanes` lanes: the width of the class, more or less one lane's width
    /// for every lane more or less than the class has (never narrower than a single lane).
    pub fn width_with_lanes(self, lanes: u8) -> f32 {
        (self.width_m() + (f32::from(lanes) - f32::from(self.lanes())) * LANE_WIDTH_M).max(LANE_WIDTH_M)
    }

    /// Width of the divider between the two directions (a barrier on a motorway).
    pub fn median_m(self) -> f32 {
        match self {
            Self::Highway => 4.0,
            _ => 0.0,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motorway_has_four_lanes_per_direction_and_a_divider() {
        let class = RoadClass::Highway;
        assert_eq!(class.lanes(), 8);
        assert!(class.median_m() > 0.0);
        assert!(class.width_m() >= f32::from(class.lanes()) * LANE_WIDTH_M + class.median_m());
    }

    #[test]
    fn more_lanes_make_a_road_wider_and_the_class_default_stays_as_it_is() {
        for class in [RoadClass::Alley, RoadClass::Street, RoadClass::Avenue, RoadClass::Highway] {
            assert_eq!(class.width_with_lanes(class.lanes()), class.width_m());
            assert!(class.width_with_lanes(class.lanes() + 2) > class.width_with_lanes(class.lanes()));
        }
        assert_eq!(RoadClass::Street.width_with_lanes(4), 15.0);
        assert_eq!(RoadClass::Alley.width_with_lanes(0), LANE_WIDTH_M, "never narrower than one lane");
    }

    #[test]
    fn every_road_is_wide_enough_for_its_lanes() {
        for class in [RoadClass::Alley, RoadClass::Street, RoadClass::Avenue, RoadClass::Highway] {
            assert!(class.width_m() >= f32::from(class.lanes()) * LANE_WIDTH_M * 0.9 + class.median_m(), "{class:?}");
        }
    }
}
