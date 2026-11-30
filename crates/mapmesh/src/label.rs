//! Names carried by a chunk: what a thing is called, where its text goes and what outline it has
//! (so it can be selected and highlighted). They are not meshes: the renderer places and draws
//! them each frame, because the size of text does not depend on the zoom.

use mapdata::feature::{Feature, Geometry, Kind, LonLat, Names, PlaceClass, RoadClass};

use crate::space::ChunkSpace;

/// What a named thing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelKind {
    Place(PlaceClass),
    Road(RoadClass),
    /// A river, canal or stream (a line).
    River,
    /// A lake or other water area.
    Lake,
    Park,
    /// An administrative boundary: it is selectable through a place of the same name but has no
    /// text of its own.
    Boundary,
}

impl LabelKind {
    /// Importance for choosing between overlapping labels: lower wins.
    #[must_use]
    pub fn rank(self) -> u8 {
        match self {
            Self::Place(class) => class as u8,
            Self::River => 8,
            Self::Lake => 9,
            Self::Road(class) => 10 + class as u8,
            Self::Park => 20,
            Self::Boundary => u8::MAX,
        }
    }
}

/// A named thing.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub kind: LabelKind,
    pub names: Names,
    /// Where the text goes; `None` for things that are only selectable (boundaries).
    pub anchor: Option<LonLat>,
    /// A second point on the line through the anchor, giving the direction of text that follows
    /// a road or river; `None` for horizontal text.
    pub along: Option<LonLat>,
    /// The outline of the thing: the points of a road or river, the rings of an area (closed by
    /// repeating the first point). Empty for places.
    pub outline: Vec<Vec<LonLat>>,
}

/// Closed copies of the rings of a polygon.
fn rings(outer: &[LonLat], holes: &[Vec<LonLat>]) -> Vec<Vec<LonLat>> {
    std::iter::once(outer)
        .chain(holes.iter().map(Vec::as_slice))
        .map(|ring| {
            let mut closed = ring.to_vec();
            closed.extend(ring.first().copied());
            closed
        })
        .collect()
}

/// The point halfway along `points` (by length, longitudes scaled by latitude) and the end of the
/// segment it lies on.
fn midpoint_along(points: &[LonLat]) -> Option<(LonLat, LonLat)> {
    let scale = points.first()?.lat.to_radians().cos();
    let length = |a: LonLat, b: LonLat| ((b.lon - a.lon) * scale).hypot(b.lat - a.lat);
    let total: f64 = points.windows(2).map(|w| length(w[0], w[1])).sum();
    let mut left = total / 2.0;
    for pair in points.windows(2) {
        let segment = length(pair[0], pair[1]);
        if left <= segment && segment > 0.0 {
            let t = left / segment;
            let at = LonLat {
                lon: pair[0].lon + (pair[1].lon - pair[0].lon) * t,
                lat: pair[0].lat + (pair[1].lat - pair[0].lat) * t,
            };
            return Some((at, pair[1]));
        }
        left -= segment;
    }
    None
}

impl Label {
    /// The label of a named feature; `None` for features without a name or that are not named
    /// things (buildings, land).
    #[must_use]
    pub fn of(feature: &Feature) -> Option<Self> {
        let names = feature.names.clone()?;
        let kind = match feature.kind {
            Kind::Place { class } => LabelKind::Place(class),
            Kind::Road { class, .. } => LabelKind::Road(class),
            Kind::Water => match feature.geometry {
                Geometry::Area(_) => LabelKind::Lake,
                _ => LabelKind::River,
            },
            Kind::Green => LabelKind::Park,
            Kind::Boundary { .. } => LabelKind::Boundary,
            Kind::Building { .. } | Kind::Land => return None,
        };
        let (anchor, along, outline) = match &feature.geometry {
            Geometry::Point(point) => (Some(*point), None, Vec::new()),
            Geometry::Line(points) => {
                let text = (kind != LabelKind::Boundary)
                    .then(|| midpoint_along(points))
                    .flatten();
                (
                    text.map(|(at, _)| at),
                    text.map(|(_, next)| next),
                    vec![points.clone()],
                )
            }
            Geometry::Area(polygon) => {
                let anchor = (kind != LabelKind::Boundary)
                    .then(|| mapdata::Bbox::from_points(&polygon.outer).map(|b| b.center()))
                    .flatten();
                (anchor, None, rings(&polygon.outer, &polygon.holes))
            }
        };
        Some(Self {
            kind,
            names,
            anchor,
            along,
            outline,
        })
    }
}

/// Largest distance in metres from the chunk centre to a label anchor, on the globe or on the map.
#[must_use]
pub fn max_extent(space: &ChunkSpace, labels: &[Label]) -> f64 {
    labels
        .iter()
        .filter_map(|label| label.anchor)
        .map(|anchor| {
            let vertex = space.vertex(anchor, 0.0, [0; 4]);
            let globe = vertex.position.map(f64::from);
            let flat = vertex.map_position.map(f64::from);
            globe[0]
                .hypot(globe[1])
                .hypot(globe[2])
                .max(flat[0].hypot(flat[1]))
        })
        .fold(0.0, f64::max)
}

