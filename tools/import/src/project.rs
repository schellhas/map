//! From longitude and latitude to metres on the map: a flat projection around the centre of the
//! piece, which is exact enough for a few kilometres.

use light::geom::{Bounds, Point};

const METRES_PER_DEGREE_LAT: f64 = 110_574.0;
const METRES_PER_DEGREE_LON_AT_EQUATOR: f64 = 111_320.0;

/// The piece of the world that becomes the map: a rectangle around a centre, north is up.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub center_lat: f64,
    pub center_lon: f64,
    pub width_m: f32,
    pub height_m: f32,
}

impl Area {
    pub fn bounds(&self) -> Bounds {
        Bounds::new(0.0, 0.0, self.width_m, self.height_m)
    }

    /// Metres from the top left corner of the map (x east, y south).
    pub fn project(&self, lat: f64, lon: f64) -> Point {
        let east = (lon - self.center_lon) * METRES_PER_DEGREE_LON_AT_EQUATOR * self.center_lat.to_radians().cos();
        let south = (self.center_lat - lat) * METRES_PER_DEGREE_LAT;
        Point::new(east as f32 + self.width_m / 2.0, south as f32 + self.height_m / 2.0)
    }

    /// True when the position is inside the map or at most `margin_m` outside it.
    pub fn near(&self, lat: f64, lon: f64, margin_m: f32) -> bool {
        self.bounds().inset(-margin_m).contains(self.project(lat, lon))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area { center_lat: 35.0, center_lon: 139.0, width_m: 2000.0, height_m: 1000.0 };

    #[test]
    fn the_centre_is_in_the_middle_of_the_map() {
        let p = AREA.project(35.0, 139.0);
        assert!((p.x - 1000.0).abs() < 1e-3 && (p.y - 500.0).abs() < 1e-3);
    }

    #[test]
    fn north_is_up_and_east_is_right() {
        let c = AREA.project(35.0, 139.0);
        assert!(AREA.project(35.001, 139.0).y < c.y);
        assert!(AREA.project(35.0, 139.001).x > c.x);
    }

    #[test]
    fn a_thousandth_of_a_degree_is_about_a_hundred_metres() {
        let c = AREA.project(35.0, 139.0);
        let north = AREA.project(35.001, 139.0);
        assert!(((c.y - north.y) - 110.6).abs() < 0.5);
        let east = AREA.project(35.0, 139.001);
        assert!(((east.x - c.x) - 91.2).abs() < 0.5);
    }

    #[test]
    fn near_allows_a_margin() {
        assert!(AREA.near(35.0, 139.0, 0.0));
        assert!(!AREA.near(35.0, 139.02, 0.0));
        assert!(AREA.near(35.0, 139.0111, 100.0));
    }
}
