//! OSM shapes as map geometry: lines of ways and the outlines of areas, with holes.

use crate::clip::clip_polygon;
use crate::extract::{Extract, Relation, Role, Way};
use crate::project::Area;
use light::geom::{Point, Polygon};

pub struct Geometry<'a> {
    pub data: &'a Extract,
    pub area: &'a Area,
}

impl Geometry<'_> {
    /// The points of a way in metres. Nodes the extract does not have are left out.
    pub fn line(&self, way: &Way) -> Vec<Point> {
        way.refs.iter().filter_map(|r| self.data.nodes.get(r)).map(|n| self.area.project(n.lat, n.lon)).collect()
    }

    pub fn is_closed(way: &Way) -> bool {
        way.refs.len() >= 4 && way.refs.first() == way.refs.last()
    }

    /// The outline of a closed way, without the repeated last point.
    pub fn outline(&self, way: &Way) -> Vec<Point> {
        let mut points = self.line(way);
        if Self::is_closed(way) {
            points.pop();
        }
        points
    }

    /// The area of a relation (a multipolygon or a boundary): every outer ring, with the inner
    /// rings that lie wholly inside the map cut out of it, cut to the map.
    pub fn areas(&self, relation: &Relation) -> Vec<Vec<Point>> {
        let rings = |role: Role| {
            let ways: Vec<&Way> = relation.ways.iter().filter(|(_, r)| *r == role).filter_map(|(id, _)| self.data.ways.get(id)).collect();
            join_rings(&ways).into_iter().map(|ring| self.project_ring(&ring)).collect::<Vec<_>>()
        };
        let inner_rings: Vec<Vec<Point>> = rings(Role::Inner).into_iter().filter(|ring| ring.iter().all(|&p| self.area.bounds().contains(p))).collect();
        rings(Role::Outer)
            .into_iter()
            .filter_map(|outer| {
                let clipped = clip_polygon(&outer, self.area.bounds());
                if clipped.len() < 3 {
                    return None;
                }
                let holes: Vec<&Vec<Point>> = inner_rings.iter().filter(|h| Polygon::new(clipped.clone()).contains(h[0])).collect();
                Some(with_holes(clipped, &holes))
            })
            .collect()
    }

    fn project_ring(&self, refs: &[i64]) -> Vec<Point> {
        refs.iter().filter_map(|r| self.data.nodes.get(r)).map(|n| self.area.project(n.lat, n.lon)).collect()
    }
}

/// Joins ways that share end nodes into closed rings (as lists of node ids). Open leftovers are dropped.
pub fn join_rings(ways: &[&Way]) -> Vec<Vec<i64>> {
    let mut pool: Vec<Vec<i64>> = ways.iter().map(|w| w.refs.clone()).filter(|r| r.len() >= 2).collect();
    let mut rings = Vec::new();
    while let Some(mut chain) = pool.pop() {
        while chain.first() != chain.last() {
            let (head, tail) = (chain[0], chain[chain.len() - 1]);
            let Some(at) = pool.iter().position(|c| [c[0], c[c.len() - 1]].iter().any(|e| *e == tail || *e == head)) else { break };
            let mut next = pool.swap_remove(at);
            if next[0] == tail {
                chain.extend(next.drain(1..));
            } else if next[next.len() - 1] == tail {
                next.reverse();
                chain.extend(next.drain(1..));
            } else if next[next.len() - 1] == head {
                next.pop();
                next.extend(chain);
                chain = next;
            } else {
                next.reverse();
                next.pop();
                next.extend(chain);
                chain = next;
            }
        }
        if chain.len() >= 4 && chain.first() == chain.last() {
            chain.pop();
            rings.push(chain);
        }
    }
    rings
}

/// Signed area: positive when the points run clockwise on the screen.
fn signed_area(points: &[Point]) -> f32 {
    points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f32>() / 2.0
}

/// One outline with holes: each hole is joined to the outline by a seam (a cut that runs there and
/// back), which a filled polygon shows as a hole when the hole runs the other way round.
pub fn with_holes(outer: Vec<Point>, holes: &[&Vec<Point>]) -> Vec<Point> {
    let clockwise = signed_area(&outer) > 0.0;
    let mut outline = outer;
    for hole in holes {
        let mut hole: Vec<Point> = (*hole).clone();
        if (signed_area(&hole) > 0.0) == clockwise {
            hole.reverse();
        }
        let (i, j) = nearest_pair(&outline, &hole);
        let mut spliced = outline[..=i].to_vec();
        spliced.extend(hole[j..].iter().chain(hole[..=j].iter()));
        spliced.extend_from_slice(&outline[i..]);
        outline = spliced;
    }
    outline
}

/// The indices of the closest pair of points, one from each list.
fn nearest_pair(a: &[Point], b: &[Point]) -> (usize, usize) {
    let mut best = (0, 0, f32::MAX);
    for (i, p) in a.iter().enumerate() {
        for (j, q) in b.iter().enumerate() {
            let d = p.distance(*q);
            if d < best.2 {
                best = (i, j, d);
            }
        }
    }
    (best.0, best.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::Tags;

    fn way(refs: &[i64]) -> Way {
        Way { tags: Tags::default(), refs: refs.to_vec() }
    }

    fn sorted_ring(mut ring: Vec<i64>) -> Vec<i64> {
        ring.sort_unstable();
        ring
    }

    #[test]
    fn ways_with_shared_ends_join_to_a_ring() {
        let (a, b, c) = (way(&[1, 2, 3]), way(&[3, 4]), way(&[1, 4]));
        let rings = join_rings(&[&a, &b, &c]);
        assert_eq!(rings.len(), 1);
        assert_eq!(sorted_ring(rings[0].clone()), vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_closed_way_is_a_ring_and_an_open_chain_is_dropped() {
        let closed = way(&[1, 2, 3, 1]);
        let open = way(&[7, 8, 9]);
        assert_eq!(join_rings(&[&closed, &open]).len(), 1);
    }

    fn square(x: f32, y: f32, size: f32) -> Vec<Point> {
        vec![Point::new(x, y), Point::new(x + size, y), Point::new(x + size, y + size), Point::new(x, y + size)]
    }

    #[test]
    fn a_hole_takes_its_area_out_of_the_outline() {
        let hole = square(4.0, 4.0, 2.0);
        let spliced = with_holes(square(0.0, 0.0, 10.0), &[&hole]);
        let area = signed_area(&spliced).abs();
        assert!((area - (100.0 - 4.0)).abs() < 1e-3, "{area}");
    }

    #[test]
    fn a_hole_that_runs_the_same_way_is_turned_round() {
        let mut hole = square(4.0, 4.0, 2.0);
        hole.reverse();
        let a = signed_area(&with_holes(square(0.0, 0.0, 10.0), &[&hole])).abs();
        assert!((a - 96.0).abs() < 1e-3);
    }
}
