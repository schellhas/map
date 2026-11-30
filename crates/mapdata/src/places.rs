//! Named places: OSM nodes tagged `place=*` with a `name`.

use crate::feature::{Feature, Geometry, Kind, PlaceClass};
use crate::node_store::FixedPoint;
use crate::tags::{get, names_of};

fn place_class(value: &str) -> Option<PlaceClass> {
    Some(match value {
        "country" => PlaceClass::Country,
        "state" | "province" => PlaceClass::State,
        "city" => PlaceClass::City,
        "town" => PlaceClass::Town,
        "village" => PlaceClass::Village,
        "suburb" | "quarter" | "neighbourhood" | "borough" | "hamlet" => PlaceClass::Locality,
        _ => return None, // islands, regions, isolated dwellings, ...
    })
}

/// The place feature of a node with `tags` at `position`, if it is a named place.
#[must_use]
pub fn place_feature<'a>(
    tags: impl IntoIterator<Item = (&'a str, &'a str)>,
    position: FixedPoint,
) -> Option<Feature> {
    let tags: Vec<(&str, &str)> = tags.into_iter().collect();
    let class = place_class(get(&tags, "place")?)?;
    Some(Feature {
        kind: Kind::Place { class },
        geometry: Geometry::Point(position.to_lonlat()),
        names: Some(names_of(&tags)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: FixedPoint = FixedPoint {
        lon: 1_397_000_000,
        lat: 356_000_000,
    };

    fn place(tags: &[(&str, &str)]) -> Option<Feature> {
        place_feature(tags.iter().copied(), AT)
    }

    #[test]
    fn a_named_city_becomes_a_point_feature() {
        let f = place(&[("place", "city"), ("name", "東京"), ("name:en", "Tokyo")]).unwrap();
        assert_eq!(
            f.kind,
            Kind::Place {
                class: PlaceClass::City
            }
        );
        let Geometry::Point(p) = f.geometry else {
            panic!("not a point")
        };
        assert!((p.lon - 139.7).abs() < 1e-9 && (p.lat - 35.6).abs() < 1e-9);
        let names = f.names.unwrap();
        assert_eq!(names.local, "東京");
        assert_eq!(names.english.as_deref(), Some("Tokyo"));
    }

    #[test]
    fn classes_cover_the_place_tags_and_ignore_the_rest() {
        let class = |v: &str| place(&[("place", v), ("name", "X")]).map(|f| f.kind);
        let of = |c| Some(Kind::Place { class: c });
        assert_eq!(class("country"), of(PlaceClass::Country));
        assert_eq!(class("state"), of(PlaceClass::State));
        assert_eq!(class("town"), of(PlaceClass::Town));
        assert_eq!(class("village"), of(PlaceClass::Village));
        for locality in ["suburb", "quarter", "neighbourhood", "hamlet"] {
            assert_eq!(class(locality), of(PlaceClass::Locality), "{locality}");
        }
        for ignored in ["island", "isolated_dwelling", "region", "farm"] {
            assert_eq!(class(ignored), None, "{ignored}");
        }
    }

    #[test]
    fn a_place_needs_a_name() {
        assert!(place(&[("place", "city")]).is_none());
        assert!(place(&[("place", "city"), ("name", "")]).is_none());
        assert!(place(&[("name", "Somewhere")]).is_none());
    }
}
