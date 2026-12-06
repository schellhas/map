//! Reads an OpenStreetMap extract (`.osm.pbf`) in one pass and keeps what lies near the map. The
//! file lists nodes first, then ways, then relations, so everything a way needs is already known
//! when it comes by.

use crate::project::Area;
use osmpbf::{Element, ElementReader, RelMemberType};
use std::collections::HashMap;
use std::error::Error;
use std::path::Path;

/// Geometry is kept this far beyond the edge of the map, so that shapes can be cut cleanly.
const MARGIN_M: f32 = 600.0;

/// The tags of an element.
#[derive(Clone, Debug, Default)]
pub struct Tags(Vec<(String, String)>);

impl Tags {
    fn from_iter<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Self {
        Self(tags.map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    #[cfg(test)]
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Self::from_iter(pairs.iter().copied())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn is(&self, key: &str, value: &str) -> bool {
        self.get(key) == Some(value)
    }

    /// The name to show: English if there is one, else the Latin spelling of the Japanese.
    pub fn name(&self) -> Option<&str> {
        ["name:en", "name:ja-Latn", "name:ja_rm", "int_name"].into_iter().find_map(|k| self.get(k))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug)]
pub struct Way {
    pub tags: Tags,
    pub refs: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Outer,
    Inner,
}

#[derive(Debug)]
pub struct Relation {
    pub tags: Tags,
    /// The ways that make up the outline, with their role.
    pub ways: Vec<(i64, Role)>,
}

/// A point with a shop, amenity, office or hotel tag: what is in a building tells what it is for.
#[derive(Debug)]
pub struct Poi {
    pub node: Node,
    pub tags: Tags,
}

#[derive(Debug)]
pub struct StationNode {
    pub node: Node,
    pub tags: Tags,
}

/// Everything near the map.
#[derive(Debug, Default)]
pub struct Extract {
    pub nodes: HashMap<i64, Node>,
    pub ways: HashMap<i64, Way>,
    pub relations: Vec<Relation>,
    pub stations: Vec<StationNode>,
    pub pois: Vec<Poi>,
}

pub fn read(path: &Path, area: &Area) -> Result<Extract, Box<dyn Error>> {
    let mut out = Extract::default();
    ElementReader::from_path(path)?.for_each(|element| match element {
        Element::DenseNode(n) => keep_node(&mut out, area, n.id(), n.lat(), n.lon(), || Tags::from_iter(n.tags())),
        Element::Node(n) => keep_node(&mut out, area, n.id(), n.lat(), n.lon(), || Tags::from_iter(n.tags())),
        Element::Way(w) => {
            let refs: Vec<i64> = w.refs().collect();
            if refs.iter().any(|r| out.nodes.contains_key(r)) {
                out.ways.insert(w.id(), Way { tags: Tags::from_iter(w.tags()), refs });
            }
        }
        Element::Relation(r) => {
            let tags = Tags::from_iter(r.tags());
            let ways: Vec<(i64, Role)> = r
                .members()
                .filter(|m| m.member_type == RelMemberType::Way)
                .filter(|m| out.ways.contains_key(&m.member_id))
                .map(|m| (m.member_id, if m.role().is_ok_and(|r| r == "inner") { Role::Inner } else { Role::Outer }))
                .collect();
            if !ways.is_empty() && (tags.is("type", "multipolygon") || tags.is("type", "boundary")) {
                out.relations.push(Relation { tags, ways });
            }
        }
    })?;
    Ok(out)
}

fn keep_node(out: &mut Extract, area: &Area, id: i64, lat: f64, lon: f64, tags: impl FnOnce() -> Tags) {
    if !area.near(lat, lon, MARGIN_M) {
        return;
    }
    out.nodes.insert(id, Node { lat, lon });
    if area.near(lat, lon, 0.0) {
        let tags = tags();
        if tags.is("railway", "station") || tags.is("railway", "halt") {
            out.stations.push(StationNode { node: Node { lat, lon }, tags });
        } else if ["shop", "amenity", "office", "tourism"].iter().any(|k| tags.get(k).is_some()) {
            out.pois.push(Poi { node: Node { lat, lon }, tags });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_found_by_key() {
        let t = Tags::from_pairs(&[("highway", "primary"), ("name:en", "Main Street")]);
        assert_eq!(t.get("highway"), Some("primary"));
        assert!(t.is("highway", "primary") && !t.is("highway", "service") && t.get("lanes").is_none());
    }

    #[test]
    fn the_english_name_comes_first_then_the_latin_spelling() {
        assert_eq!(Tags::from_pairs(&[("name:ja-Latn", "Ginza"), ("name:en", "Ginza Street"), ("name", "x")]).name(), Some("Ginza Street"));
        assert_eq!(Tags::from_pairs(&[("name:ja_rm", "Ginza")]).name(), Some("Ginza"));
        assert_eq!(Tags::from_pairs(&[("name", "銀座")]).name(), None, "Japanese letters cannot be shown by the font");
    }
}
