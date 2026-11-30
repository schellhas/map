//! How much land the level-of-detail rules keep, per level, on synthetic land pieces.
//!
//! The pieces mimic the OSM land-polygon dataset: continents are tiled by many small pieces
//! (each far smaller than a pixel at the coarsest levels), plus islands of every size.

use mapdata::feature::{Feature, Geometry, Kind, LonLat, Polygon};
use maptiles::{MAX_LEVEL, lod, simplify};

const PIECE_DEG: f64 = 0.1;
const POINTS_PER_SIDE: usize = 8;
const CONTINENT_PIECES_PER_SIDE: usize = 100;

fn p(lon: f64, lat: f64) -> LonLat {
    LonLat { lon, lat }
}

/// A square piece with `POINTS_PER_SIDE` points per side and a tiny coast-like jitter.
fn piece(lon: f64, lat: f64, size: f64) -> Feature {
    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let mut outer = Vec::new();
    for side in 0..4 {
        let (from, to) = (corners[side], corners[(side + 1) % 4]);
        for step in 0..POINTS_PER_SIDE {
            let t = step as f64 / POINTS_PER_SIDE as f64;
            let jitter = if step % 2 == 1 { 0.01 } else { 0.0 };
            outer.push(p(
                lon + size * (from.0 + (to.0 - from.0) * t + jitter),
                lat + size * (from.1 + (to.1 - from.1) * t + jitter),
            ));
        }
    }
    Feature {
        kind: Kind::Land,
        geometry: Geometry::Area(Polygon::simple(outer)),
        names: None,
    }
}

fn continent() -> Vec<Feature> {
    let n = CONTINENT_PIECES_PER_SIDE;
    (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f64, (i / n) as f64);
            piece(x * PIECE_DEG, y * PIECE_DEG, PIECE_DEG)
        })
        .collect()
}

/// 400 islands in every size decade from 0.0001 to 0.1 degrees.
fn islands() -> Vec<Feature> {
    let mut islands = Vec::new();
    for decade in 0..4 {
        let size = PIECE_DEG / 10_f64.powi(decade);
        for i in 0..400 {
            let lon = 30.0 + f64::from(i % 20) * 0.5;
            let lat = f64::from(decade) * 10.0 + f64::from(i / 20) * 0.5;
            islands.push(piece(lon, lat, size));
        }
    }
    islands
}

fn ring_area(ring: &[LonLat]) -> f64 {
    let twice: f64 = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| a.lon * b.lat - b.lon * a.lat)
        .sum();
    twice.abs() / 2.0
}

fn area(feature: &Feature) -> f64 {
    match &feature.geometry {
        Geometry::Area(polygon) => {
            ring_area(&polygon.outer) - polygon.holes.iter().map(|h| ring_area(h)).sum::<f64>()
        }
        Geometry::Line(_) | Geometry::Point(_) => 0.0,
    }
}

#[derive(Debug)]
struct LevelStats {
    area_fraction: f64,
    vertices: usize,
    pieces: usize,
}

/// What a tile pyramid would store at `level`: pieces whose minimum level has been reached,
/// simplified for the level.
fn stored_at(features: &[Feature], level: u8) -> LevelStats {
    let total: f64 = features.iter().map(area).sum();
    let stored: Vec<Feature> = features
        .iter()
        .filter(|f| lod::min_level(f).is_some_and(|min| min <= level))
        .filter_map(|f| simplify::simplify_feature(f, level))
        .collect();
    LevelStats {
        area_fraction: stored.iter().map(area).sum::<f64>() / total,
        vertices: stored.iter().map(|f| f.geometry.vertex_count()).sum(),
        pieces: stored.len(),
    }
}

fn report(name: &str, features: &[Feature]) -> Vec<LevelStats> {
    let stats: Vec<_> = (0..=MAX_LEVEL).map(|l| stored_at(features, l)).collect();
    for (level, s) in stats.iter().enumerate() {
        println!(
            "{name} level {level:2}: area {:.4}  pieces {:6}  vertices {:7}",
            s.area_fraction, s.pieces, s.vertices
        );
    }
    stats
}

#[test]
fn continents_stay_whole_at_every_level() {
    let land = continent();
    let stats = report("continent", &land);
    for (level, s) in stats.iter().enumerate() {
        assert!(s.area_fraction > 0.99, "level {level}: {s:?}");
        assert_eq!(s.pieces, land.len(), "no piece of a continent may vanish");
    }
}

#[test]
fn continent_vertices_are_bounded_and_grow_with_the_level() {
    let land = continent();
    let stats = report("continent", &land);
    let pieces = land.len();
    // While pieces are smaller than a pixel each one is a plain quadrilateral.
    assert!(stats[..=2].iter().all(|s| s.vertices <= 4 * pieces));
    assert!(stats.windows(2).all(|w| w[0].vertices <= w[1].vertices));
    let full: usize = land.iter().map(|f| f.geometry.vertex_count()).sum();
    assert_eq!(stats[usize::from(MAX_LEVEL)].vertices, full);
}

#[test]
fn islets_wait_for_the_levels_where_they_are_visible() {
    let land = islands();
    let stats = report("islands", &land);
    assert!(
        stats
            .windows(2)
            .all(|w| w[0].area_fraction <= w[1].area_fraction + 1e-12)
    );
    assert!(
        stats[0].area_fraction > 0.99,
        "the large islands dominate the area"
    );
    assert!(
        stats[0].pieces < land.len() / 2,
        "islets are left out of coarse tiles"
    );
    let last = &stats[usize::from(MAX_LEVEL)];
    assert_eq!(last.pieces, land.len());
    assert!((last.area_fraction - 1.0).abs() < 1e-9);
}

#[test]
fn without_the_land_rules_continents_would_vanish_from_orbit() {
    // The same pieces as generic areas: simplified with a one-pixel tolerance, they all collapse.
    let generic: Vec<Feature> = continent()
        .into_iter()
        .map(|f| Feature {
            kind: Kind::Green,
            ..f
        })
        .collect();
    assert_eq!(stored_at(&generic, 0).pieces, 0);
}
