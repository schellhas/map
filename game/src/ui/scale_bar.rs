//! The map scale: a bar of a round length and its label ("500 M", "2 KM").

use mapcore::camera::CameraView;
use mapcore::earth::RADIUS_M;
use mapcore::projection;

/// A scale bar: `meters` on the ground are `pixels` on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub meters: f64,
    pub pixels: f32,
    pub label: String,
}

/// Ground metres per screen pixel below the camera. On the flat map the Mercator projection
/// stretches distances by 1 / cos(latitude), which is divided out.
#[must_use]
pub fn ground_meters_per_pixel(view: &CameraView) -> f64 {
    if view.map_mode {
        view.meters_per_pixel / east_west_stretch(view.lat, view.lon)
    } else {
        view.meters_per_pixel
    }
}

/// Map metres per ground metre along a parallel at (`lat`, `lon`), in radians.
fn east_west_stretch(lat: f64, lon: f64) -> f64 {
    const STEP: f64 = 1.0e-4;
    let ground = RADIUS_M * lat.cos() * STEP;
    if ground < 1.0 {
        return 1.0;
    }
    let map = (projection::forward(lat, lon + STEP).x - projection::forward(lat, lon).x).abs();
    map / ground
}

/// The longest round bar (1, 2, 5 or 10 times a power of ten) that is at most `max_pixels` long when
/// one pixel is `meters_per_pixel` metres; `None` if the scale is unusable.
#[must_use]
pub fn choose(meters_per_pixel: f64, max_pixels: f64) -> Option<Bar> {
    if !(meters_per_pixel.is_finite() && meters_per_pixel > 0.0 && max_pixels > 0.0) {
        return None;
    }
    let max_meters = meters_per_pixel * max_pixels;
    let decade = 10f64.powf(max_meters.log10().floor());
    let meters = [10.0, 5.0, 2.0, 1.0]
        .into_iter()
        .map(|step| step * decade)
        .find(|&m| m <= max_meters * (1.0 + 1e-9))?;
    Some(Bar {
        meters,
        pixels: (meters / meters_per_pixel) as f32,
        label: label(meters),
    })
}

/// `5 KM`, `200 M`, `50 CM` or `2 MM`.
#[must_use]
pub fn label(meters: f64) -> String {
    let (value, unit) = if meters >= 1000.0 {
        (meters / 1000.0, "KM")
    } else if meters >= 1.0 {
        (meters, "M")
    } else if meters >= 0.01 {
        (meters * 100.0, "CM")
    } else {
        (meters * 1000.0, "MM")
    };
    format!("{} {unit}", value.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_a_round_length_that_fits() {
        for mpp in [0.0016, 0.05, 0.3, 1.0, 7.0, 45.0, 600.0, 12_000.0] {
            let bar = choose(mpp, 100.0).unwrap();
            assert!(f64::from(bar.pixels) <= 100.0 + 1e-3, "{mpp}: {bar:?}");
            assert!(f64::from(bar.pixels) > 100.0 / 2.5 - 1e-3, "{mpp}: {bar:?}");
            let mantissa = bar.meters / 10f64.powf(bar.meters.log10().floor());
            assert!(
                [1.0, 2.0, 5.0].iter().any(|m| (m - mantissa).abs() < 1e-6),
                "{mpp}: {bar:?}"
            );
        }
    }

    #[test]
    fn labels_use_the_unit_that_reads_best() {
        assert_eq!(label(10_000.0), "10 KM");
        assert_eq!(label(1000.0), "1 KM");
        assert_eq!(label(500.0), "500 M");
        assert_eq!(label(10.0), "10 M");
        assert_eq!(label(1.0), "1 M");
        assert_eq!(label(0.2), "20 CM");
        assert_eq!(label(0.002), "2 MM");
    }

    #[test]
    fn known_scales_give_the_expected_bars() {
        let bar = choose(10.0, 100.0).unwrap();
        assert_eq!((bar.meters, bar.label.as_str()), (1000.0, "1 KM"));
        assert!((bar.pixels - 100.0).abs() < 1e-3);
        assert_eq!(choose(3.0, 100.0).unwrap().label, "200 M");
    }

    #[test]
    fn unusable_scales_give_no_bar() {
        for mpp in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(choose(mpp, 100.0), None);
        }
        assert_eq!(choose(1.0, 0.0), None);
    }

    #[test]
    fn the_flat_map_stretch_is_one_over_cos_latitude() {
        for lat_deg in [0.0_f64, 35.0, 53.07, 70.0] {
            let lat = lat_deg.to_radians();
            let stretch = east_west_stretch(lat, 8.8_f64.to_radians());
            assert!(
                (stretch * lat.cos() - 1.0).abs() < 1e-4,
                "{lat_deg}: {stretch}"
            );
        }
    }

    #[test]
    fn the_stretch_is_neutral_at_the_poles() {
        assert!((east_west_stretch(std::f64::consts::FRAC_PI_2, 0.0) - 1.0).abs() < 1e-12);
    }
}