#[cfg(test)]
mod tests {
    use mapdata::feature::Polygon;

    use super::*;

    fn p(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    fn named(kind: Kind, geometry: Geometry) -> Feature {
        Feature {
            kind,
            geometry,
            names: Some(Names {
                local: "Name".to_owned(),
                english: None,
            }),
        }
    }

    fn square() -> Geometry {
        Geometry::Area(Polygon {
            outer: vec![p(0.0, 0.0), p(2.0, 0.0), p(2.0, 2.0), p(0.0, 2.0)],
            holes: vec![vec![p(0.5, 0.5), p(1.0, 0.5), p(1.0, 1.0)]],
        })
    }

    #[test]
    fn a_place_is_a_point_label_without_outline() {
        let label = Label::of(&named(
            Kind::Place {
                class: PlaceClass::City,
            },
            Geometry::Point(p(8.8, 53.07)),
        ))
        .unwrap();
        assert_eq!(label.kind, LabelKind::Place(PlaceClass::City));
        assert_eq!(label.anchor, Some(p(8.8, 53.07)));
        assert_eq!((label.along, label.outline.len()), (None, 0));
    }

    #[test]
    fn a_road_is_labelled_halfway_along_with_its_direction() {
        let road = named(
            Kind::Road {
                class: RoadClass::Primary,
                width_m: None,
            },
            Geometry::Line(vec![p(0.0, 0.0), p(0.0, 1.0), p(0.0, 4.0)]),
        );
        let label = Label::of(&road).unwrap();
        assert_eq!(label.kind, LabelKind::Road(RoadClass::Primary));
        let anchor = label.anchor.unwrap();
        assert!(
            (anchor.lat - 2.0).abs() < 1e-9 && anchor.lon.abs() < 1e-9,
            "{anchor:?}"
        );
        assert_eq!(
            label.along,
            Some(p(0.0, 4.0)),
            "the segment the anchor lies on ends here"
        );
        assert_eq!(
            label.outline,
            vec![vec![p(0.0, 0.0), p(0.0, 1.0), p(0.0, 4.0)]]
        );
    }

    #[test]
    fn water_and_green_areas_are_labelled_at_their_centre_with_closed_rings() {
        let lake = Label::of(&named(Kind::Water, square())).unwrap();
        assert_eq!(lake.kind, LabelKind::Lake);
        assert_eq!(lake.anchor, Some(p(1.0, 1.0)));
        assert_eq!(lake.outline.len(), 2, "outer ring and hole");
        assert!(
            lake.outline.iter().all(|r| r.first() == r.last()),
            "rings are closed"
        );
        assert_eq!(
            Label::of(&named(Kind::Green, square())).unwrap().kind,
            LabelKind::Park
        );
        let river = Label::of(&named(
            Kind::Water,
            Geometry::Line(vec![p(0.0, 0.0), p(1.0, 0.0)]),
        ))
        .unwrap();
        assert_eq!(river.kind, LabelKind::River);
    }

    #[test]
    fn boundaries_can_be_selected_but_have_no_text() {
        let label = Label::of(&named(Kind::Boundary { admin_level: 7 }, square())).unwrap();
        assert_eq!(label.kind, LabelKind::Boundary);
        assert_eq!(label.anchor, None);
        assert_eq!(label.outline.len(), 2);
    }

    #[test]
    fn buildings_land_and_unnamed_features_have_no_label() {
        let building = named(Kind::Building { height_m: None }, square());
        assert_eq!(Label::of(&building), None);
        assert_eq!(Label::of(&named(Kind::Land, square())), None);
        let mut unnamed = named(Kind::Water, square());
        unnamed.names = None;
        assert_eq!(Label::of(&unnamed), None);
    }

    #[test]
    fn important_things_rank_before_unimportant_ones() {
        let rank = LabelKind::rank;
        assert!(
            rank(LabelKind::Place(PlaceClass::Country))
                < rank(LabelKind::Place(PlaceClass::Locality))
        );
        assert!(rank(LabelKind::Place(PlaceClass::Locality)) < rank(LabelKind::River));
        assert!(
            rank(LabelKind::Road(RoadClass::Motorway)) < rank(LabelKind::Road(RoadClass::Path))
        );
        assert!(rank(LabelKind::Road(RoadClass::Path)) < rank(LabelKind::Park));
    }

    #[test]
    fn the_extent_is_the_distance_from_the_chunk_centre_to_the_farthest_anchor() {
        let space = ChunkSpace::new(53.07_f64.to_radians(), 8.8_f64.to_radians());
        let label = Label::of(&named(
            Kind::Place {
                class: PlaceClass::Town,
            },
            Geometry::Point(p(8.81, 53.08)),
        ))
        .unwrap();
        let extent = max_extent(&space, &[label]);
        assert!((1_000.0..3_000.0).contains(&extent), "{extent}");
        assert!(max_extent(&space, &[]).abs() < f64::EPSILON);
    }
}
