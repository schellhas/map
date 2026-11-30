//! Turns classified OSM ways and relations into [`Feature`]s once node positions are known.
//!
//! Shared by the in-memory reader and the disk-backed streaming reader; both only differ in
//! where [`NodeLookup`] gets coordinates from.

use std::collections::HashMap;
use std::hash::BuildHasher;

use osmpbf::{RelMemberType, Relation, Way};

use crate::classify::{Classified, Shape, classify};
use crate::feature::{Feature, Geometry, Kind, LonLat, Polygon};
use crate::node_store::{FixedPoint, NodeReader};
use crate::relations::{group_polygons, join_rings};

/// Source of node coordinates.
pub trait NodeLookup {
    /// Position of node `id`; `None` if unknown (or, for disk stores, unreadable: see the
    /// concrete type for how the error is reported).
    fn node(&mut self, id: i64) -> Option<LonLat>;
}

impl<S: BuildHasher> NodeLookup for HashMap<i64, LonLat, S> {
    fn node(&mut self, id: i64) -> Option<LonLat> {
        self.get(&id).copied()
    }
}

impl NodeLookup for NodeReader<'_> {
    /// Read errors are latched and reported by [`NodeReader::check`].
    fn node(&mut self, id: i64) -> Option<LonLat> {
        match self.get(id) {
            Ok(point) => point.map(FixedPoint::to_lonlat),
            Err(error) => {
                self.latch(error);
                None
            }
        }
    }
}

/// A way that is drawn as a feature of its own.
pub struct RawWay {
    pub classified: Classified,
    pub refs: Vec<i64>,
}

/// A classified multipolygon relation and the ids of its member ways.
pub struct RawRelation {
    pub classified: Classified,
    pub outer: Vec<i64>,
    pub inner: Vec<i64>,
}

/// Classification of `way`; `is_member` tells whether a kept multipolygon relation uses it.
/// A tagged area that belongs to such a relation is drawn through the relation only.
#[must_use]
pub fn classify_way(way: &Way, is_member: bool) -> Option<Classified> {
    let tags: Vec<(&str, &str)> = way.tags().collect();
    classify(&tags).filter(|c| !(is_member && c.shape == Shape::Area))
}

/// The relation if it is a multipolygon with a kind we draw as an area, or an administrative
/// boundary (whose rings outline a named district, city or country).
#[must_use]
pub fn classify_relation(rel: &Relation) -> Option<RawRelation> {
    let tags: Vec<(&str, &str)> = rel.tags().collect();
    let classified = if tags.contains(&("type", "multipolygon")) {
        classify(&tags).filter(|c| c.shape == Shape::Area)?
    } else if tags.contains(&("type", "boundary")) {
        classify(&tags)
            .filter(|c| matches!(c.kind, Kind::Boundary { .. }))
            .map(|c| Classified {
                shape: Shape::Area,
                ..c
            })?
    } else {
        return None;
    };
    let (mut outer, mut inner) = (Vec::new(), Vec::new());
    for member in rel
        .members()
        .filter(|m| m.member_type == RelMemberType::Way)
    {
        match member.role() {
            Ok("inner") => inner.push(member.member_id),
            _ => outer.push(member.member_id),
        }
    }
    Some(RawRelation {
        classified,
        outer,
        inner,
    })
}

/// Resolves node ids to coordinates and validates the shape. `None` if unusable.
pub fn assemble_way(way: &RawWay, nodes: &mut impl NodeLookup) -> Option<Feature> {
    let mut points: Vec<LonLat> = way
        .refs
        .iter()
        .map(|&id| nodes.node(id))
        .collect::<Option<_>>()?;
    let geometry = match way.classified.shape {
        Shape::Line => {
            if points.len() < 2 {
                return None;
            }
            Geometry::Line(points)
        }
        Shape::Area => {
            // Areas must be closed rings with at least three distinct corners.
            if points.len() < 4 || way.refs.first() != way.refs.last() {
                return None;
            }
            points.pop();
            Geometry::Area(Polygon::simple(points))
        }
    };
    Some(Feature {
        kind: way.classified.kind,
        geometry,
        names: way.classified.names.clone(),
    })
}

