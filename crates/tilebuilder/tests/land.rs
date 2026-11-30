//! `--land` adds the sea/land layer, identically in the in-memory and the disk-based builder.

use std::path::PathBuf;

use mapdata::Kind;
use maptiles::{Archive, TileId};
use tilebuilder::cli::{BuildSettings, Mode};
use tilebuilder::pipeline::build;
use tilebuilder::progress::Progress;

mod common;
use common::{land_zip, test_extract};

fn target_dir() -> PathBuf {
    common::test_dir("land")
}

fn land_tiles(archive: &Archive) -> usize {
    archive
        .tile_ids()
        .filter(|&id: &TileId| {
            archive
                .read_tile(id)
                .unwrap()
                .iter()
                .any(|f| f.kind == Kind::Land)
        })
        .count()
}

#[test]
fn land_polygons_end_up_in_the_archive_with_either_builder() {
    let Some(input) = test_extract() else {
        eprintln!("skipped: data/test-extract.osm.pbf not present");
        return;
    };
    let dir = target_dir();
    let zip = land_zip(&dir);
    let progress = Progress::start();

    let mut counts = Vec::new();
    for (name, mode) in [("memory", Mode::InMemory), ("disk", Mode::OnDisk)] {
        let out = dir.join(format!("{name}.mtiles"));
        let settings = BuildSettings {
            mode,
            work_dir: Some(dir.join(format!("{name}.work"))),
            land: Some(zip.clone()),
            memory_gb: 1.0,
            ..BuildSettings::default()
        };
        build(&input, &out, None, &settings, &progress).unwrap();
        let archive = Archive::open(&out).unwrap();
        let tiles = land_tiles(&archive);
        assert!(tiles > 0, "{name}: land must be stored");
        counts.push(tiles);
    }
    assert_eq!(
        counts[0], counts[1],
        "both builders store land in the same tiles"
    );
}

#[test]
fn a_missing_land_file_is_a_clear_error() {
    let Some(input) = test_extract() else { return };
    let dir = target_dir();
    let settings = BuildSettings {
        mode: Mode::InMemory,
        land: Some(dir.join("does-not-exist.zip")),
        ..BuildSettings::default()
    };
    let error = build(
        &input,
        &dir.join("x.mtiles"),
        None,
        &settings,
        &Progress::start(),
    )
    .unwrap_err();
    assert!(
        format!("{error:#}").contains("does-not-exist.zip"),
        "{error:#}"
    );
}
