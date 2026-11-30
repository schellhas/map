//! Reads an OSM `.pbf` file into [`Feature`]s, entirely in memory.
//!
//! Three passes keep memory proportional to what we actually draw:
//! 1. multipolygon relations we care about (and the ids of their member ways),
//! 2. ways we care about plus the member ways' node lists and all needed node ids,
//! 3. coordinates, only for those nodes.
//!
//! Node coordinates live in a hash map, which is fine for regional extracts. Planet-sized
//! input goes through [`crate::stream`], which keeps them on disk.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use osmpbf::{Element, ElementReader};

use crate::assemble::{
    RawRelation, RawWay, assemble_relation, assemble_way, classify_relation, classify_way,
};
use crate::feature::{Feature, LonLat};
use crate::node_store::FixedPoint;
use crate::places::place_feature;

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("reading OSM PBF: {0}")]
    Pbf(#[from] osmpbf::Error),
    #[error("scratch file i/o: {0}")]
    Io(#[from] io::Error),
}

/// Result of reading a file.
#[derive(Debug, Default)]
pub struct Dataset {
    pub features: Vec<Feature>,
    /// Ways and relations dropped because they were degenerate, unclosed or referenced unknown nodes.
    pub skipped_ways: usize,
}

#[derive(Default)]
struct CollectedWays {
    ways: Vec<RawWay>,
    /// Node lists of ways that are members of a kept relation.
    member_refs: HashMap<i64, Vec<i64>>,
    needed_nodes: HashSet<i64>,
}

/// Reads all roads, buildings, green areas, water and borders from `path`.
///
/// # Errors
/// Returns [`ReadError`] if the file cannot be opened or is not valid PBF.
pub fn read_pbf(path: &Path) -> Result<Dataset, ReadError> {
    let relations = collect_relations(path)?;
    let member_ids: HashSet<i64> = relations
        .iter()
        .flat_map(|r| r.outer.iter().chain(&r.inner))
        .copied()
        .collect();
    let collected = collect_ways(path, &member_ids)?;
    let (mut nodes, places) = collect_nodes(path, &collected.needed_nodes)?;

    let mut dataset = Dataset {
        features: places,
        ..Dataset::default()
    };
    for way in &collected.ways {
        match assemble_way(way, &mut nodes) {
            Some(feature) => dataset.features.push(feature),
            None => dataset.skipped_ways += 1,
        }
    }
    for relation in &relations {
        let features = assemble_relation(relation, &collected.member_refs, &mut nodes);
        if features.is_empty() {
            dataset.skipped_ways += 1;
        }
        dataset.features.extend(features);
    }
    Ok(dataset)
}

fn collect_relations(path: &Path) -> Result<Vec<RawRelation>, ReadError> {
    let mut relations = Vec::new();
    ElementReader::from_path(path)?.for_each(|element| {
        if let Element::Relation(rel) = element {
            relations.extend(classify_relation(&rel));
        }
    })?;
    Ok(relations)
}

fn collect_ways(path: &Path, member_ids: &HashSet<i64>) -> Result<CollectedWays, ReadError> {
    let mut collected = CollectedWays::default();
    ElementReader::from_path(path)?.for_each(|element| {
        let Element::Way(way) = element else { return };
        let is_member = member_ids.contains(&way.id());
        let own_classification = classify_way(&way, is_member);
        if own_classification.is_none() && !is_member {
            return;
        }

        let refs: Vec<i64> = way.refs().collect();
        collected.needed_nodes.extend(refs.iter().copied());
        if is_member {
            collected.member_refs.insert(way.id(), refs.clone());
        }
        if let Some(classified) = own_classification {
            collected.ways.push(RawWay { classified, refs });
        }
    })?;
    Ok(collected)
}

/// The positions of the `needed` nodes, and the named places among all nodes.
fn collect_nodes(
    path: &Path,
    needed: &HashSet<i64>,
) -> Result<(HashMap<i64, LonLat>, Vec<Feature>), ReadError> {
    let mut nodes = HashMap::with_capacity(needed.len());
    let mut places = Vec::new();
    ElementReader::from_path(path)?.for_each(|element| {
        let (id, point) = match &element {
            Element::Node(n) => (
                n.id(),
                FixedPoint {
                    lon: n.decimicro_lon(),
                    lat: n.decimicro_lat(),
                },
            ),
            Element::DenseNode(n) => (
                n.id(),
                FixedPoint {
                    lon: n.decimicro_lon(),
                    lat: n.decimicro_lat(),
                },
            ),
            _ => return,
        };
        if needed.contains(&id) {
            nodes.insert(id, point.to_lonlat());
        }
        let tags: Vec<(&str, &str)> = match &element {
            Element::Node(n) => n.tags().collect(),
            Element::DenseNode(n) => n.tags().collect(),
            _ => return,
        };
        places.extend(place_feature(tags, point));
    })?;
    Ok((nodes, places))
}
