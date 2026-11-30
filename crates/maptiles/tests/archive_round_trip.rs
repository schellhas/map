//! Builds a small archive, reopens it and checks index and decoded content.

use std::fs;
use std::path::PathBuf;

use mapdata::feature::{Feature, Geometry, Kind, LonLat, Polygon, RoadClass};
use maptiles::{Archive, ArchiveError, MAX_LEVEL, TileBuilder, TileId};

const TOLERANCE: f64 = 1e-7;
const HEADER_LEN: usize = 64;

fn p(lon: f64, lat: f64) -> LonLat {
    LonLat { lon, lat }
}

fn target_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn square(kind: Kind, lon: f64, lat: f64, size: f64) -> Feature {
    let outer = vec![
        p(lon, lat),
        p(lon + size, lat),
        p(lon + size, lat + size),
        p(lon, lat + size),
    ];
    Feature {
        kind,
        geometry: Geometry::Area(Polygon::simple(outer)),
        names: None,
    }
}

fn line(kind: Kind, points: &[(f64, f64)]) -> Feature {
    let points = points.iter().map(|&(lon, lat)| p(lon, lat)).collect();
    Feature {
        kind,
        geometry: Geometry::Line(points),
        names: None,
    }
}

struct Sample {
    country: Feature,
    lake: Feature,
    motorway: Feature,
    residential: Feature,
    building: Feature,
    pond: Feature,
}

impl Sample {
    fn new() -> Self {
        Self {
            country: square(Kind::Boundary { admin_level: 2 }, 10.0, 45.0, 10.0),
            lake: square(Kind::Water, -110.0, 35.0, 20.0),
            motorway: line(
                Kind::Road {
                    class: RoadClass::Motorway,
                    width_m: Some(12.5),
                },
                &[(100.0, -30.0), (100.4, -29.5), (100.9, -29.9)],
            ),
            residential: line(
                Kind::Road {
                    class: RoadClass::Residential,
                    width_m: None,
                },
                &[(13.40, 52.50), (13.41, 52.51), (13.42, 52.50)],
            ),
            building: square(
                Kind::Building {
                    height_m: Some(9.5),
                },
                8.8,
                53.07,
                0.00004, // a shed: only the finest level shows it
            ),
            pond: square(Kind::Water, 2.35, 48.85, 0.0003),
        }
    }

    fn all(&self) -> [&Feature; 6] {
        [
            &self.country,
            &self.lake,
            &self.motorway,
            &self.residential,
            &self.building,
            &self.pond,
        ]
    }
}

fn build(name: &str, sample: &Sample) -> (PathBuf, maptiles::BuildStats) {
    let mut builder = TileBuilder::new();
    for feature in sample.all() {
        builder.add(feature.clone());
    }
    let path = target_file(name);
    let stats = builder.write(&path).unwrap();
    (path, stats)
}

/// Every feature stored at `level`, found by scanning all cells of that level.
fn features_at_level(archive: &Archive, level: u8) -> Vec<Feature> {
    let (columns, rows) = (1u32 << (level + 1), 1u32 << level);
    let mut found = Vec::new();
    for x in 0..columns {
        for y in 0..rows {
            let id = TileId { level, x, y };
            if archive.entry(id).is_some() {
                found.extend(archive.read_tile(id).unwrap());
            }
        }
    }
    found
}

fn centre_tile(level: u8, feature: &Feature) -> TileId {
    TileId::at(level, feature.bbox().unwrap().center())
}

fn assert_same_feature(actual: &Feature, expected: &Feature) {
    assert_eq!(actual.kind, expected.kind);
    let (a, e) = (
        actual.geometry.bbox().unwrap(),
        expected.geometry.bbox().unwrap(),
    );
    for (x, y) in [
        (a.min_lon, e.min_lon),
        (a.min_lat, e.min_lat),
        (a.max_lon, e.max_lon),
        (a.max_lat, e.max_lat),
    ] {
        assert!((x - y).abs() <= TOLERANCE, "{x} vs {y}");
    }
    assert_eq!(
        actual.geometry.vertex_count(),
        expected.geometry.vertex_count()
    );
}

#[test]
fn stats_and_index_describe_the_written_tiles() {
    let sample = Sample::new();
    let (path, stats) = build("small.mtiles", &sample);
    let archive = Archive::open(&path).unwrap();

    // country 0..=14, lake 1..=14, motorway 3..=14, residential 12..=14, building and pond 14.
    let expected_features = 15 + 14 + 12 + 3 + 1 + 1;
    assert_eq!(stats.features_stored, expected_features);
    assert_eq!(stats.tiles, archive.tile_count());
    assert_eq!(stats.bytes, fs::metadata(&path).unwrap().len());

    let bounds = archive.bounds();
    assert_eq!((bounds.min_lon, bounds.max_lon), (-110.0, 100.9));
    assert_eq!((bounds.min_lat, bounds.max_lat), (-30.0, 55.0));

    let building_tile = centre_tile(MAX_LEVEL, &sample.building);
    let entry = archive
        .entry(building_tile)
        .expect("building tile is indexed");
    assert_eq!(entry.feature_count, 1);
    assert!(entry.stored_len > 0);
    let tight = entry.bounds;
    assert!(tight.min_lon <= 8.8 && tight.max_lon >= 8.80004);
    assert!(tight.min_lat <= 53.07 && tight.max_lat >= 53.07004);
}

