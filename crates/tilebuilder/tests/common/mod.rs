//! Helpers shared by the integration tests.
#![allow(dead_code)]

use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use maptiles::{Archive, TileId};
use shapefile::{Point, PolygonRing, ShapeWriter};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A fresh-ish directory under `target/test-tmp` for one test.
pub fn test_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join(name);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A small OSM extract used by the real-data tests (`data/test-extract.osm.pbf`), if present.
pub fn test_extract() -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test-extract.osm.pbf");
    path.exists().then_some(path)
}

/// A zip with one land polygon: a 0.2 degree square.
pub fn land_zip(dir: &Path) -> PathBuf {
    let ring = vec![
        Point::new(8.7, 53.0),
        Point::new(8.7, 53.2),
        Point::new(8.9, 53.2),
        Point::new(8.9, 53.0),
    ];
    let polygon = shapefile::Polygon::with_rings(vec![PolygonRing::Outer(ring)]);
    let mut cursor = Cursor::new(Vec::new());
    let mut writer = ShapeWriter::new(&mut cursor);
    writer.write_shape(&polygon).unwrap();
    writer.finalize().unwrap();
    drop(writer);

    let path = dir.join("land.zip");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    zip.start_file(
        "land.shp",
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(&cursor.into_inner()).unwrap();
    zip.finish().unwrap();
    path
}

/// Asserts that two archives hold the same tiles with the same features (in any order).
pub fn assert_same_archive(expected: &Path, actual: &Path) {
    let (expected, actual) = (
        Archive::open(expected).unwrap(),
        Archive::open(actual).unwrap(),
    );
    let sorted = |archive: &Archive| {
        let mut ids: Vec<TileId> = archive.tile_ids().collect();
        ids.sort();
        ids
    };
    let ids = sorted(&expected);
    assert_eq!(ids, sorted(&actual), "set of tiles");
    for id in ids {
        let keys = |archive: &Archive| {
            let mut keys: Vec<String> = archive
                .read_tile(id)
                .unwrap()
                .iter()
                .map(|f| format!("{f:?}"))
                .collect();
            keys.sort();
            keys
        };
        assert_eq!(keys(&expected), keys(&actual), "{id:?}");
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
