//! The names of the map, for searching: places, boundaries and the bigger roads, rivers, lakes and
//! parks, gathered from the coarse tiles of the archive.

use std::collections::HashMap;

use mapdata::{LonLat, Names};
use mapmesh::{Label, LabelKind};
use maptiles::Archive;

/// Tiles of this level and coarser are read for names. Finer tiles hold smaller streets and
/// districts and would take far longer to read; a full name index belongs in the archive.
pub const MAX_INDEX_LEVEL: u8 = 11;
/// Two things of the same kind and name closer than this (degrees) count as one: a long street is
/// many ways, and each way is a feature of its own.
const SAME_THING_DEGREES: f64 = 0.15;
/// Boundaries are big and come in several rings (islands, enclaves): rings of the same name this
/// close (degrees) are one boundary.
const SAME_BOUNDARY_DEGREES: f64 = 1.0;
/// A place and the boundary that belongs to it lie closer than this (degrees) to each other.
const NEARBY_BOUNDARY_DEGREES: f64 = 3.0;

/// Something that can be found.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: LabelKind,
    pub names: Names,
    pub position: LonLat,
    /// How big it is in degrees (0 for a point), to choose how far to zoom when flying there.
    pub extent_deg: f64,
    /// The outline of an area (boundary, lake, park), so that it can be shown without loading
    /// its tiles; empty for the rest.
    pub outline: Vec<Vec<LonLat>>,
}

/// Roads of every class are one group, as for selecting.
fn group(kind: LabelKind) -> u8 {
    match kind {
        LabelKind::Place(_) => 0,
        LabelKind::Road(_) => 1,
        LabelKind::River => 2,
        LabelKind::Lake => 3,
        LabelKind::Park => 4,
        LabelKind::Boundary => 5,
    }
}

impl Entry {
    /// The entry of `label`; `None` if it has neither a text position nor an outline.
    #[must_use]
    pub fn of(label: &Label) -> Option<Self> {
        let bounds = mapdata::Bbox::from_points(label.outline.iter().flatten());
        let position = label.anchor.or_else(|| bounds.map(|b| b.center()))?;
        let extent_deg = bounds.map_or(0.0, |b| (b.max_lon - b.min_lon).max(b.max_lat - b.min_lat));
        let is_area = matches!(
            label.kind,
            LabelKind::Boundary | LabelKind::Lake | LabelKind::Park
        );
        Some(Self {
            kind: label.kind,
            names: label.names.clone(),
            position,
            extent_deg,
            outline: if is_area {
                label.outline.clone()
            } else {
                Vec::new()
            },
        })
    }
}

#[derive(Debug, Default)]
pub struct NameIndex {
    entries: Vec<Entry>,
}