#[test]
fn coarse_levels_hold_only_big_features() {
    let sample = Sample::new();
    let (path, _) = build("levels.mtiles", &sample);
    let archive = Archive::open(&path).unwrap();

    let level0 = features_at_level(&archive, 0);
    assert_eq!(level0.len(), 1);
    assert_same_feature(&level0[0], &sample.country);

    let level3 = features_at_level(&archive, 3);
    let kinds: Vec<_> = level3.iter().map(|f| f.kind).collect();
    assert_eq!(level3.len(), 3, "country, lake and motorway: {kinds:?}");
    assert!(!kinds.iter().any(|k| matches!(k, Kind::Building { .. })));
}

#[test]
fn finest_level_contains_everything_unsimplified() {
    let sample = Sample::new();
    let (path, _) = build("finest.mtiles", &sample);
    let archive = Archive::open(&path).unwrap();

    for expected in sample.all() {
        let tile = archive.read_tile(centre_tile(MAX_LEVEL, expected)).unwrap();
        let actual = tile
            .iter()
            .find(|f| f.kind == expected.kind)
            .expect("feature present at MAX_LEVEL");
        assert_same_feature(actual, expected);
        let (Geometry::Line(a), Geometry::Line(e)) = (&actual.geometry, &expected.geometry) else {
            continue;
        };
        for (x, y) in a.iter().zip(e) {
            assert!((x.lon - y.lon).abs() <= TOLERANCE && (x.lat - y.lat).abs() <= TOLERANCE);
        }
    }
}

#[test]
fn small_features_are_absent_from_coarse_tiles() {
    let sample = Sample::new();
    let (path, _) = build("absent.mtiles", &sample);
    let archive = Archive::open(&path).unwrap();
    assert!(
        archive
            .entry(centre_tile(11, &sample.residential))
            .is_none()
    );
    assert!(
        archive
            .entry(centre_tile(12, &sample.residential))
            .is_some()
    );
    assert!(archive.entry(centre_tile(13, &sample.building)).is_none());
}

#[test]
fn missing_tiles_are_reported() {
    let (path, _) = build("missing.mtiles", &Sample::new());
    let archive = Archive::open(&path).unwrap();
    let nowhere = TileId {
        level: MAX_LEVEL,
        x: 0,
        y: 0,
    };
    assert!(archive.entry(nowhere).is_none());
    assert!(
        matches!(archive.read_tile(nowhere), Err(ArchiveError::MissingTile(id)) if id == nowhere)
    );
}

#[test]
fn empty_archive_opens() {
    let path = target_file("empty.mtiles");
    let stats = TileBuilder::new().write(&path).unwrap();
    assert_eq!((stats.tiles, stats.features_stored), (0, 0));
    let archive = Archive::open(&path).unwrap();
    assert_eq!(archive.tile_count(), 0);
}

#[test]
fn archive_can_be_shared_between_threads() {
    let sample = Sample::new();
    let (path, _) = build("shared.mtiles", &sample);
    let archive = std::sync::Arc::new(Archive::open(&path).unwrap());
    let tile = centre_tile(MAX_LEVEL, &sample.building);
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let archive = std::sync::Arc::clone(&archive);
            std::thread::spawn(move || archive.read_tile(tile).unwrap().len())
        })
        .collect();
    for worker in workers {
        assert_eq!(worker.join().unwrap(), 1);
    }
}

#[test]
fn damaged_files_are_rejected_with_errors() {
    let (path, _) = build("damaged.mtiles", &Sample::new());
    let bytes = fs::read(&path).unwrap();

    let write = |name: &str, data: &[u8]| {
        let path = target_file(name);
        fs::write(&path, data).unwrap();
        path
    };

    let mut bad_magic = bytes.clone();
    bad_magic[0] = b'X';
    assert!(matches!(
        Archive::open(&write("bad_magic.mtiles", &bad_magic)),
        Err(ArchiveError::BadMagic)
    ));

    let short = write("short.mtiles", &bytes[..20]);
    assert!(matches!(
        Archive::open(&short),
        Err(ArchiveError::Corrupt(_))
    ));

    let cut_index = write("cut_index.mtiles", &bytes[..bytes.len() - 10]);
    assert!(matches!(
        Archive::open(&cut_index),
        Err(ArchiveError::Corrupt(_))
    ));

    assert!(matches!(
        Archive::open(&target_file("does_not_exist.mtiles")),
        Err(ArchiveError::Io(_))
    ));
}

#[test]
fn corrupt_payload_surfaces_as_a_tile_error() {
    let sample = Sample::new();
    let (path, _) = build("payload.mtiles", &sample);
    // Tiles are stored in id order, so the level-0 tile owns the first payload.
    let first = centre_tile(0, &sample.country);
    let first_len = Archive::open(&path)
        .unwrap()
        .entry(first)
        .unwrap()
        .stored_len as usize;

    let mut bytes = fs::read(&path).unwrap();
    bytes[HEADER_LEN..HEADER_LEN + first_len].fill(0xff);
    let damaged = target_file("payload_damaged.mtiles");
    fs::write(&damaged, bytes).unwrap();

    let archive = Archive::open(&damaged).unwrap();
    assert!(matches!(
        archive.read_tile(first),
        Err(ArchiveError::Codec(_))
    ));
    let intact = centre_tile(MAX_LEVEL, &sample.building);
    assert_eq!(archive.read_tile(intact).unwrap().len(), 1);
}
