//! Conversion of shapefile polygon records into land features.

use mapdata::feature::{Feature, Geometry, Kind, LonLat};
use mapdata::relations::group_polygons;
use shapefile::{Point, Polygon, PolygonRing};

/// Rings need a closing point plus at least three distinct ones to enclose area.
const MIN_RING_POINTS: usize = 3;

/// One land feature per outer ring of `record`, each with the holes it contains.
/// Rings with fewer than three points are dropped.
pub fn land_features(record: &Polygon) -> Vec<Feature> {
    let mut outers = Vec::new();
    let mut inners = Vec::new();
    for ring in record.rings() {
        let Some(points) = open_ring(ring.points()) else {
            continue;
        };
        match ring {
            PolygonRing::Outer(_) => outers.push(points),
            PolygonRing::Inner(_) => inners.push(points),
        }
    }
    group_polygons(outers, inners)
        .into_iter()
        .map(|polygon| Feature {
            kind: Kind::Land,
            geometry: Geometry::Area(polygon),
            names: None,
        })
        .collect()
}

/// Ring points in degrees without the repeated closing point; `None` if degenerate.
fn open_ring(points: &[Point]) -> Option<Vec<LonLat>> {
    let open = match points {
        [first, .., last] if first == last => &points[..points.len() - 1],
        _ => points,
    };
    (open.len() >= MIN_RING_POINTS)
        .then(|| open.iter().map(|p| LonLat { lon: p.x, lat: p.y }).collect())
}
