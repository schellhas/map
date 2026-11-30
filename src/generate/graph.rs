//! The street network as a planar graph. Streets are cut where they cross, so every piece runs
//! from one node (a junction or a dead end) to the next, and the faces of the graph are the
//! blocks between the streets.

use super::shapes::{nearest_on_path, signed_area};
use crate::geom::{segment_intersection, Bounds, Point};
use crate::world::RoadClass;
use std::collections::HashMap;

/// A street end that comes this close to another street is joined to it.
const SNAP_M: f32 = 22.0;
/// Crossings and ends closer together than this are one node.
const MERGE_M: f32 = 3.0;
/// Dead ends shorter than this are cut off.
const MIN_DEAD_END_M: f32 = 55.0;
/// Tolerance for ends that lie on another street.
const TOUCH_M: f32 = 0.5;
/// Cell size of the grid that finds crossings quickly.
const GRID_M: f32 = 120.0;

/// A whole street as traced, before it is cut up.
#[derive(Clone, Debug)]
pub struct Line {
    pub points: Vec<Point>,
    pub class: RoadClass,
    pub name: String,
}

/// A piece of a street between two nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub points: Vec<Point>,
    pub class: RoadClass,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<Point>,
    pub edges: Vec<Edge>,
}

/// A block: the ring of points around it and, for every point, the half width of the street on
/// the way to the next one.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub ring: Vec<Point>,
    pub half_widths: Vec<f32>,
}

pub fn build(mut lines: Vec<Line>) -> Graph {
    snap_ends(&mut lines);
    let cuts = crossings(&lines);
    let mut graph = Graph::default();
    let mut index = NodeIndex::default();
    for (line, cuts) in lines.iter().zip(&cuts) {
        split_line(line, cuts, &mut graph, &mut index);
    }
    prune_dead_ends(&mut graph);
    graph
}

/// Where the end of a street is close to another street, the street is extended to it.
fn snap_ends(lines: &mut [Line]) {
    let snapshot: Vec<(Vec<Point>, RoadClass)> = lines.iter().map(|l| (l.points.clone(), l.class)).collect();
    for (i, line) in lines.iter_mut().enumerate() {
        for at_start in [true, false] {
            let end = if at_start { line.points[0] } else { line.points[line.points.len() - 1] };
            let target = snapshot
                .iter()
                .enumerate()
                // Streets join streets and bigger roads, never a smaller road.
                .filter(|(j, (_, class))| *j != i && *class >= line.class)
                .filter_map(|(_, (path, _))| nearest_on_path(path, end))
                .filter(|(_, d)| *d <= SNAP_M && *d > TOUCH_M)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((q, _)) = target {
                if at_start {
                    line.points.insert(0, q);
                } else {
                    line.points.push(q);
                }
            }
        }
    }
}

/// For every line: the points where it crosses or touches other lines, with the index of the
/// segment they lie on.
fn crossings(lines: &[Line]) -> Vec<Vec<(usize, Point)>> {
    let mut grid: HashMap<(i32, i32), Vec<(usize, usize)>> = HashMap::new();
    let cell = |v: f32| (v / GRID_M).floor() as i32;
    for (l, line) in lines.iter().enumerate() {
        for (s, seg) in line.points.windows(2).enumerate() {
            let b = Bounds::enclosing(seg);
            for x in cell(b.min.x)..=cell(b.max.x) {
                for y in cell(b.min.y)..=cell(b.max.y) {
                    grid.entry((x, y)).or_default().push((l, s));
                }
            }
        }
    }
    let mut cuts: Vec<Vec<(usize, Point)>> = vec![Vec::new(); lines.len()];
    let mut seen: std::collections::HashSet<(usize, usize, usize, usize)> = std::collections::HashSet::new();
    for members in grid.values() {
        for (i, &(la, sa)) in members.iter().enumerate() {
            for &(lb, sb) in &members[i + 1..] {
                if la == lb || !seen.insert((la.min(lb), sa, la.max(lb), sb).min((la.min(lb), sa, la.max(lb), sb))) {
                    continue;
                }
                let (a, b) = (&lines[la].points, &lines[lb].points);
                if let Some(at) = segment_intersection(a[sa], a[sa + 1], b[sb], b[sb + 1], TOUCH_M) {
                    cuts[la].push((sa, at));
                    cuts[lb].push((sb, at));
                }
            }
        }
    }
    cuts
}

/// Finds or creates nodes, merging points that lie close together.
#[derive(Default)]
struct NodeIndex {
    cells: HashMap<(i32, i32), Vec<usize>>,
}

