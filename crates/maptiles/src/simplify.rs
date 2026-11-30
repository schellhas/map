//! Douglas-Peucker simplification scaled to the tile level.
//!
//! Land pieces are the exception to "tolerance is one pixel": a piece far smaller than a
//! pixel would collapse and vanish, and the pieces tile the continents, so their tolerance
//! never exceeds a fraction of the piece's own extent (see [`LAND_DETAIL_FRACTION`]).

use mapdata::feature::{Bbox, Feature, Geometry, Kind, LonLat, Polygon};

use crate::{MAX_LEVEL, TileId, lod};

/// Tolerance is a 512th of the cell size, i.e. under one pixel of a 512 px tile.
const TOLERANCE_DIVISOR: f64 = 512.0;

/// A land piece keeps detail down to this fraction of its own extent, however coarse the level.
/// At a quarter, every piece the LOD rules admit survives as a polygon of a handful of vertices.
const LAND_DETAIL_FRACTION: f64 = 0.25;

type Planar = (f64, f64);

/// Simplification tolerance in degrees for tiles of `level`.
#[must_use]
pub fn tolerance_deg(level: u8) -> f64 {
    TileId::cell_deg(level) / TOLERANCE_DIVISOR
}

/// `feature` simplified for `level`; `None` if it degenerates at that level.
/// Level [`MAX_LEVEL`] keeps the geometry untouched.
#[must_use]
pub fn simplify_feature(feature: &Feature, level: u8) -> Option<Feature> {
    if level >= MAX_LEVEL {
        return Some(feature.clone());
    }
    let tolerance = tolerance_deg(level);
    let geometry = match &feature.geometry {
        Geometry::Line(points) => {
            let line = simplify_line(points, tolerance);
            if line.len() < 2 {
                return None;
            }
            Geometry::Line(line)
        }
        Geometry::Point(point) => Geometry::Point(*point),
        Geometry::Area(polygon) => {
            let tolerance = area_tolerance(feature.kind, polygon, tolerance);
            Geometry::Area(Polygon {
                outer: simplify_ring(&polygon.outer, tolerance)?,
                holes: polygon
                    .holes
                    .iter()
                    .filter_map(|hole| simplify_ring(hole, tolerance))
                    .collect(),
            })
        }
    };
    Some(Feature {
        kind: feature.kind,
        geometry,
        names: feature
            .names
            .clone()
            .filter(|_| level >= lod::name_min_level(feature)),
    })
}

/// Larger extent in degrees, with longitude shrunk by latitude.
pub(crate) fn ground_extent_deg(bbox: &Bbox) -> f64 {
    let lon_span = (bbox.max_lon - bbox.min_lon) * bbox.center().lat.to_radians().cos();
    lon_span.max(bbox.max_lat - bbox.min_lat)
}

/// `tolerance`, lowered for land so that a small piece does not collapse.
fn area_tolerance(kind: Kind, polygon: &Polygon, tolerance: f64) -> f64 {
    match (kind, Bbox::from_points(&polygon.outer)) {
        (Kind::Land, Some(bbox)) => tolerance.min(ground_extent_deg(&bbox) * LAND_DETAIL_FRACTION),
        _ => tolerance,
    }
}

/// Simplified open polyline; both endpoints are kept.
#[must_use]
pub fn simplify_line(points: &[LonLat], tolerance: f64) -> Vec<LonLat> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let planar = to_planar(points);
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut pending = vec![(0, points.len() - 1)];
    while let Some((first, last)) = pending.pop() {
        if let Some((index, distance)) = farthest_from_chord(&planar, first, last)
            && distance > tolerance
        {
            keep[index] = true;
            pending.push((first, index));
            pending.push((index, last));
        }
    }
    points
        .iter()
        .zip(&keep)
        .filter(|&(_, &kept)| kept)
        .map(|(p, _)| *p)
        .collect()
}

/// Simplified ring (closing point not repeated); `None` below three points.
#[must_use]
pub fn simplify_ring(ring: &[LonLat], tolerance: f64) -> Option<Vec<LonLat>> {
    let mut closed = ring.to_vec();
    closed.push(*ring.first()?);
    let mut simplified = simplify_line(&closed, tolerance);
    simplified.pop();
    (simplified.len() >= 3).then_some(simplified)
}

/// Points with longitude scaled by the cosine of the mid latitude, so distances are isotropic.
fn to_planar(points: &[LonLat]) -> Vec<Planar> {
    let mid_lat = Bbox::from_points(points).map_or(0.0, |b| b.center().lat);
    let scale = mid_lat.to_radians().cos();
    points.iter().map(|p| (p.lon * scale, p.lat)).collect()
}

