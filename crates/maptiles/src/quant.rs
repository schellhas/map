//! Fixed-point coordinates: i32 in units of 1e-7 degrees.

use mapdata::feature::{Bbox, LonLat};

const UNITS_PER_DEGREE: f64 = 1e7;

/// A quantised position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fixed {
    pub lon: i32,
    pub lat: i32,
}

impl Fixed {
    pub fn from_lonlat(p: LonLat) -> Self {
        Self {
            lon: quantize(p.lon),
            lat: quantize(p.lat),
        }
    }

    pub fn to_lonlat(self) -> LonLat {
        LonLat {
            lon: dequantize(self.lon),
            lat: dequantize(self.lat),
        }
    }
}

pub fn quantize(degrees: f64) -> i32 {
    (degrees * UNITS_PER_DEGREE).round() as i32
}

pub fn dequantize(units: i32) -> f64 {
    f64::from(units) / UNITS_PER_DEGREE
}

/// `[min_lon, min_lat, max_lon, max_lat]` rounded outward so the box still contains the original.
pub fn quantize_bbox_outward(b: &Bbox) -> [i32; 4] {
    let down = |v: f64| (v * UNITS_PER_DEGREE).floor() as i32;
    let up = |v: f64| (v * UNITS_PER_DEGREE).ceil() as i32;
    [
        down(b.min_lon),
        down(b.min_lat),
        up(b.max_lon),
        up(b.max_lat),
    ]
}

pub fn dequantize_bbox([min_lon, min_lat, max_lon, max_lat]: [i32; 4]) -> Bbox {
    Bbox {
        min_lon: dequantize(min_lon),
        min_lat: dequantize(min_lat),
        max_lon: dequantize(max_lon),
        max_lat: dequantize(max_lat),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_within_half_a_unit() {
        for v in [0.0, 8.123_456_78, -179.999_999_9, 89.999_999_5] {
            assert!((dequantize(quantize(v)) - v).abs() <= 0.5e-7 + 1e-12);
        }
    }

    #[test]
    fn full_range_fits_i32() {
        assert_eq!(quantize(180.0), 1_800_000_000);
        assert_eq!(quantize(-180.0), -1_800_000_000);
    }

    #[test]
    fn bbox_rounds_outward() {
        let b = Bbox {
            min_lon: 1.000_000_04,
            min_lat: -2.000_000_04,
            max_lon: 3.000_000_04,
            max_lat: 4.000_000_04,
        };
        let q = dequantize_bbox(quantize_bbox_outward(&b));
        assert!(q.min_lon <= b.min_lon && q.min_lat <= b.min_lat);
        assert!(q.max_lon >= b.max_lon && q.max_lat >= b.max_lat);
    }
}
