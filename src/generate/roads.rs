use super::Generator;
use crate::geom::Point;
use crate::world::{Road, RoadClass, Surface};

impl Generator {
    /// A road whose numbers follow its class, with a little variation in surface and condition.
    pub(crate) fn road(&mut self, name: String, class: RoadClass, path: Vec<Point>) -> Road {
        let surface = match class {
            RoadClass::Alley => Surface::Cobble,
            RoadClass::Street if self.rng.chance(0.3) => Surface::Cobble,
            _ => Surface::Asphalt,
        };
        Road {
            id: self.ids.issue(),
            name,
            class,
            lanes: class.lanes(),
            width_m: class.width_m(),
            speed_limit_kmh: class.speed_limit_kmh(),
            one_way: class == RoadClass::Alley,
            surface,
            sidewalks: matches!(class, RoadClass::Street | RoadClass::Avenue),
            bike_lanes: class == RoadClass::Avenue,
            parking: class == RoadClass::Street,
            condition: self.rng.range(0.5, 1.0),
            path,
        }
    }
}
