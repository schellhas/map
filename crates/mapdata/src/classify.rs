//! Maps OSM tags to a [`Kind`] and the geometry shape it expects.

use crate::feature::{Kind, Names, RoadClass};
use crate::tags::{get, names_of};

/// Metres per `building:levels` when no explicit `height` is tagged.
const METRES_PER_LEVEL: f32 = 3.0;
/// Borders more local than a municipality are not worth drawing.
const MIN_ADMIN_LEVEL: u8 = 2;
const MAX_ADMIN_LEVEL: u8 = 8;

/// Whether a feature is drawn as a line or a filled polygon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Line,
    Area,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Classified {
    pub kind: Kind,
    pub shape: Shape,
    /// Buildings are not named.
    pub names: Option<Names>,
}

/// Parses `"12"`, `"12.5"` or `"12 m"` into metres.
fn parse_metres(value: &str) -> Option<f32> {
    let number = value.trim().trim_end_matches('m').trim();
    number
        .parse::<f32>()
        .ok()
        .filter(|m| m.is_finite() && *m > 0.0)
}

fn building_height(tags: &[(&str, &str)]) -> Option<f32> {
    get(tags, "height").and_then(parse_metres).or_else(|| {
        get(tags, "building:levels")
            .and_then(parse_metres)
            .map(|levels| levels * METRES_PER_LEVEL)
    })
}

/// Only an explicit `width` tag counts; widths are never guessed.
fn road_width(tags: &[(&str, &str)]) -> Option<f32> {
    get(tags, "width").and_then(parse_metres)
}

fn road_class(highway: &str) -> Option<RoadClass> {
    Some(match highway {
        "motorway" | "motorway_link" => RoadClass::Motorway,
        "trunk" | "trunk_link" => RoadClass::Trunk,
        "primary" | "primary_link" => RoadClass::Primary,
        "secondary" | "secondary_link" => RoadClass::Secondary,
        "tertiary" | "tertiary_link" => RoadClass::Tertiary,
        "residential" | "unclassified" | "living_street" => RoadClass::Residential,
        "service" => RoadClass::Service,
        "footway" | "path" | "cycleway" | "pedestrian" | "steps" | "track" | "bridleway" => {
            RoadClass::Path
        }
        _ => return None, // proposed, construction, platform, ...
    })
}

fn admin_level(tags: &[(&str, &str)]) -> Option<u8> {
    if get(tags, "boundary") != Some("administrative") {
        return None;
    }
    get(tags, "admin_level")?
        .parse::<u8>()
        .ok()
        .filter(|level| (MIN_ADMIN_LEVEL..=MAX_ADMIN_LEVEL).contains(level))
}

fn is_green(tags: &[(&str, &str)]) -> bool {
    const LANDUSE: &[&str] = &[
        "grass",
        "forest",
        "meadow",
        "orchard",
        "vineyard",
        "village_green",
        "recreation_ground",
        "cemetery",
        "allotments",
    ];
    const NATURAL: &[&str] = &["wood", "scrub", "grassland", "heath"];
    const LEISURE: &[&str] = &[
        "park",
        "garden",
        "pitch",
        "playground",
        "nature_reserve",
        "golf_course",
    ];
    let matches = |key, values: &[&str]| get(tags, key).is_some_and(|v| values.contains(&v));
    matches("landuse", LANDUSE) || matches("natural", NATURAL) || matches("leisure", LEISURE)
}

fn is_water_area(tags: &[(&str, &str)]) -> bool {
    get(tags, "natural") == Some("water")
        || get(tags, "waterway") == Some("riverbank")
        || get(tags, "landuse").is_some_and(|v| v == "reservoir" || v == "basin")
}

fn is_water_line(tags: &[(&str, &str)]) -> bool {
    get(tags, "waterway").is_some_and(|v| matches!(v, "river" | "canal" | "stream"))
}

/// Classifies one OSM element by its tags.
/// Priority: building, road, water, border, green.
#[must_use]
pub fn classify(tags: &[(&str, &str)]) -> Option<Classified> {
    let mut classified = classify_unnamed(tags)?;
    if !matches!(classified.kind, Kind::Building { .. }) {
        classified.names = names_of(tags);
    }
    Some(classified)
}

