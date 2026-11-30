//! Multipolygon assembly: joins member ways into rings and rings into polygons.
//! Pure functions, independent of the PBF format.

use std::collections::HashMap;

use crate::feature::{Bbox, LonLat, Polygon};

/// Joins way segments (node id lists) end to end into closed rings. Segments are
/// reversed where needed; chains that never close are discarded. A returned ring
/// starts and ends with the same node id.
#[must_use]
pub fn join_rings(ways: &[Vec<i64>]) -> Vec<Vec<i64>> {
    let mut endpoints: HashMap<i64, Vec<usize>> = HashMap::new();
    for (index, way) in ways.iter().enumerate() {
        if way.len() >= 2 {
            endpoints.entry(way[0]).or_default().push(index);
            endpoints.entry(way[way.len() - 1]).or_default().push(index);
        }
    }

    let mut used = vec![false; ways.len()];
    let mut rings = Vec::new();
    for start in 0..ways.len() {
        if used[start] || ways[start].len() < 2 {
            continue;
        }
        used[start] = true;
        let mut ring = ways[start].clone();
        loop {
            if ring.len() >= 4 && ring.first() == ring.last() {
                rings.push(ring);
                break;
            }
            let end = ring[ring.len() - 1];
            let next = endpoints
                .get(&end)
                .and_then(|candidates| candidates.iter().copied().find(|&i| !used[i]));
            let Some(next) = next else { break };
            used[next] = true;
            let way = &ways[next];
            if way[0] == end {
                ring.extend_from_slice(&way[1..]);
            } else {
                ring.extend(way.iter().rev().skip(1));
            }
        }
    }
    rings
}

/// Ray-casting point-in-polygon test (planar, in degrees).
#[must_use]
pub fn point_in_ring(point: LonLat, ring: &[LonLat]) -> bool {
    let mut inside = false;
    let mut previous = ring[ring.len().saturating_sub(1)];
    for &current in ring {
        let crosses = (current.lat > point.lat) != (previous.lat > point.lat);
        if crosses {
            let t = (point.lat - current.lat) / (previous.lat - current.lat);
            if point.lon < current.lon + t * (previous.lon - current.lon) {
                inside = !inside;
            }
        }
        previous = current;
    }
    inside
}

/// Turns outer and inner rings into polygons: every outer ring becomes a polygon, and each
/// inner ring is a hole of the smallest outer ring containing it. Rings without a home are dropped.
#[must_use]
pub fn group_polygons(outers: Vec<Vec<LonLat>>, inners: Vec<Vec<LonLat>>) -> Vec<Polygon> {
    let bounds: Vec<Option<Bbox>> = outers
        .iter()
        .map(Vec::as_slice)
        .map(Bbox::from_points)
        .collect();
    let mut polygons: Vec<Polygon> = outers.into_iter().map(Polygon::simple).collect();

    for inner in inners {
        let Some(&probe) = inner.first() else {
            continue;
        };
        let owner = polygons
            .iter()
            .enumerate()
            .filter(|(i, polygon)| {
                bounds[*i].is_some_and(|b| b.contains(probe))
                    && point_in_ring(probe, &polygon.outer)
            })
            .min_by(|(a, _), (b, _)| {
                let area = |i: usize| bounds[i].map_or(f64::MAX, |b| b.area());
                area(*a).total_cmp(&area(*b))
            })
            .map(|(i, _)| i);
        if let Some(owner) = owner {
            polygons[owner].holes.push(inner);
        }
    }
    polygons
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ll(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    fn square(x: f64, y: f64, size: f64) -> Vec<LonLat> {
        vec![
            ll(x, y),
            ll(x + size, y),
            ll(x + size, y + size),
            ll(x, y + size),
        ]
    }

    #[test]
    fn closed_way_is_its_own_ring() {
        assert_eq!(join_rings(&[vec![1, 2, 3, 1]]), vec![vec![1, 2, 3, 1]]);
    }

    #[test]
    fn segments_are_joined_regardless_of_direction_or_order() {
        // ring 1-2-3-4-1 split into three ways: [1,2], [4,3] (reversed), [4,1] and [2,3] in any order
        let rings = join_rings(&[vec![1, 2], vec![4, 3], vec![4, 1], vec![2, 3]]);
        assert_eq!(rings.len(), 1);
        let ring = &rings[0];
        assert_eq!(ring.first(), ring.last());
        assert_eq!(ring.len(), 5);
        let mut nodes: Vec<_> = ring[..4].to_vec();
        nodes.sort_unstable();
        assert_eq!(nodes, vec![1, 2, 3, 4]);
    }

    #[test]
    fn unclosed_chains_are_dropped() {
        assert_eq!(
            join_rings(&[vec![1, 2], vec![2, 3]]),
            Vec::<Vec<i64>>::new()
        );
        assert_eq!(join_rings(&[]), Vec::<Vec<i64>>::new());
    }

    #[test]
    fn two_separate_rings_are_both_found() {
        let rings = join_rings(&[vec![1, 2, 3, 1], vec![10, 11], vec![11, 12, 10]]);
        assert_eq!(rings.len(), 2);
    }

    #[test]
    fn point_in_ring_handles_concave_shapes() {
        let l_shape = vec![
            ll(0.0, 0.0),
            ll(2.0, 0.0),
            ll(2.0, 1.0),
            ll(1.0, 1.0),
            ll(1.0, 2.0),
            ll(0.0, 2.0),
        ];
        assert!(point_in_ring(ll(0.5, 1.5), &l_shape));
        assert!(point_in_ring(ll(1.5, 0.5), &l_shape));
        assert!(!point_in_ring(ll(1.5, 1.5), &l_shape));
        assert!(!point_in_ring(ll(-1.0, 0.5), &l_shape));
    }

    #[test]
    fn holes_go_to_their_outer_ring() {
        let polygons = group_polygons(vec![square(0.0, 0.0, 10.0)], vec![square(2.0, 2.0, 1.0)]);
        assert_eq!(polygons.len(), 1);
        assert_eq!(polygons[0].holes.len(), 1);
    }

    #[test]
    fn island_in_a_lake_is_a_separate_polygon_and_holes_pick_the_smallest_outer() {
        let lake = square(0.0, 0.0, 10.0);
        let island = square(4.0, 4.0, 2.0);
        let pond_on_island = square(4.5, 4.5, 0.5);
        let polygons = group_polygons(
            vec![lake, island],
            vec![square(3.0, 3.0, 4.0), pond_on_island],
        );
        assert_eq!(polygons.len(), 2);
        assert_eq!(
            polygons[0].holes.len(),
            1,
            "the ring around the island is the lake's hole"
        );
        assert_eq!(
            polygons[1].holes.len(),
            1,
            "the pond belongs to the smaller island"
        );
    }

    #[test]
    fn orphan_inner_rings_are_dropped() {
        let polygons = group_polygons(vec![square(0.0, 0.0, 1.0)], vec![square(5.0, 5.0, 1.0)]);
        assert_eq!(polygons[0].holes, Vec::<Vec<LonLat>>::new());
    }
}
