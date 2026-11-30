//! Smoke tests against the real `land-polygons-split-4326.zip`; skipped when it is absent.

use std::path::{Path, PathBuf};

use mapdata::feature::{Feature, Geometry, LonLat};
use mapland::LandReader;
use maptiles::{MAX_LEVEL, lod, simplify};

/// Pieces read per test: enough to be representative, quick enough for a test run.
const SAMPLE: usize = 20_000;

fn dataset() -> Option<PathBuf> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/land-polygons-split-4326.zip");
    path.exists().then_some(path)
}

fn sample(path: &Path) -> Vec<Feature> {
    LandReader::open(path)
        .expect("open dataset")
        .take(SAMPLE)
        .collect::<Result<_, _>>()
        .expect("read pieces")
}

fn ring_area(ring: &[LonLat]) -> f64 {
    let twice: f64 = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| a.lon * b.lat - b.lon * a.lat)
        .sum();
    twice.abs() / 2.0
}

/// Area in square degrees, weighted by the cosine of the latitude so that it approximates the
/// true area on the sphere (plain square degrees grossly overweight the polar regions).
fn area(feature: &Feature) -> f64 {
    let weight = feature
        .bbox()
        .map_or(0.0, |b| b.center().lat.to_radians().cos());
    match &feature.geometry {
        Geometry::Area(p) => {
            weight * (ring_area(&p.outer) - p.holes.iter().map(|h| ring_area(h)).sum::<f64>())
        }
        Geometry::Line(_) | Geometry::Point(_) => 0.0,
    }
}

#[test]
fn first_pieces_are_valid_degrees() {
    let Some(path) = dataset() else { return };
    let pieces = sample(&path);
    assert_ne!(pieces.len(), 0);
    for piece in &pieces {
        let bbox = piece.bbox().expect("geometry");
        assert!(bbox.min_lon >= -180.0 && bbox.max_lon <= 180.0, "{bbox:?}");
        assert!(bbox.min_lat >= -90.0 && bbox.max_lat <= 90.0, "{bbox:?}");
    }
}

#[test]
fn level_of_detail_keeps_the_land_of_real_pieces() {
    let Some(path) = dataset() else { return };
    let pieces = sample(&path);
    let total: f64 = pieces.iter().map(area).sum();
    for level in 0..=MAX_LEVEL {
        let stored: Vec<Feature> = pieces
            .iter()
            .filter(|f| lod::min_level(f).is_some_and(|min| min <= level))
            .filter_map(|f| simplify::simplify_feature(f, level))
            .collect();
        let fraction = stored.iter().map(area).sum::<f64>() / total;
        let vertices: usize = stored.iter().map(|f| f.geometry.vertex_count()).sum();
        println!(
            "level {level:2}: area {fraction:.4}  pieces {:6}  vertices {vertices:8}",
            stored.len()
        );
        assert!(
            fraction > 0.9,
            "level {level} keeps only {fraction:.3} of the land"
        );
    }
}

/// Whole-dataset statistics for the coarse levels (slow: reads every piece). Run with
/// `cargo test -p mapland --test real_data --release -- --ignored --nocapture`.
#[test]
#[ignore = "reads the whole 1.3 GB shapefile"]
fn full_dataset_coarse_level_statistics() {
    const LEVELS: usize = 7;
    let Some(path) = dataset() else { return };
    let (mut total, mut pieces) = (0.0, 0usize);
    let mut retained = [0.0f64; LEVELS];
    let mut kept_pieces = [0usize; LEVELS];
    let mut kept_vertices = [0usize; LEVELS];
    for feature in LandReader::open(&path).expect("open dataset") {
        let feature = feature.expect("read piece");
        let size = area(&feature);
        total += size;
        pieces += 1;
        for level in 0..LEVELS {
            let level_u8 = u8::try_from(level).unwrap();
            let stored = lod::min_level(&feature)
                .filter(|&min| min <= level_u8)
                .and_then(|_| simplify::simplify_feature(&feature, level_u8));
            if let Some(stored) = stored {
                retained[level] += area(&stored);
                kept_pieces[level] += 1;
                kept_vertices[level] += stored.geometry.vertex_count();
            }
        }
    }
    println!("pieces {pieces}, total area {total:.1} deg^2");
    for level in 0..LEVELS {
        println!(
            "level {level}: area kept {:.4}  pieces {:8}  vertices {:9}",
            retained[level] / total,
            kept_pieces[level],
            kept_vertices[level]
        );
    }
}
