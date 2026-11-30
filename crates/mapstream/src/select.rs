//! Chooses the tiles that cover the current view at a roughly constant on-screen detail.

use crate::culling::{Bounds, is_visible};
use mapcore::camera::CameraView;
use mapcore::earth::RADIUS_M;
use maptiles::{Archive, MAX_LEVEL, TileId};
use std::collections::{HashSet, VecDeque};
use std::hash::BuildHasher;
use std::sync::Arc;

/// A tile is split while its on-screen edge is longer than this many pixels.
pub const TARGET_TILE_PX: f64 = 400.0;

/// Safety net: never select more tiles than this (coarser tiles win).
pub const MAX_SELECTED_TILES: usize = 2048;

/// Tiles hold features whose geometry can poke outside their cell, so culling
/// uses bounds this many times larger than the cell's.
const CULL_INFLATION: f64 = 2.0;

/// Knows which tiles hold data. A tile can be absent while descendants exist
/// (a building may only appear at the finest level), so refinement walks by
/// [`subtree_exists`](TileIndex::subtree_exists) and drawing needs [`contains`](TileIndex::contains).
pub trait TileIndex {
    /// The tile itself has data (is non-empty).
    fn contains(&self, id: TileId) -> bool;

    /// The tile or any of its descendants has data.
    fn subtree_exists(&self, id: TileId) -> bool;
}

/// Whether `tile` is `root` or lies below it.
fn is_in_subtree(tile: TileId, root: TileId) -> bool {
    tile.level >= root.level && std::iter::successors(Some(tile), TileId::parent).any(|t| t == root)
}

/// Test index: membership is exact, the subtree check scans all tiles.
impl<S: BuildHasher> TileIndex for HashSet<TileId, S> {
    fn contains(&self, id: TileId) -> bool {
        HashSet::contains(self, &id)
    }

    fn subtree_exists(&self, id: TileId) -> bool {
        self.iter().any(|&tile| is_in_subtree(tile, id))
    }
}

/// Index of an archive: every tile and all its ancestors, built once so that
/// subtree queries are a set lookup.
pub struct ArchiveIndex {
    archive: Arc<Archive>,
    with_ancestors: HashSet<TileId>,
}

impl ArchiveIndex {
    #[must_use]
    pub fn new(archive: Arc<Archive>) -> Self {
        let mut with_ancestors = HashSet::new();
        for id in archive.tile_ids() {
            // Stop at the first known ancestor: everything above it is present already.
            let mut next = Some(id);
            while let Some(tile) = next {
                if !with_ancestors.insert(tile) {
                    break;
                }
                next = tile.parent();
            }
        }
        Self {
            archive,
            with_ancestors,
        }
    }

    #[must_use]
    pub fn archive(&self) -> &Arc<Archive> {
        &self.archive
    }
}

impl TileIndex for ArchiveIndex {
    fn contains(&self, id: TileId) -> bool {
        self.archive.entry(id).is_some()
    }

    fn subtree_exists(&self, id: TileId) -> bool {
        self.with_ancestors.contains(&id)
    }
}

/// A tile with data in its subtree that may be visible, with its nominal bounds.
struct Candidate {
    id: TileId,
    bounds: Bounds,
}

/// Selects the tiles to show: the finest tiles whose on-screen size is close
/// to [`TARGET_TILE_PX`], without overlaps (no tile is an ancestor of
/// another). A tile holds everything its descendants hold, so leaves alone are
/// complete. Only tiles with data are emitted; a split tile that is absent
/// (its detail only exists deeper) emits nothing when it is not refined, which
/// is correct level of detail. Ordered by level, then deterministically.
#[must_use]
pub fn select_tiles(index: &impl TileIndex, view: &CameraView) -> Vec<TileId> {
    let mut queue: VecDeque<Candidate> = TileId::roots()
        .into_iter()
        .filter_map(|id| candidate(index, view, id))
        .collect();
    let mut selected = Vec::new();
    while let Some(tile) = queue.pop_front() {
        let children = tile.id.children();
        let refine = tile.id.level < MAX_LEVEL
            && screen_edge_px(&tile, view) > TARGET_TILE_PX
            && children.iter().any(|&child| index.subtree_exists(child));
        if refine {
            let visible: Vec<Candidate> = children
                .into_iter()
                .filter_map(|child| candidate(index, view, child))
                .collect();
            if selected.len() + queue.len() + visible.len() <= MAX_SELECTED_TILES {
                queue.extend(visible);
                continue;
            }
        }
        if index.contains(tile.id) {
            selected.push(tile.id);
        }
    }
    selected
}

