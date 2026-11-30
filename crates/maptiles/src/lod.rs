//! Level-of-detail rules: the coarsest level at which a feature is shown.
//!
//! A tile at level `L` holds every feature whose [`min_level`] is at most `L`,
//! so a tile fully replaces its children when rendered.

use mapdata::feature::{Bbox, Feature, Kind};

use crate::MAX_LEVEL;
use crate::simplify::{ground_extent_deg, tolerance_deg};

/// Minimum level per road class, indexed by `RoadClass as usize`
/// (motorway, trunk, primary, secondary, tertiary, residential, service, path).
const ROAD_MIN_LEVEL: [u8; 8] = [3, 5, 7, 9, 10, 12, 13, 13];

/// Minimum level at which the *name* of a road is stored, indexed like [`ROAD_MIN_LEVEL`]: a name
/// is repeated in every level's copy of a feature, so small streets are named only where they can
/// be read.
const ROAD_NAME_MIN_LEVEL: [u8; 8] = [9, 10, 11, 12, 13, 14, 14, 14];

/// Rivers, lakes and parks are named this many levels after they first appear.
const AREA_NAME_DELAY: u8 = 1;

/// `(highest admin_level, minimum level)`, checked in order.
const BOUNDARY_MIN_LEVEL: [(u8, u8); 4] = [(2, 0), (4, 3), (6, 7), (8, 10)];

/// A building appears once its footprint is this many pixels wide (a pixel is a 512th of a tile),
/// but not before [`BUILDING_FIRST_LEVEL`]: coarser tiles would drown in buildings.
const BUILDING_MIN_PIXELS: f64 = 2.0;
const BUILDING_FIRST_LEVEL: u8 = 10;
/// Towers are landmarks: from this height on they count as [`TALL_EXTENT_FACTOR`] times wider and
/// show up earlier.
const TALL_BUILDING_M: f32 = 50.0;
const TALL_EXTENT_FACTOR: f64 = 3.0;

/// Minimum level per place class, indexed by `PlaceClass as usize`
/// (country, state, city, town, village, locality). A level-L cell is 180 / 2^L degrees.
const PLACE_MIN_LEVEL: [u8; 6] = [0, 3, 4, 7, 10, 12];

/// Green and water areas appear once their extent covers 1/8 of a tile.
const TILES_PER_FEATURE_EXTENT: f64 = 8.0;
const AREA_MIN_LEVEL_FLOOR: u8 = 1;
/// Land pieces tile the continents, so every piece that is not negligible must be shown,
/// however small it is next to a pixel: a piece appears once its extent reaches a quarter of
/// a pixel. Smaller ones (islets) wait for the level where they become visible, which keeps
/// them out of the coarse tiles where they would only be noise.
const LAND_MIN_EXTENT_PIXELS: f64 = 0.25;
const WORLD_HEIGHT_DEG: f64 = 180.0;

/// Coarsest level showing `feature`; `None` when it has no geometry.
#[must_use]
pub fn min_level(feature: &Feature) -> Option<u8> {
    let bbox = feature.bbox()?;
    Some(match feature.kind {
        Kind::Building { height_m } => building_min_level(&bbox, height_m),
        Kind::Road { class, .. } => ROAD_MIN_LEVEL[class as usize],
        Kind::Boundary { admin_level } => boundary_min_level(admin_level),
        Kind::Green | Kind::Water => extent_min_level(&bbox),
        Kind::Land => land_min_level(&bbox),
        Kind::Place { class } => PLACE_MIN_LEVEL[class as usize],
    })
}

/// Coarsest level at which `feature` keeps its name (it keeps its geometry from
/// [`min_level`] on). Buildings are never named.
#[must_use]
pub fn name_min_level(feature: &Feature) -> u8 {
    let own = min_level(feature).unwrap_or(MAX_LEVEL);
    match feature.kind {
        Kind::Place { .. } | Kind::Boundary { .. } => own,
        Kind::Road { class, .. } => ROAD_NAME_MIN_LEVEL[class as usize].max(own),
        Kind::Water | Kind::Green => (own + AREA_NAME_DELAY).min(MAX_LEVEL),
        Kind::Building { .. } | Kind::Land => MAX_LEVEL,
    }
}

fn boundary_min_level(admin_level: u8) -> u8 {
    BOUNDARY_MIN_LEVEL
        .iter()
        .find(|(highest, _)| admin_level <= *highest)
        .map_or(MAX_LEVEL, |&(_, level)| level)
}