impl NodeIndex {
    fn node_at(&mut self, graph: &mut Graph, p: Point) -> usize {
        let cell = ((p.x / MERGE_M).floor() as i32, (p.y / MERGE_M).floor() as i32);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(found) = self.cells.get(&(cell.0 + dx, cell.1 + dy)).and_then(|ids| ids.iter().find(|&&n| graph.nodes[n].distance(p) < MERGE_M)) {
                    return *found;
                }
            }
        }
        graph.nodes.push(p);
        let id = graph.nodes.len() - 1;
        self.cells.entry(cell).or_default().push(id);
        id
    }
}

/// Cuts a line at its crossings and at both ends, and adds the pieces as edges.
fn split_line(line: &Line, cuts: &[(usize, Point)], graph: &mut Graph, index: &mut NodeIndex) {
    // The line's vertices, with the crossings inserted, in order. `true` marks a node.
    let mut vertices: Vec<(Point, bool)> = Vec::new();
    for (s, &p) in line.points.iter().enumerate() {
        vertices.push((p, s == 0 || s == line.points.len() - 1));
        if s + 1 == line.points.len() {
            break;
        }
        let mut here: Vec<Point> = cuts.iter().filter(|(seg, _)| *seg == s).map(|(_, q)| *q).collect();
        here.sort_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
        vertices.extend(here.into_iter().map(|q| (q, true)));
    }
    let mut piece: Vec<Point> = Vec::new();
    let mut start: Option<usize> = None;
    for (p, is_node) in vertices {
        if piece.last().is_some_and(|last| last.distance(p) < 0.01) {
            continue;
        }
        piece.push(p);
        if !is_node {
            continue;
        }
        let node = index.node_at(graph, p);
        if let Some(from) = start {
            // A street may close into a loop (from and to the same node) if it is more than a point.
            if piece.len() >= 2 && (from != node || piece.len() >= 4) {
                let (first, last) = (0, piece.len() - 1);
                piece[first] = graph.nodes[from];
                piece[last] = graph.nodes[node];
                graph.edges.push(Edge { a: from, b: node, points: std::mem::take(&mut piece), class: line.class, name: line.name.clone() });
            }
        }
        start = Some(node);
        piece = vec![graph.nodes[node]];
    }
}