impl NameIndex {
    /// The index of `labels`, given with the level of the tile they come from. Things of the same
    /// kind and name that lie close together are one thing: it is kept from the coarsest level it
    /// appears at, and the pieces of its outline from that level are joined.
    pub fn from_labels<'a>(labels: impl IntoIterator<Item = (u8, &'a Label)>) -> Self {
        /// Where a thing was seen: its position, its level and the index of its entry.
        struct Seen {
            position: LonLat,
            level: u8,
            entry: usize,
        }
        let mut seen: HashMap<(u8, String), Vec<Seen>> = HashMap::new();
        let mut entries: Vec<Entry> = Vec::new();
        for (level, label) in labels {
            let Some(entry) = Entry::of(label) else {
                continue;
            };
            let key = (group(entry.kind), entry.names.local.to_lowercase());
            let spots = seen.entry(key).or_default();
            let reach = if entry.kind == LabelKind::Boundary {
                SAME_BOUNDARY_DEGREES
            } else {
                SAME_THING_DEGREES
            };
            let near = |s: &&Seen| {
                (s.position.lon - entry.position.lon).abs() < reach
                    && (s.position.lat - entry.position.lat).abs() < reach
            };
            match spots.iter().find(near) {
                None => {
                    spots.push(Seen {
                        position: entry.position,
                        level,
                        entry: entries.len(),
                    });
                    entries.push(entry);
                }
                Some(known) if known.level == level => {
                    entries[known.entry].outline.extend(entry.outline);
                }
                Some(_) => {} // a finer copy of something already found
            }
        }
        Self { entries }
    }

    /// What to outline for `entry`: its own outline, or for a place the boundaries of the same
    /// name nearby (the local name first, then the English one).
    #[must_use]
    pub fn outlines_for(&self, entry: &Entry) -> Vec<Vec<LonLat>> {
        if !matches!(entry.kind, LabelKind::Place(_)) {
            return entry.outline.clone();
        }
        let nearby = |other: &&Entry| {
            other.kind == LabelKind::Boundary
                && (other.position.lon - entry.position.lon).abs() < NEARBY_BOUNDARY_DEGREES
                && (other.position.lat - entry.position.lat).abs() < NEARBY_BOUNDARY_DEGREES
        };
        let english = |names: &Names| names.english.clone().unwrap_or_else(|| names.local.clone());
        let boundaries: Vec<&Entry> = self.entries.iter().filter(nearby).collect();
        let same_local: Vec<&&Entry> = boundaries
            .iter()
            .filter(|b| b.names.local == entry.names.local)
            .collect();
        let chosen: Vec<&Entry> = if same_local.is_empty() {
            boundaries
                .into_iter()
                .filter(|b| english(&b.names) == english(&entry.names))
                .collect()
        } else {
            same_local.into_iter().copied().collect()
        };
        chosen.into_iter().flat_map(|b| b.outline.clone()).collect()
    }

    /// Reads the names of the tiles of `archive` down to [`MAX_INDEX_LEVEL`], coarsest first (so
    /// that a thing is found at the place of its coarsest, most reliable copy).
    #[must_use]
    pub fn build(archive: &Archive) -> Self {
        let mut ids: Vec<_> = archive
            .tile_ids()
            .filter(|id| id.level <= MAX_INDEX_LEVEL)
            .collect();
        ids.sort();
        let labels: Vec<(u8, Label)> = ids
            .into_iter()
            .filter_map(|id| Some((id.level, archive.read_tile(id).ok()?)))
            .flat_map(|(level, features)| {
                features
                    .iter()
                    .filter_map(Label::of)
                    .map(|label| (level, label))
                    .collect::<Vec<_>>()
            })
            .collect();
        Self::from_labels(labels.iter().map(|(level, label)| (*level, label)))
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn entries(&self) -> &[Entry] {
        &self.entries
    }
}

#[cfg(test)]
mod tests {
    use mapdata::{PlaceClass, RoadClass};

    use super::*;