/// Joins member ways into closed rings of coordinates (closing point removed).
/// Rings with unknown nodes are dropped.
fn resolve_rings<S: BuildHasher>(
    way_ids: &[i64],
    member_refs: &HashMap<i64, Vec<i64>, S>,
    nodes: &mut impl NodeLookup,
) -> Vec<Vec<LonLat>> {
    let segments: Vec<Vec<i64>> = way_ids
        .iter()
        .filter_map(|id| member_refs.get(id).cloned())
        .collect();
    join_rings(&segments)
        .into_iter()
        .filter_map(|ring| {
            ring.iter()
                .map(|&id| nodes.node(id))
                .collect::<Option<Vec<_>>>()
        })
        .map(|mut points| {
            points.pop();
            points
        })
        .filter(|points| points.len() >= 3)
        .collect()
}

/// Builds one feature per outer ring of the relation, with its holes.
pub fn assemble_relation<S: BuildHasher>(
    relation: &RawRelation,
    member_refs: &HashMap<i64, Vec<i64>, S>,
    nodes: &mut impl NodeLookup,
) -> Vec<Feature> {
    let outers = resolve_rings(&relation.outer, member_refs, nodes);
    let inners = resolve_rings(&relation.inner, member_refs, nodes);
    group_polygons(outers, inners)
        .into_iter()
        .map(|polygon| Feature {
            kind: relation.classified.kind,
            geometry: Geometry::Area(polygon),
            names: relation.classified.names.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::Kind;

    fn nodes() -> HashMap<i64, LonLat> {
        // ids 1..=4: outer square (0..10), ids 11..=14: inner square (4..6)
        let corner = |id: i64, x: f64, y: f64| (id, LonLat { lon: x, lat: y });
        HashMap::from([
            corner(1, 0.0, 0.0),
            corner(2, 10.0, 0.0),
            corner(3, 10.0, 10.0),
            corner(4, 0.0, 10.0),
            corner(11, 4.0, 4.0),
            corner(12, 6.0, 4.0),
            corner(13, 6.0, 6.0),
            corner(14, 4.0, 6.0),
        ])
    }

    fn way(shape: Shape, refs: &[i64]) -> RawWay {
        RawWay {
            classified: Classified {
                kind: Kind::Green,
                shape,
                names: None,
            },
            refs: refs.to_vec(),
        }
    }

    fn lake() -> RawRelation {
        RawRelation {
            classified: Classified {
                kind: Kind::Water,
                shape: Shape::Area,
                names: None,
            },
            outer: vec![100, 101],
            inner: vec![102],
        }
    }

    #[test]
    fn closed_area_drops_repeated_closing_point() {
        let f = assemble_way(&way(Shape::Area, &[1, 2, 3, 1]), &mut nodes()).unwrap();
        assert!(matches!(&f.geometry, Geometry::Area(p) if p.outer.len() == 3));
    }

    #[test]
    fn open_or_tiny_areas_are_rejected() {
        assert!(assemble_way(&way(Shape::Area, &[1, 2, 3, 4]), &mut nodes()).is_none());
        assert!(assemble_way(&way(Shape::Area, &[1, 2, 1]), &mut nodes()).is_none());
    }

    #[test]
    fn lines_need_two_known_nodes() {
        assert!(assemble_way(&way(Shape::Line, &[1]), &mut nodes()).is_none());
        assert!(assemble_way(&way(Shape::Line, &[1, 99]), &mut nodes()).is_none());
        assert!(assemble_way(&way(Shape::Line, &[1, 2]), &mut nodes()).is_some());
    }

    #[test]
    fn relation_joins_split_outer_ways_and_assigns_the_hole() {
        // the outer ring is split into two ways (second one reversed), the hole is one closed way
        let member_refs = HashMap::from([
            (100, vec![1, 2, 3]),
            (101, vec![1, 4, 3]),
            (102, vec![11, 12, 13, 14, 11]),
        ]);
        let features = assemble_relation(&lake(), &member_refs, &mut nodes());
        assert_eq!(features.len(), 1);
        assert_eq!(features[0].kind, Kind::Water);
        let Geometry::Area(polygon) = &features[0].geometry else {
            panic!("expected an area")
        };
        assert_eq!(polygon.outer.len(), 4);
        assert_eq!(polygon.holes.len(), 1);
        assert_eq!(polygon.holes[0].len(), 4);
    }

    #[test]
    fn relation_with_unclosed_or_unknown_members_yields_nothing() {
        let unclosed = HashMap::from([(100, vec![1, 2, 3]), (101, vec![3, 4])]);
        assert_eq!(assemble_relation(&lake(), &unclosed, &mut nodes()), []);
        let unknown_node = HashMap::from([(100, vec![1, 2, 99, 1]), (101, vec![]), (102, vec![])]);
        assert_eq!(assemble_relation(&lake(), &unknown_node, &mut nodes()), []);
    }
}