fn classify_unnamed(tags: &[(&str, &str)]) -> Option<Classified> {
    if get(tags, "building").is_some_and(|v| v != "no") {
        return Some(Classified {
            kind: Kind::Building {
                height_m: building_height(tags),
            },
            shape: Shape::Area,
            names: None,
        });
    }
    if let Some(class) = get(tags, "highway").and_then(road_class) {
        return Some(Classified {
            kind: Kind::Road {
                class,
                width_m: road_width(tags),
            },
            shape: Shape::Line,
            names: None,
        });
    }
    if is_water_area(tags) {
        return Some(Classified {
            kind: Kind::Water,
            shape: Shape::Area,
            names: None,
        });
    }
    if is_water_line(tags) {
        return Some(Classified {
            kind: Kind::Water,
            shape: Shape::Line,
            names: None,
        });
    }
    if let Some(admin_level) = admin_level(tags) {
        return Some(Classified {
            kind: Kind::Boundary { admin_level },
            shape: Shape::Line,
            names: None,
        });
    }
    if is_green(tags) {
        return Some(Classified {
            kind: Kind::Green,
            shape: Shape::Area,
            names: None,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(tags: &[(&str, &str)]) -> Option<Kind> {
        classify(tags).map(|c| c.kind)
    }

    #[test]
    fn building_height_prefers_explicit_height() {
        let tags = [
            ("building", "yes"),
            ("height", "12.5 m"),
            ("building:levels", "2"),
        ];
        assert_eq!(
            kind(&tags),
            Some(Kind::Building {
                height_m: Some(12.5)
            })
        );
    }

    #[test]
    fn building_height_falls_back_to_levels_then_none() {
        assert_eq!(
            kind(&[("building", "house"), ("building:levels", "3")]),
            Some(Kind::Building {
                height_m: Some(9.0)
            })
        );
        assert_eq!(
            kind(&[("building", "yes")]),
            Some(Kind::Building { height_m: None })
        );
    }

    #[test]
    fn building_no_is_ignored_and_junk_heights_dropped() {
        assert_eq!(kind(&[("building", "no")]), None);
        assert_eq!(
            kind(&[("building", "yes"), ("height", "tall")]),
            Some(Kind::Building { height_m: None })
        );
        assert_eq!(
            kind(&[("building", "yes"), ("height", "-3")]),
            Some(Kind::Building { height_m: None })
        );
    }

    #[test]
    fn roads_are_lines_with_a_class() {
        let c = classify(&[("highway", "primary_link")]).unwrap();
        assert_eq!(
            c.kind,
            Kind::Road {
                class: RoadClass::Primary,
                width_m: None
            }
        );
        assert_eq!(c.shape, Shape::Line);
        assert_eq!(
            kind(&[("highway", "footway")]),
            Some(Kind::Road {
                class: RoadClass::Path,
                width_m: None
            })
        );
        assert_eq!(kind(&[("highway", "proposed")]), None);
    }

    #[test]
    fn road_width_is_only_taken_from_an_explicit_width_tag() {
        let width = |tags: &[(&str, &str)]| match kind(tags) {
            Some(Kind::Road { width_m, .. }) => width_m,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            width(&[("highway", "primary"), ("width", "9 m"), ("lanes", "2")]),
            Some(9.0)
        );
        assert_eq!(
            width(&[("highway", "primary"), ("lanes", "2")]),
            None,
            "lanes are not turned into a width"
        );
        assert_eq!(width(&[("highway", "primary"), ("width", "wide")]), None);
        assert_eq!(width(&[("highway", "primary")]), None);
    }

    #[test]
    fn administrative_boundaries_are_lines_with_a_level() {
        let c = classify(&[("boundary", "administrative"), ("admin_level", "2")]).unwrap();
        assert_eq!(c.kind, Kind::Boundary { admin_level: 2 });
        assert_eq!(c.shape, Shape::Line);
        assert_eq!(
            kind(&[("boundary", "administrative"), ("admin_level", "10")]),
            None
        );
        assert_eq!(
            kind(&[("boundary", "administrative"), ("admin_level", "x")]),
            None
        );
        assert_eq!(
            kind(&[("boundary", "protected_area"), ("admin_level", "2")]),
            None
        );
    }

    #[test]
    fn water_areas_and_lines_differ_in_shape() {
        assert_eq!(
            classify(&[("natural", "water")]).unwrap().shape,
            Shape::Area
        );
        let river = classify(&[("waterway", "river")]).unwrap();
        assert_eq!((river.kind, river.shape), (Kind::Water, Shape::Line));
        assert_eq!(kind(&[("waterway", "drain")]), None);
    }

    #[test]
    fn green_areas() {
        for tags in [
            [("landuse", "forest")],
            [("leisure", "park")],
            [("natural", "wood")],
        ] {
            assert_eq!(kind(&tags), Some(Kind::Green));
        }
    }

    #[test]
    fn roads_water_green_and_borders_carry_their_names_but_buildings_do_not() {
        let named = |tags: &[(&str, &str)]| classify(tags).unwrap().names.map(|n| n.local);
        assert_eq!(
            named(&[("highway", "primary"), ("name", "Meiji-dori")]),
            Some("Meiji-dori".to_owned())
        );
        assert_eq!(
            named(&[("waterway", "river"), ("name", "Sumida")]),
            Some("Sumida".to_owned())
        );
        assert_eq!(
            named(&[("leisure", "park"), ("name", "Yoyogi")]),
            Some("Yoyogi".to_owned())
        );
        assert_eq!(
            named(&[
                ("boundary", "administrative"),
                ("admin_level", "7"),
                ("name", "渋谷区")
            ]),
            Some("渋谷区".to_owned())
        );
        assert_eq!(named(&[("building", "yes"), ("name", "Tower")]), None);
        assert_eq!(named(&[("highway", "primary")]), None);
    }

    #[test]
    fn unrelated_or_empty_tags_are_ignored() {
        assert_eq!(kind(&[]), None);
        assert_eq!(kind(&[("amenity", "bench")]), None);
    }

    #[test]
    fn building_wins_over_green_and_roads_over_borders() {
        assert_eq!(
            kind(&[("building", "yes"), ("leisure", "pitch")]),
            Some(Kind::Building { height_m: None })
        );
        assert!(matches!(
            kind(&[
                ("highway", "residential"),
                ("boundary", "administrative"),
                ("admin_level", "4")
            ]),
            Some(Kind::Road { .. })
        ));
    }
}