fn length(points: &[Point]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Removes short dead ends (and the ones that follow once they are gone).
fn prune_dead_ends(graph: &mut Graph) {
    loop {
        let mut degree = vec![0usize; graph.nodes.len()];
        for e in &graph.edges {
            degree[e.a] += 1;
            degree[e.b] += 1;
        }
        let before = graph.edges.len();
        graph.edges.retain(|e| !((degree[e.a] == 1 || degree[e.b] == 1) && length(&e.points) < MIN_DEAD_END_M));
        if graph.edges.len() == before {
            break;
        }
    }
}

impl Graph {
    /// How many edges meet at every node.
    pub fn degrees(&self) -> Vec<usize> {
        let mut degree = vec![0; self.nodes.len()];
        for e in &self.edges {
            degree[e.a] += 1;
            degree[e.b] += 1;
        }
        degree
    }

    /// The blocks between the streets: every closed face of the graph. `half_width` is the half
    /// width of the street of a class.
    pub fn faces(&self, half_width: impl Fn(RoadClass) -> f32) -> Vec<Face> {
        // Directed half edges: 2e goes a to b, 2e+1 goes b to a.
        let direction = |h: usize| -> (f32, f32) {
            let e = &self.edges[h / 2];
            let (p, q) = if h % 2 == 0 { (e.points[0], e.points[1]) } else { (e.points[e.points.len() - 1], e.points[e.points.len() - 2]) };
            (q.x - p.x, q.y - p.y)
        };
        let origin = |h: usize| if h % 2 == 0 { self.edges[h / 2].a } else { self.edges[h / 2].b };
        // Half edges leaving every node, in turning order.
        let mut around: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for h in 0..self.edges.len() * 2 {
            around[origin(h)].push(h);
        }
        for list in &mut around {
            list.sort_by(|&a, &b| {
                let (da, db) = (direction(a), direction(b));
                da.1.atan2(da.0).total_cmp(&db.1.atan2(db.0))
            });
        }
        // After arriving at a node along h, leave along the next half edge after the way back.
        let next = |h: usize| -> usize {
            let back = h ^ 1;
            let list = &around[origin(back)];
            let at = list.iter().position(|&x| x == back).expect("the way back leaves this node");
            list[(at + list.len() - 1) % list.len()]
        };
        let mut used = vec![false; self.edges.len() * 2];
        let mut faces = Vec::new();
        for start in 0..used.len() {
            if used[start] {
                continue;
            }
            let (mut ring, mut widths) = (Vec::new(), Vec::new());
            let mut h = start;
            while !used[h] {
                used[h] = true;
                let e = &self.edges[h / 2];
                let points: Vec<Point> = if h % 2 == 0 { e.points.clone() } else { e.points.iter().rev().copied().collect() };
                for p in &points[..points.len() - 1] {
                    ring.push(*p);
                    widths.push(half_width(e.class));
                }
                h = next(h);
            }
            // Inner faces run one way round, the outer face of a component the other way.
            if ring.len() >= 3 && signed_area(&ring) > 0.0 {
                faces.push(Face { ring, half_widths: widths });
            }
        }
        faces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    fn line(class: RoadClass, points: &[(f32, f32)]) -> Line {
        Line { points: points.iter().map(|&(x, y)| p(x, y)).collect(), class, name: "x".into() }
    }

    /// Two streets of 400 m crossing in the middle, and two more: a grid of 3 x 3 nodes.
    fn grid() -> Vec<Line> {
        let s = RoadClass::Street;
        vec![
            line(s, &[(0.0, 100.0), (400.0, 100.0)]),
            line(s, &[(0.0, 300.0), (400.0, 300.0)]),
            line(s, &[(100.0, 0.0), (100.0, 400.0)]),
            line(s, &[(300.0, 0.0), (300.0, 400.0)]),
        ]
    }

    #[test]
    fn crossing_streets_are_cut_into_edges_at_their_junctions() {
        let g = build(grid());
        // 4 crossings and 8 ends, 4 streets cut into 3 pieces each; the 8 stubs are 100 m long.
        assert_eq!(g.nodes.len(), 12);
        assert_eq!(g.edges.len(), 12);
        assert_eq!(g.degrees().iter().filter(|&&d| d == 4).count(), 4);
        assert!(g.edges.iter().all(|e| e.points.len() >= 2 && g.nodes[e.a] == e.points[0] && g.nodes[e.b] == *e.points.last().unwrap()));
    }

    #[test]
    fn the_grid_has_exactly_one_block() {
        let g = build(grid());
        let faces = g.faces(|_| 4.0);
        assert_eq!(faces.len(), 1, "{faces:?}");
        assert!((signed_area(&faces[0].ring) - 200.0 * 200.0).abs() < 1.0);
        assert_eq!(faces[0].ring.len(), faces[0].half_widths.len());
        assert!(faces[0].half_widths.iter().all(|&w| w == 4.0));
    }

    #[test]
    fn a_closed_loop_of_streets_has_one_block_and_a_tree_has_none() {
        let s = RoadClass::Street;
        let square = vec![
            line(s, &[(0.0, 0.0), (200.0, 0.0), (200.0, 200.0), (0.0, 200.0), (0.0, 0.0)]),
        ];
        let g = build(square);
        assert_eq!(g.faces(|_| 3.0).len(), 1);
        let tree = build(vec![line(s, &[(0.0, 0.0), (200.0, 0.0)]), line(s, &[(100.0, -150.0), (100.0, 150.0)])]);
        assert!(tree.faces(|_| 3.0).is_empty());
    }

    #[test]
    fn a_street_end_near_another_street_is_joined_to_it() {
        let s = RoadClass::Street;
        let g = build(vec![line(s, &[(0.0, 0.0), (300.0, 0.0)]), line(s, &[(150.0, 200.0), (150.0, 12.0)])]);
        assert!(g.nodes.contains(&p(150.0, 0.0)), "T junction made");
        assert_eq!(g.degrees().iter().filter(|&&d| d == 3).count(), 1);
    }

    #[test]
    fn a_big_road_is_never_joined_to_a_smaller_one() {
        let g = build(vec![line(RoadClass::Street, &[(0.0, 0.0), (300.0, 0.0)]), line(RoadClass::Avenue, &[(150.0, 200.0), (150.0, 12.0)])]);
        assert!(!g.nodes.contains(&p(150.0, 0.0)));
    }

    #[test]
    fn short_dead_ends_are_cut_off_and_long_ones_stay() {
        let s = RoadClass::Street;
        let g = build(vec![line(s, &[(0.0, 0.0), (400.0, 0.0)]), line(s, &[(200.0, 0.0), (200.0, 30.0)]), line(s, &[(300.0, 0.0), (300.0, 120.0)])]);
        assert_eq!(g.edges.len(), 4, "two pieces of the road, the long spur and its other piece");
        assert!(g.edges.iter().all(|e| length(&e.points) >= MIN_DEAD_END_M));
    }

    #[test]
    fn faces_know_the_width_of_the_street_next_to_them() {
        let (s, a) = (RoadClass::Street, RoadClass::Avenue);
        let g = build(vec![
            line(a, &[(0.0, 0.0), (200.0, 0.0)]),
            line(s, &[(200.0, 0.0), (200.0, 200.0)]),
            line(s, &[(200.0, 200.0), (0.0, 200.0)]),
            line(s, &[(0.0, 200.0), (0.0, 0.0)]),
        ]);
        let faces = g.faces(|c| if c == RoadClass::Avenue { 12.0 } else { 4.0 });
        assert_eq!(faces.len(), 1);
        assert!(faces[0].half_widths.contains(&12.0) && faces[0].half_widths.contains(&4.0));
    }
}