    fn at(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    fn label(
        kind: LabelKind,
        name: &str,
        anchor: Option<LonLat>,
        outline: Vec<Vec<LonLat>>,
    ) -> Label {
        Label {
            kind,
            names: Names {
                local: name.to_owned(),
                english: None,
            },
            anchor,
            along: None,
            outline,
        }
    }

    #[test]
    fn a_place_is_found_at_its_position() {
        let city = label(
            LabelKind::Place(PlaceClass::City),
            "Tokyo",
            Some(at(139.7, 35.7)),
            vec![],
        );
        let index = NameIndex::from_labels([(5, &city)]);
        assert_eq!(index.len(), 1);
        let entry = &index.entries()[0];
        assert_eq!(entry.position, at(139.7, 35.7));
        assert!(entry.extent_deg.abs() < f64::EPSILON);
    }

    #[test]
    fn a_boundary_is_found_at_the_centre_of_its_outline_with_its_size() {
        let ring = vec![
            at(0.0, 0.0),
            at(4.0, 0.0),
            at(4.0, 2.0),
            at(0.0, 2.0),
            at(0.0, 0.0),
        ];
        let ward = label(LabelKind::Boundary, "Ward", None, vec![ring]);
        let entry = Entry::of(&ward).unwrap();
        assert_eq!(entry.position, at(2.0, 1.0));
        assert!((entry.extent_deg - 4.0).abs() < 1e-9);
        assert_eq!(Entry::of(&label(LabelKind::Lake, "x", None, vec![])), None);
    }

    #[test]
    fn the_pieces_of_one_street_are_one_entry_but_far_apart_namesakes_are_two() {
        let road = |lon: f64, lat: f64| {
            label(
                LabelKind::Road(RoadClass::Primary),
                "Main Street",
                Some(at(lon, lat)),
                vec![],
            )
        };
        let (a, b, c, d) = (
            road(10.0, 50.0),
            road(10.05, 50.02),
            road(10.1, 50.0),
            road(20.0, 40.0),
        );
        let other_class = label(
            LabelKind::Road(RoadClass::Secondary),
            "Main Street",
            Some(at(10.02, 50.01)),
            vec![],
        );
        let index = NameIndex::from_labels([(5, &a), (5, &b), (5, &c), (5, &d), (5, &other_class)]);
        assert_eq!(index.len(), 2, "one near 10/50, one near 20/40");
    }

    #[test]
    fn a_place_and_a_boundary_of_the_same_name_are_both_kept() {
        let place = label(
            LabelKind::Place(PlaceClass::City),
            "Osaka",
            Some(at(135.5, 34.7)),
            vec![],
        );
        let boundary = label(
            LabelKind::Boundary,
            "Osaka",
            None,
            vec![vec![at(135.0, 34.0), at(136.0, 34.0), at(136.0, 35.0)]],
        );
        assert_eq!(
            NameIndex::from_labels([(5, &place), (5, &boundary)]).len(),
            2
        );
    }

    #[test]
    fn an_empty_input_gives_an_empty_index() {
        let index = NameIndex::from_labels([]);
        assert!(index.is_empty());
    }

    #[test]
    fn a_finer_copy_is_dropped_and_the_pieces_of_one_level_are_joined() {
        let piece = |x: f64| {
            label(
                LabelKind::Boundary,
                "Ward",
                None,
                vec![vec![at(x, 0.0), at(x + 1.0, 0.0), at(x + 1.0, 1.0)]],
            )
        };
        let (a, b, finer) = (piece(0.0), piece(0.5), piece(0.2));
        let index = NameIndex::from_labels([(9, &a), (9, &b), (11, &finer)]);
        assert_eq!(index.len(), 1);
        assert_eq!(
            index.entries()[0].outline.len(),
            2,
            "both coarse pieces, not the finer copy"
        );
    }

    #[test]
    fn a_place_is_outlined_by_the_boundary_of_its_name_nearby() {
        let ring = vec![
            at(139.0, 35.0),
            at(140.0, 35.0),
            at(140.0, 36.0),
            at(139.0, 35.0),
        ];
        let place = label(
            LabelKind::Place(PlaceClass::City),
            "渋谷区",
            Some(at(139.7, 35.6)),
            vec![],
        );
        let boundary = label(LabelKind::Boundary, "渋谷区", None, vec![ring.clone()]);
        let elsewhere = label(
            LabelKind::Boundary,
            "渋谷区",
            None,
            vec![vec![at(10.0, 10.0), at(11.0, 10.0), at(11.0, 11.0)]],
        );
        let other = label(LabelKind::Boundary, "新宿区", None, vec![ring.clone()]);
        let index =
            NameIndex::from_labels([(9, &place), (9, &boundary), (9, &elsewhere), (9, &other)]);
        let entry = Entry::of(&place).unwrap();
        assert_eq!(index.outlines_for(&entry), vec![ring]);
        let lake = Entry::of(&label(
            LabelKind::Lake,
            "L",
            Some(at(0.0, 0.0)),
            vec![vec![at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0)]],
        ))
        .unwrap();
        assert_eq!(
            index.outlines_for(&lake).len(),
            1,
            "an area is outlined by itself"
        );
    }
}