/// Coarsest level showing a building: big ones early, small houses only at the finest level.
fn building_min_level(bbox: &Bbox, height_m: Option<f32>) -> u8 {
    let boost = if height_m.is_some_and(|h| h >= TALL_BUILDING_M) {
        TALL_EXTENT_FACTOR
    } else {
        1.0
    };
    let extent = ground_extent_deg(bbox) * boost;
    (BUILDING_FIRST_LEVEL..=MAX_LEVEL)
        .find(|&level| extent >= tolerance_deg(level) * BUILDING_MIN_PIXELS)
        .unwrap_or(MAX_LEVEL)
}

/// Coarsest level at which a land piece spans at least [`LAND_MIN_EXTENT_PIXELS`] pixels.
fn land_min_level(bbox: &Bbox) -> u8 {
    let extent = ground_extent_deg(bbox);
    (0..=MAX_LEVEL)
        .find(|&level| extent >= tolerance_deg(level) * LAND_MIN_EXTENT_PIXELS)
        .unwrap_or(MAX_LEVEL)
}

fn extent_min_level(bbox: &Bbox) -> u8 {
    let extent = ground_extent_deg(bbox);
    if extent <= 0.0 {
        return MAX_LEVEL;
    }
    let level = (WORLD_HEIGHT_DEG / (extent * TILES_PER_FEATURE_EXTENT))
        .log2()
        .ceil();
    level.clamp(f64::from(AREA_MIN_LEVEL_FLOOR), f64::from(MAX_LEVEL)) as u8
}

#[cfg(test)]
mod tests {
    use mapdata::feature::{Geometry, LonLat, Polygon, RoadClass};

    use super::*;

    fn p(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    fn road(class: RoadClass) -> Feature {
        Feature {
            kind: Kind::Road {
                class,
                width_m: None,
            },
            geometry: Geometry::Line(vec![p(0.0, 0.0), p(0.1, 0.1)]),
            names: None,
        }
    }

    fn square(kind: Kind, lon: f64, lat: f64, size: f64) -> Feature {
        let outer = vec![
            p(lon, lat),
            p(lon + size, lat),
            p(lon + size, lat + size),
            p(lon, lat + size),
        ];
        Feature {
            kind,
            geometry: Geometry::Area(Polygon::simple(outer)),
            names: None,
        }
    }

    #[test]
    fn big_buildings_appear_earlier_than_houses_and_towers_earlier_than_blocks() {
        let level = |size: f64, height_m| {
            min_level(&square(Kind::Building { height_m }, 139.7, 35.7, size)).unwrap()
        };
        let house = level(0.00004, None); // about 4 m, a shed
        let block = level(0.0003, None); // about 30 m
        let stadium = level(0.002, None); // about 200 m
        assert_eq!(house, MAX_LEVEL, "small houses only at the finest level");
        assert!(
            block < house && stadium < block,
            "{house} {block} {stadium}"
        );
        assert!(stadium >= BUILDING_FIRST_LEVEL);
        let tower = level(0.0003, Some(200.0));
        assert!(
            tower < block,
            "a tower shows before a low block of the same footprint"
        );
        assert_eq!(level(0.0003, Some(10.0)), block, "only real height counts");
    }

    #[test]
    fn names_wait_for_the_level_where_they_can_be_read() {
        let road = |class| Feature {
            kind: Kind::Road {
                class,
                width_m: None,
            },
            geometry: Geometry::Line(vec![p(8.0, 53.0), p(8.5, 53.0)]),
            names: Some(mapdata::feature::Names {
                local: "x".to_owned(),
                english: None,
            }),
        };
        let motorway = name_min_level(&road(RoadClass::Motorway));
        let residential = name_min_level(&road(RoadClass::Residential));
        assert!(motorway < residential, "{motorway} {residential}");
        for class in [RoadClass::Motorway, RoadClass::Path] {
            let f = road(class);
            assert!(name_min_level(&f) >= min_level(&f).unwrap(), "{class:?}");
        }
        assert_eq!(
            name_min_level(&square(
                Kind::Building { height_m: None },
                8.0,
                53.0,
                0.0001
            )),
            MAX_LEVEL
        );
    }

    #[test]
    fn bigger_places_appear_at_coarser_levels() {
        use mapdata::feature::{Names, PlaceClass};
        let level = |class| {
            let place = Feature {
                kind: Kind::Place { class },
                geometry: Geometry::Point(p(139.7, 35.7)),
                names: Some(Names {
                    local: "x".to_owned(),
                    english: None,
                }),
            };
            min_level(&place).unwrap()
        };
        let levels = [
            PlaceClass::Country,
            PlaceClass::State,
            PlaceClass::City,
            PlaceClass::Town,
            PlaceClass::Village,
            PlaceClass::Locality,
        ]
        .map(level);
        assert!(levels.windows(2).all(|w| w[0] < w[1]), "{levels:?}");
        assert_eq!(levels[0], 0);
        assert!(levels[5] <= MAX_LEVEL);
    }

    #[test]
    fn roads_follow_the_class_table() {
        let classes = [
            RoadClass::Motorway,
            RoadClass::Trunk,
            RoadClass::Primary,
            RoadClass::Secondary,
            RoadClass::Tertiary,
            RoadClass::Residential,
            RoadClass::Service,
            RoadClass::Path,
        ];
        let levels: Vec<_> = classes
            .iter()
            .map(|&c| min_level(&road(c)).unwrap())
            .collect();
        assert_eq!(levels, ROAD_MIN_LEVEL);
        assert!(
            levels.windows(2).all(|w| w[0] <= w[1]),
            "less important roads never appear earlier"
        );
        assert!(levels[0] < levels[5]);
    }

    #[test]
    fn tiny_buildings_only_at_the_finest_level() {
        let building = square(Kind::Building { height_m: None }, 8.0, 53.0, 0.00004);
        assert_eq!(min_level(&building), Some(MAX_LEVEL));
    }

    #[test]
    fn boundaries_by_admin_level() {
        let levels: Vec<_> = (2..=8)
            .map(|admin_level| {
                let line = Geometry::Line(vec![p(0.0, 0.0), p(1.0, 1.0)]);
                min_level(&Feature {
                    kind: Kind::Boundary { admin_level },
                    geometry: line,
                    names: None,
                })
                .unwrap()
            })
            .collect();
        assert_eq!(levels, [0, 3, 3, 7, 7, 10, 10]);
        assert_eq!(boundary_min_level(11), MAX_LEVEL);
    }

    #[test]
    fn big_lake_appears_before_pond() {
        let lake = min_level(&square(Kind::Water, 0.0, 0.0, 5.0)).unwrap();
        let pond = min_level(&square(Kind::Water, 0.0, 0.0, 0.0005)).unwrap();
        assert!(lake < pond);
        assert_eq!(pond, MAX_LEVEL);
        assert_eq!(lake, 3);
    }

    #[test]
    fn huge_areas_start_at_level_one() {
        assert_eq!(
            min_level(&square(Kind::Green, -90.0, -45.0, 170.0)),
            Some(1)
        );
    }

    #[test]
    fn water_lines_are_sized_by_extent() {
        let river = Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(vec![p(0.0, 0.0), p(0.0, 4.0)]),
            names: None,
        };
        assert_eq!(min_level(&river), Some(3));
    }

