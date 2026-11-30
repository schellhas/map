//! The disk-based builder must produce the archive the in-memory builder produces.

use std::path::{Path, PathBuf};

use maptiles::{Archive, TileId};
use tilebuilder::cli::{BuildSettings, Mode};
use tilebuilder::pipeline::build;
use tilebuilder::progress::Progress;

fn target_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/equivalence");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn test_extract() -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test-extract.osm.pbf");
    path.exists().then_some(path)
}

fn tile_keys(archive: &Archive, id: TileId) -> Vec<String> {
    let mut keys: Vec<String> = archive
        .read_tile(id)
        .unwrap()
        .iter()
        .map(|f| format!("{f:?}"))
        .collect();
    keys.sort();
    keys
}

fn assert_same(expected: &Path, actual: &Path) {
    let (expected, actual) = (
        Archive::open(expected).unwrap(),
        Archive::open(actual).unwrap(),
    );
    let mut ids: Vec<TileId> = expected.tile_ids().collect();
    let mut got: Vec<TileId> = actual.tile_ids().collect();
    ids.sort();
    got.sort();
    assert_eq!(ids, got, "set of tiles");
    assert!(ids.len() > 500);
    for id in ids {
        assert_eq!(tile_keys(&expected, id), tile_keys(&actual, id), "{id:?}");
        // The payload size depends on the feature order inside the tile, so it may differ.
        let (e, a) = (expected.entry(id).unwrap(), actual.entry(id).unwrap());
        assert_eq!(
            (e.bounds, e.feature_count),
            (a.bounds, a.feature_count),
            "{id:?} entry"
        );
    }
    assert_eq!(expected.bounds(), actual.bounds());
}

#[test]
fn test_extract_on_disk_equals_in_memory() {
    let Some(input) = test_extract() else {
        eprintln!("data/test-extract.osm.pbf missing, skipping");
        return;
    };
    let dir = target_dir();
    let progress = Progress::start();
    let memory_out = dir.join("memory.mtiles");
    let in_memory = BuildSettings {
        mode: Mode::InMemory,
        ..BuildSettings::default()
    };
    let expected = build(&input, &memory_out, None, &in_memory, &progress).unwrap();

    for (shard_level, partitions, threads) in [(7, 1, 4), (5, 2, 3)] {
        let out = dir.join(format!("disk-{shard_level}.mtiles"));
        let work = dir.join(format!("disk-{shard_level}.work"));
        let on_disk = BuildSettings {
            mode: Mode::OnDisk,
            work_dir: Some(work.clone()),
            land: None,
            threads: Some(threads),
            partitions: Some(partitions),
            shard_level,
            memory_gb: 1.0,
            ..BuildSettings::default()
        };
        let stats = build(&input, &out, None, &on_disk, &progress).unwrap();
        assert_eq!(stats.tiles, expected.tiles);
        assert_eq!(stats.features_stored, expected.features_stored);
        assert_same(&memory_out, &out);
        assert!(!work.exists(), "work directory must be removed on success");
    }
}

#[test]
fn an_unusable_work_directory_fails_before_any_work() {
    let Some(input) = test_extract() else {
        return;
    };
    let dir = target_dir();
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, b"file").unwrap();
    let settings = BuildSettings {
        mode: Mode::OnDisk,
        work_dir: Some(blocker.join("work")),
        ..BuildSettings::default()
    };
    let error = build(
        &input,
        &dir.join("never.mtiles"),
        None,
        &settings,
        &Progress::start(),
    )
    .err()
    .unwrap();
    assert!(error.to_string().contains("cannot create work directory"));
    assert!(!dir.join("never.mtiles").exists());
}