fn candidate(index: &impl TileIndex, view: &CameraView, id: TileId) -> Option<Candidate> {
    if !index.subtree_exists(id) {
        return None;
    }
    let bounds = Bounds::of_tile(id);
    let inflated = Bounds {
        radius_m: bounds.radius_m * CULL_INFLATION,
        ..bounds
    };
    is_visible(&inflated, view).then_some(Candidate { id, bounds })
}

/// Approximate length in pixels of the tile's edge on screen.
fn screen_edge_px(tile: &Candidate, view: &CameraView) -> f64 {
    let edge_m = edge_length_m(tile.id);
    if view.map_mode {
        return edge_m / view.meters_per_pixel;
    }
    // Distance to the nearest point of the tile's bounds. Never below the
    // altitude, which also covers a camera inside or right above the tile.
    let to_tile = (tile.bounds.center_ecef + view.earth_center).length();
    let distance = (to_tile - tile.bounds.radius_m).max(view.altitude);
    edge_m / distance * view.viewport.y / (2.0 * view.tan_half_fov)
}

/// The shorter of the tile's north-south and east-west extents in metres, so
/// that narrow polar tiles are not mistaken for large ones.
fn edge_length_m(id: TileId) -> f64 {
    let north_south = TileId::cell_deg(id.level).to_radians() * RADIUS_M;
    let east_west = north_south * id.center().lat.to_radians().cos();
    north_south.min(east_west)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;
    use mapcore::camera::Camera;
    use mapdata::feature::LonLat;

    const VIEWPORT: DVec2 = DVec2::new(1600.0, 900.0);
    const SITE: (f64, f64) = (53.07, 8.8);

    fn view_at(lat_deg: f64, lon_deg: f64, altitude: f64, map_mode: bool) -> CameraView {
        let mut cam = Camera::default();
        cam.look_at(lat_deg.to_radians(), lon_deg.to_radians(), altitude);
        cam.set_map_mode(map_mode);
        cam.view(VIEWPORT)
    }

    /// Every tile down to `world_levels` plus the 3x3 block around `(lat, lon)` down to `deepest`.
    fn index_around(lat: f64, lon: f64, world_levels: u8, deepest: u8) -> HashSet<TileId> {
        let mut index = HashSet::new();
        for level in 0..=deepest {
            let center = TileId::at(level, LonLat { lon, lat });
            for dx in -1i64..=1 {
                for dy in -1i64..=1 {
                    let id = TileId {
                        level,
                        x: u32::try_from(i64::from(center.x) + dx).unwrap_or(u32::MAX),
                        y: u32::try_from(i64::from(center.y) + dy).unwrap_or(u32::MAX),
                    };
                    if id.is_valid() {
                        index.insert(id);
                    }
                }
            }
            if level <= world_levels {
                index.extend(all_tiles(level));
            }
        }
        index
    }

    fn all_tiles(level: u8) -> impl Iterator<Item = TileId> {
        (0..1u32 << level)
            .flat_map(move |y| (0..2u32 << level).map(move |x| TileId { level, x, y }))
    }

    fn is_ancestor(ancestor: TileId, tile: TileId) -> bool {
        std::iter::successors(tile.parent(), TileId::parent).any(|a| a == ancestor)
    }

    fn assert_no_overlap(tiles: &[TileId]) {
        for &a in tiles {
            assert!(
                !tiles.iter().any(|&b| is_ancestor(a, b)),
                "{a:?} overlaps a descendant"
            );
        }
    }

    #[test]
    fn empty_index_selects_nothing() {
        let index = HashSet::new();
        assert_eq!(
            select_tiles(&index, &view_at(SITE.0, SITE.1, 1000.0, false)),
            []
        );
        assert_eq!(
            select_tiles(&index, &view_at(SITE.0, SITE.1, 1000.0, true)),
            []
        );
    }

    #[test]
    fn orbit_selects_a_few_coarse_visible_tiles() {
        let index = index_around(SITE.0, SITE.1, 5, 14);
        let view = view_at(SITE.0, SITE.1, 18_000_000.0, false);
        let tiles = select_tiles(&index, &view);
        assert!(!tiles.is_empty() && tiles.len() < 40, "{}", tiles.len());
        assert!(tiles.iter().all(|t| t.level <= 5));
        assert_no_overlap(&tiles);
        let camera_dir = -view.earth_center.normalize();
        let horizon = (RADIUS_M / -view.earth_center.length()).acos();
        for tile in &tiles {
            let bounds = Bounds::of_tile(*tile);
            let angle = bounds.center_ecef.normalize().dot(camera_dir).acos();
            assert!(
                angle - bounds.radius_m / RADIUS_M <= horizon,
                "{tile:?} is entirely beyond the horizon"
            );
        }
    }

    #[test]
    fn low_altitude_selects_the_finest_level_around_the_camera() {
        let index = index_around(SITE.0, SITE.1, 3, 14);
        let tiles = select_tiles(&index, &view_at(SITE.0, SITE.1, 300.0, false));
        assert_no_overlap(&tiles);
        let under_camera = TileId::at(
            MAX_LEVEL,
            LonLat {
                lon: SITE.1,
                lat: SITE.0,
            },
        );
        assert!(tiles.contains(&under_camera), "{tiles:?}");
        assert!(tiles.iter().all(|t| index.contains(t)));
    }

    #[test]
    fn flat_map_behaves_like_the_globe() {
        let index = index_around(SITE.0, SITE.1, 3, 14);
        let low = select_tiles(&index, &view_at(SITE.0, SITE.1, 300.0, true));
        assert_no_overlap(&low);
        assert!(low.contains(&TileId::at(
            MAX_LEVEL,
            LonLat {
                lon: SITE.1,
                lat: SITE.0
            }
        )));
        let high = select_tiles(&index, &view_at(SITE.0, SITE.1, 30_000_000.0, true));
        assert!(
            !high.is_empty() && high.iter().all(|t| t.level <= 1),
            "{high:?}"
        );
    }

    #[test]
    fn missing_tiles_are_never_emitted_and_leaves_stop_refinement() {
        let mut index = HashSet::new();
        index.extend(TileId::roots());
        let tiles = select_tiles(&index, &view_at(0.0, 0.0, 1_000.0, false));
        assert!(tiles.iter().all(|&t| TileIndex::contains(&index, t)));
        assert!(tiles.iter().all(|t| t.level == 0), "{tiles:?}");
    }

    #[test]
    fn refinement_stops_at_max_level() {
        let index = index_around(SITE.0, SITE.1, 0, MAX_LEVEL);
        for map_mode in [false, true] {
            let tiles = select_tiles(&index, &view_at(SITE.0, SITE.1, 2.0, map_mode));
            assert_ne!(tiles, []);
            assert!(tiles.iter().all(|t| t.level <= MAX_LEVEL));
        }
    }

    #[test]
    fn selection_stays_bounded_at_every_altitude_and_place() {
        let places = [
            (0.0, 0.0),
            (53.07, 8.8),
            (84.0, 10.0),
            (-84.0, -120.0),
            (10.0, 179.99),
            (-30.0, -179.99),
        ];
        for (lat, lon) in places {
            let index = index_around(lat, lon, 6, MAX_LEVEL);
            for map_mode in [false, true] {
                let mut altitude = 2.0;
                while altitude < 40_000_000.0 {
                    let tiles = select_tiles(&index, &view_at(lat, lon, altitude, map_mode));
                    assert!(
                        tiles.len() <= MAX_SELECTED_TILES,
                        "{lat} {lon} {altitude}: {}",
                        tiles.len()
                    );
                    assert_no_overlap(&tiles);
                    altitude *= 1.7;
                }
            }
        }
    }

    #[test]
    fn selection_is_ordered_by_level() {
        let index = index_around(SITE.0, SITE.1, 4, 14);
        let tiles = select_tiles(&index, &view_at(SITE.0, SITE.1, 20_000.0, false));
        assert!(tiles.windows(2).all(|w| w[0].level <= w[1].level));
        assert_eq!(
            tiles,
            select_tiles(&index, &view_at(SITE.0, SITE.1, 20_000.0, false))
        );
    }

    fn sparse_index() -> (HashSet<TileId>, TileId, TileId) {
        let point = LonLat {
            lon: SITE.1,
            lat: SITE.0,
        };
        let deep = TileId::at(MAX_LEVEL, point);
        let mid = TileId::at(
            9,
            LonLat {
                lon: 2.3,
                lat: 48.85,
            },
        );
        ([deep, mid].into(), deep, mid)
    }

    #[test]
    fn sparse_tree_is_traversed_down_to_a_lone_deep_tile() {
        let (index, deep, _) = sparse_index();
        let tiles = select_tiles(&index, &view_at(SITE.0, SITE.1, 100.0, false));
        assert_eq!(tiles, [deep]);
        let flat = select_tiles(&index, &view_at(SITE.0, SITE.1, 100.0, true));
        assert_eq!(flat, [deep]);
    }

    #[test]
    fn absent_coarse_tiles_emit_nothing_from_far_away() {
        let (index, ..) = sparse_index();
        for map_mode in [false, true] {
            let tiles = select_tiles(&index, &view_at(SITE.0, SITE.1, 30_000_000.0, map_mode));
            assert_eq!(tiles, []);
        }
    }

    #[test]
    fn sparse_tile_is_selected_at_its_own_detail() {
        let (index, _, mid) = sparse_index();
        let center = mid.center();
        let tiles = select_tiles(&index, &view_at(center.lat, center.lon, 20_000.0, false));
        assert_eq!(tiles, [mid]);
    }

    #[test]
    fn hash_set_subtree_exists_covers_descendants_only() {
        let (index, deep, _) = sparse_index();
        assert!(TileIndex::subtree_exists(&index, deep));
        assert!(TileIndex::subtree_exists(&index, TileId::roots()[1]));
        assert!(!TileIndex::contains(&index, deep.parent().unwrap()));
        assert!(TileIndex::subtree_exists(&index, deep.parent().unwrap()));
        assert!(!TileIndex::subtree_exists(
            &index,
            TileId {
                level: 5,
                x: 0,
                y: 0
            }
        ));
    }

    #[test]
    fn archive_index_closes_over_ancestors() {
        use mapdata::feature::{Feature, Geometry, Kind, RoadClass};
        use maptiles::TileBuilder;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mapstream-archive-index.mtiles");
        let mut builder = TileBuilder::new();
        builder.add(Feature {
            kind: Kind::Road {
                class: RoadClass::Path,
                width_m: None,
            },
            geometry: Geometry::Line(vec![
                LonLat {
                    lon: 8.8,
                    lat: 53.07,
                },
                LonLat {
                    lon: 8.801,
                    lat: 53.071,
                },
            ]),
            names: None,
        });
        builder.write(&path).unwrap();
        let archive = Arc::new(Archive::open(&path).unwrap());
        let ids: Vec<TileId> = archive.tile_ids().collect();
        let index = ArchiveIndex::new(Arc::clone(&archive));
        assert!(Arc::ptr_eq(index.archive(), &archive));
        for id in ids {
            assert!(index.contains(id) && index.subtree_exists(id));
            for ancestor in std::iter::successors(id.parent(), TileId::parent) {
                assert!(index.subtree_exists(ancestor), "{ancestor:?}");
                assert_eq!(index.contains(ancestor), archive.entry(ancestor).is_some());
            }
        }
        let far = TileId {
            level: 5,
            x: 0,
            y: 0,
        };
        assert!(!index.contains(far) && !index.subtree_exists(far));
        let tiles = select_tiles(&index, &view_at(53.07, 8.8, 100.0, false));
        assert_ne!(tiles, []);
        assert!(tiles.iter().all(|&t| index.contains(t)));
    }
}