/// Interior point of `first..last` farthest from the chord, with its distance.
fn farthest_from_chord(points: &[Planar], first: usize, last: usize) -> Option<(usize, f64)> {
    (first + 1..last)
        .map(|i| {
            (
                i,
                distance_to_segment(points[i], points[first], points[last]),
            )
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

fn distance_to_segment(p: Planar, a: Planar, b: Planar) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length_sq = dx * dx + dy * dy;
    let t = if length_sq == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length_sq).clamp(0.0, 1.0)
    };
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

#[cfg(test)]
mod tests {
    use mapdata::feature::Kind;

    use super::*;

    fn p(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    /// A nearly straight line with tiny wiggles.
    fn wiggly(n: usize) -> Vec<LonLat> {
        (0..n)
            .map(|i| p(i as f64 * 0.001, if i % 2 == 0 { 0.0 } else { 1e-6 }))
            .collect()
    }

    fn area(outer: Vec<LonLat>, holes: Vec<Vec<LonLat>>) -> Feature {
        Feature {
            kind: Kind::Green,
            geometry: Geometry::Area(Polygon { outer, holes }),
            names: None,
        }
    }

    #[test]
    fn a_name_is_kept_only_from_the_level_where_it_is_stored() {
        let road = Feature {
            kind: Kind::Road {
                class: mapdata::feature::RoadClass::Residential,
                width_m: None,
            },
            geometry: Geometry::Line(vec![p(8.0, 53.0), p(8.01, 53.0)]),
            names: Some(mapdata::feature::Names {
                local: "Lane".to_owned(),
                english: None,
            }),
        };
        let name_level = lod::name_min_level(&road);
        let at = |level| simplify_feature(&road, level).and_then(|f| f.names);
        assert_eq!(at(name_level - 1), None, "too coarse to read");
        assert_eq!(at(name_level).unwrap().local, "Lane");
        assert_eq!(at(MAX_LEVEL).unwrap().local, "Lane");
    }

    #[test]
    fn line_loses_points_and_keeps_endpoints() {
        let line = wiggly(100);
        let out = simplify_line(&line, 1e-4);
        assert_eq!(out, [line[0], line[99]]);
    }

    #[test]
    fn significant_corner_survives() {
        let line = [p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0)];
        assert_eq!(simplify_line(&line, 0.01), line);
    }

    #[test]
    fn short_lines_are_untouched() {
        let line = [p(0.0, 0.0), p(1.0, 1.0)];
        assert_eq!(simplify_line(&line, 10.0), line);
        assert_eq!(simplify_line(&[], 1.0).len(), 0);
    }

    #[test]
    fn ring_collapses_to_nothing_when_tiny() {
        let tiny = [p(0.0, 0.0), p(1e-9, 0.0), p(1e-9, 1e-9)];
        assert_eq!(simplify_ring(&tiny, 1e-3), None);
        assert_eq!(simplify_ring(&[], 1.0), None);
    }

    #[test]
    fn ring_keeps_its_corners() {
        let square = vec![p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)];
        assert_eq!(simplify_ring(&square, 0.01), Some(square));
    }

    #[test]
    fn degenerate_hole_is_dropped_but_feature_stays() {
        let outer = vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
        let hole = vec![p(5.0, 5.0), p(5.0 + 1e-6, 5.0), p(5.0, 5.0 + 1e-6)];
        let out = simplify_feature(&area(outer.clone(), vec![hole]), 0).unwrap();
        assert_eq!(out.geometry, Geometry::Area(Polygon::simple(outer)));
    }

    #[test]
    fn degenerate_outer_ring_drops_the_feature() {
        let outer = vec![p(0.0, 0.0), p(1e-6, 0.0), p(0.0, 1e-6)];
        assert_eq!(simplify_feature(&area(outer, Vec::new()), 0), None);
    }

    #[test]
    fn small_land_piece_survives_coarse_levels_but_other_areas_do_not() {
        let outer = vec![p(0.0, 0.0), p(0.1, 0.0), p(0.1, 0.1), p(0.0, 0.1)];
        let polygon = Geometry::Area(Polygon::simple(outer));
        let with_kind = |kind| Feature {
            kind,
            geometry: polygon.clone(),
            names: None,
        };
        let land = simplify_feature(&with_kind(Kind::Land), 0).expect("land survives");
        assert_eq!(land.geometry, polygon);
        assert_eq!(simplify_feature(&with_kind(Kind::Green), 0), None);
    }

    #[test]
    fn land_keeps_the_pixel_tolerance_when_the_piece_is_large() {
        let outer = vec![
            p(0.0, 0.0),
            p(60.0, 0.0),
            p(60.0, 60.0),
            p(30.0, 60.2),
            p(0.0, 60.0),
        ];
        let feature = Feature {
            kind: Kind::Land,
            geometry: Geometry::Area(Polygon::simple(outer)),
            names: None,
        };
        let out = simplify_feature(&feature, 0).expect("large piece");
        assert_eq!(
            out.geometry.vertex_count(),
            4,
            "the 0.2 degree bump is below one pixel"
        );
    }

    #[test]
    fn max_level_is_a_no_op() {
        let feature = Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(wiggly(50)),
            names: None,
        };
        assert_eq!(simplify_feature(&feature, MAX_LEVEL), Some(feature));
    }

    #[test]
    fn lower_levels_simplify_more() {
        let feature = Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(wiggly(200)),
            names: None,
        };
        let count = |level| {
            simplify_feature(&feature, level)
                .unwrap()
                .geometry
                .vertex_count()
        };
        assert!(count(0) < 200);
        assert!(count(0) <= count(6));
    }

    #[test]
    fn tolerance_halves_per_level() {
        assert!((tolerance_deg(0) / tolerance_deg(1) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn high_latitude_distances_are_isotropic() {
        // 0.01 degrees of longitude at 80N is only ~0.0017 degrees of ground distance.
        let line = [p(0.0, 80.0), p(0.01, 80.0 + 0.001), p(0.02, 80.0)];
        assert_eq!(simplify_line(&line, 0.002).len(), 2);
        let equator = [p(0.0, 0.0), p(0.01, 0.001), p(0.02, 0.0)];
        assert_eq!(simplify_line(&equator, 0.0005).len(), 3);
    }
}
