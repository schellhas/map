//! In-memory accumulation of features into the tile pyramid.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;

use mapdata::feature::{Bbox, Feature};

use crate::error::ArchiveError;
use crate::writer::{BuildStats, write_archive};
use crate::{MAX_LEVEL, TileId, lod, simplify};

/// Collects features, then writes them as an `.mtiles` archive.
#[derive(Default)]
pub struct TileBuilder {
    tiles: BTreeMap<TileId, Vec<Feature>>,
    bounds: Option<Bbox>,
}

impl TileBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Store `feature` in the tile holding its bbox centre at every level from its
    /// minimum level down to [`MAX_LEVEL`], simplified per level. Features without
    /// geometry are ignored.
    pub fn add(&mut self, feature: Feature) {
        self.add_levels(feature, 0..=MAX_LEVEL);
    }

    /// Like [`add`](Self::add), but only stores the copies of `feature` whose level lies in
    /// `levels`. Splitting the levels over several builders yields the same tiles as one
    /// builder holding all of them.
    pub fn add_levels(&mut self, feature: Feature, levels: RangeInclusive<u8>) {
        let (Some(bbox), Some(min_level)) = (feature.bbox(), lod::min_level(&feature)) else {
            return;
        };
        self.bounds = Some(self.bounds.map_or(bbox, |known| known.union(&bbox)));
        let center = bbox.center();
        let first = min_level.max(*levels.start());
        let last = (*levels.end()).min(MAX_LEVEL);
        for level in first..=last.min(MAX_LEVEL - 1) {
            if let Some(simplified) = simplify::simplify_feature(&feature, level) {
                self.tiles
                    .entry(TileId::at(level, center))
                    .or_default()
                    .push(simplified);
            }
        }
        // The finest level is stored unsimplified, so the original moves in.
        if first <= last && last == MAX_LEVEL {
            self.tiles
                .entry(TileId::at(MAX_LEVEL, center))
                .or_default()
                .push(feature);
        }
    }

    /// The collected tiles, in id order.
    #[must_use]
    pub fn into_tiles(self) -> BTreeMap<TileId, Vec<Feature>> {
        self.tiles
    }

    /// Write the archive to `path`.
    ///
    /// # Errors
    /// I/O failures or a tile too large for the format.
    pub fn write(self, path: &Path) -> Result<BuildStats, ArchiveError> {
        let bounds = self.bounds.unwrap_or(Bbox {
            min_lon: 0.0,
            min_lat: 0.0,
            max_lon: 0.0,
            max_lat: 0.0,
        });
        write_archive(path, bounds, &self.tiles)
    }
}

#[cfg(test)]
mod tests {
    use mapdata::feature::{Geometry, Kind, LonLat, RoadClass};

    use super::*;

    fn line(kind: Kind, points: &[(f64, f64)]) -> Feature {
        let points = points
            .iter()
            .map(|&(lon, lat)| LonLat { lon, lat })
            .collect();
        Feature {
            kind,
            geometry: Geometry::Line(points),
            names: None,
        }
    }

    fn road(class: RoadClass) -> Feature {
        line(
            Kind::Road {
                class,
                width_m: None,
            },
            &[(8.0, 53.0), (8.01, 53.01)],
        )
    }

    #[test]
    fn feature_is_stored_at_every_level_from_its_minimum() {
        let mut builder = TileBuilder::new();
        builder.add(road(RoadClass::Motorway));
        assert_eq!(builder.tiles.len(), usize::from(MAX_LEVEL - 3 + 1));
        assert!(builder.tiles.keys().all(|id| id.level >= 3));
    }

    #[test]
    fn feature_goes_to_the_tile_of_its_bbox_centre() {
        let mut builder = TileBuilder::new();
        builder.add(road(RoadClass::Path));
        let center = LonLat {
            lon: 8.005,
            lat: 53.005,
        };
        assert!(builder.tiles.contains_key(&TileId::at(MAX_LEVEL, center)));
    }

    #[test]
    fn level_ranges_split_a_feature_without_losing_or_duplicating_copies() {
        let mut whole = TileBuilder::new();
        whole.add(road(RoadClass::Primary));
        let (mut coarse, mut fine) = (TileBuilder::new(), TileBuilder::new());
        coarse.add_levels(road(RoadClass::Primary), 0..=9);
        fine.add_levels(road(RoadClass::Primary), 10..=MAX_LEVEL);
        let mut merged = coarse.into_tiles();
        merged.extend(fine.into_tiles());
        assert_eq!(merged, whole.into_tiles());
    }

    #[test]
    fn levels_above_the_minimum_only_or_empty_ranges_store_nothing() {
        let mut builder = TileBuilder::new();
        builder.add_levels(road(RoadClass::Path), 0..=12);
        assert!(builder.tiles.is_empty(), "path roads start at level 13");
        let (start, end) = (5, 4);
        builder.add_levels(road(RoadClass::Motorway), start..=end);
        assert!(builder.tiles.is_empty());
    }

    #[test]
    fn features_without_geometry_are_ignored() {
        let mut builder = TileBuilder::new();
        builder.add(line(Kind::Water, &[]));
        assert!(builder.tiles.is_empty() && builder.bounds.is_none());
    }

    #[test]
    fn dataset_bounds_grow_with_every_feature() {
        let mut builder = TileBuilder::new();
        builder.add(road(RoadClass::Path));
        builder.add(line(
            Kind::Boundary { admin_level: 2 },
            &[(-5.0, 10.0), (0.0, 20.0)],
        ));
        let b = builder.bounds.unwrap();
        assert_eq!(
            (b.min_lon, b.min_lat, b.max_lon, b.max_lat),
            (-5.0, 10.0, 8.01, 53.01)
        );
    }
}