    #[test]
    fn longitude_extent_shrinks_towards_the_poles() {
        let equator = min_level(&square(Kind::Green, 0.0, 0.0, 1.0)).unwrap();
        let wide_polar = Feature {
            kind: Kind::Green,
            geometry: Geometry::Line(vec![p(0.0, 80.0), p(2.0, 80.0)]),
            names: None,
        };
        let level = min_level(&wide_polar).unwrap();
        assert!(
            level > equator,
            "2 degrees of longitude at 80N are shorter than 1 degree at the equator"
        );
    }

    #[test]
    fn land_pieces_appear_once_a_quarter_pixel_wide() {
        // Level 0 pixel: 180 / 512 = 0.352 degrees, so the cut-off is 0.088 degrees.
        let level = |size| min_level(&square(Kind::Land, 0.0, 0.0, size)).unwrap();
        assert_eq!(level(0.1), 0);
        assert_eq!(level(0.08), 1);
        assert_eq!(level(0.001), 7);
        assert_eq!(level(1e-9), MAX_LEVEL);
        assert_eq!(level(60.0), 0);
    }

    #[test]
    fn smaller_land_pieces_never_appear_earlier() {
        let levels: Vec<_> = (0..12)
            .map(|i| min_level(&square(Kind::Land, 0.0, 0.0, 10.0 / f64::from(1_u32 << i))))
            .collect();
        assert!(levels.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn point_like_and_empty_features() {
        let dot = Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(vec![p(1.0, 1.0)]),
            names: None,
        };
        assert_eq!(min_level(&dot), Some(MAX_LEVEL));
        let empty = Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(Vec::new()),
            names: None,
        };
        assert_eq!(min_level(&empty), None);
    }
}
