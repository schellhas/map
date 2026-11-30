//! Smoke test against a real archive (`data/test-extract.mtiles`). Skipped when the file has not
//! been built locally (it is git-ignored); see the README for how to build it.

use std::path::Path;
use std::sync::Arc;

use glam::DVec2;
use mapcore::camera::Camera;
use mapstream::select::{ArchiveIndex, select_tiles};
use maptiles::Archive;

const ARCHIVE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/test-extract.mtiles"
);

#[test]
fn selection_over_the_test_extract_is_sensible_at_every_altitude() {
    if !Path::new(ARCHIVE).exists() {
        eprintln!("skipped: {ARCHIVE} not built");
        return;
    }
    let archive = Arc::new(Archive::open(Path::new(ARCHIVE)).unwrap());
    // Look at a place that really has data (the dataset centre may lie in a gap).
    let finest = archive
        .tile_ids()
        .filter(|id| id.level == maptiles::MAX_LEVEL)
        .min()
        .unwrap();
    let center = finest.center();
    let index = ArchiveIndex::new(archive);

    let mut previous_deepest = 0;
    for altitude in [
        18_000_000.0,
        1_000_000.0,
        100_000.0,
        40_000.0,
        5_000.0,
        500.0,
        2.0,
    ] {
        let mut camera = Camera::default();
        camera.look_at(center.lat.to_radians(), center.lon.to_radians(), altitude);
        let tiles = select_tiles(&index, &camera.view(DVec2::new(1600.0, 900.0)));
        let deepest = tiles.iter().map(|t| t.level).max().unwrap_or(0);
        eprintln!(
            "altitude {altitude:>12.0} m: {:>4} tiles, deepest level {deepest}",
            tiles.len()
        );
        assert!(tiles.len() <= mapstream::select::MAX_SELECTED_TILES);
        assert!(
            deepest >= previous_deepest,
            "zooming in must not select coarser tiles"
        );
        previous_deepest = deepest;
    }
    assert!(
        previous_deepest >= 13,
        "at 2 m the finest tiles must be selected"
    );
}
