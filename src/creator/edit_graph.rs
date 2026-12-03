//! The graph the player builds by hand in the manual map creator: nodes (junctions) and edges
//! (streets) with properties. Pure code. The rules are those of the specification in
//! `docs/MANUAL_CREATOR.md`:
//! - an edge joins two different nodes, and two nodes have at most one edge between them;
//! - edges never cross (the block finder needs a planar graph), and an edge never runs through
//!   another node or along another edge;
//! - nodes keep a minimum distance.
//!
//! Elements have stable ids, so a selection survives changes elsewhere in the graph.

use crate::geom::{distance_to_path, segment_intersection, Point};
use crate::world::RoadClass;

pub type NodeId = u32;
pub type EdgeId = u32;

/// Two nodes are never closer than this, in metres.
pub const MIN_NODE_DISTANCE_M: f32 = 0.5;
/// The most lanes a street can have (both directions together).
pub const MAX_LANES: u8 = 8;
/// An edge that runs this close (in metres) to a node that is not its end passes through it.
const THROUGH_TOLERANCE_M: f32 = 0.25;
/// Two edges at a node that are less than this many degrees apart overlap.
const OVERLAP_DEG: f32 = 1.0;

/// What a street is like. A new street is a two-lane, two-way street.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeProps {
    pub class: RoadClass,
    /// Lanes, both directions together (1 to `MAX_LANES`).
    pub lanes: u8,
    pub one_way: bool,
}

impl Default for EdgeProps {
    fn default() -> Self {
        Self { class: RoadClass::Street, lanes: 2, one_way: false }
    }
}

impl EdgeProps {
    /// The same properties with the number of lanes brought into 1 to `MAX_LANES`.
    pub fn with_lanes(self, lanes: u8) -> Self {
        Self { lanes: lanes.clamp(1, MAX_LANES), ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub pos: Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub id: EdgeId,
    pub a: NodeId,
    pub b: NodeId,
    pub props: EdgeProps,
}

/// Why a change was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    /// There is a node closer than the minimum distance (this one); use it instead.
    TooClose(NodeId),
    UnknownNode,
    /// An edge from a node to itself.
    Loop,
    /// The two nodes have an edge between them already (this one).
    Exists(EdgeId),
    /// The edge would cross, or lie along, this edge.
    Crossing(EdgeId),
    /// The edge would run through this node.
    ThroughNode(NodeId),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooClose(_) => "there is a node here already",
            Self::UnknownNode => "no such node",
            Self::Loop => "a street needs two different nodes",
            Self::Exists(_) => "these nodes have a street already",
            Self::Crossing(_) => "streets must not cross",
            Self::ThroughNode(_) => "the street would run through a node",
        })
    }
}

impl std::error::Error for EditError {}

/// What `toggle_edge` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggled {
    Added(EdgeId),
    Removed(EdgeId),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditGraph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    next_id: u32,
}

impl EditGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.iter().find(|e| e.id == id)
    }

    /// The ends of an edge as points.
    pub fn ends(&self, edge: &Edge) -> Option<(Point, Point)> {
        Some((self.node(edge.a)?.pos, self.node(edge.b)?.pos))
    }

    fn issue(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// How many edges meet at a node.
    pub fn degree(&self, id: NodeId) -> usize {
        self.edges.iter().filter(|e| e.a == id || e.b == id).count()
    }

    pub fn edge_between(&self, a: NodeId, b: NodeId) -> Option<&Edge> {
        self.edges.iter().find(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a))
    }

    // ---- nodes ----

    /// Adds a node. Refused if another node is closer than `MIN_NODE_DISTANCE_M`; the error holds it.
    pub fn add_node(&mut self, pos: Point) -> Result<NodeId, EditError> {
        if let Some(near) = self.nodes.iter().find(|n| n.pos.distance(pos) < MIN_NODE_DISTANCE_M) {
            return Err(EditError::TooClose(near.id));
        }
        let id = self.issue();
        self.nodes.push(Node { id, pos });
        Ok(id)
    }

    /// Removes a node and the edges at it. False if there is no such node.
    pub fn remove_node(&mut self, id: NodeId) -> bool {
        let before = self.nodes.len();
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.a != id && e.b != id);
        self.nodes.len() != before
    }

    /// The nearest node within `radius_m` of `p`.
    pub fn node_at(&self, p: Point, radius_m: f32) -> Option<NodeId> {
        self.nodes.iter().map(|n| (n.id, n.pos.distance(p))).filter(|(_, d)| *d <= radius_m).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id)
    }

    // ---- edges ----

    /// Adds an edge between two nodes, if that is allowed (see the rules at the top).
    pub fn add_edge(&mut self, a: NodeId, b: NodeId, props: EdgeProps) -> Result<EdgeId, EditError> {
        self.check_edge(a, b)?;
        let id = self.issue();
        self.edges.push(Edge { id, a, b, props });
        Ok(id)
    }

    /// Whether an edge between `a` and `b` could be added.
    pub fn check_edge(&self, a: NodeId, b: NodeId) -> Result<(), EditError> {
        let (Some(pa), Some(pb)) = (self.node(a).map(|n| n.pos), self.node(b).map(|n| n.pos)) else { return Err(EditError::UnknownNode) };
        if a == b {
            return Err(EditError::Loop);
        }
        if let Some(existing) = self.edge_between(a, b) {
            return Err(EditError::Exists(existing.id));
        }
        // No other node on the way.
        for n in self.nodes.iter().filter(|n| n.id != a && n.id != b) {
            if distance_to_path(&[pa, pb], n.pos) < THROUGH_TOLERANCE_M {
                return Err(EditError::ThroughNode(n.id));
            }
        }
        // No crossing and no overlap with another edge.
        for e in &self.edges {
            let Some((qa, qb)) = self.ends(e) else { continue };
            let shared = [e.a, e.b].iter().find(|&&n| n == a || n == b).copied();
            match shared {
                Some(node) => {
                    // The other ends of both edges, seen from the shared node: too close in angle = overlap.
                    let at = self.node(node).map(|n| n.pos).unwrap_or(pa);
                    let (mine, theirs) = (if node == a { pb } else { pa }, if e.a == node { qb } else { qa });
                    if angle_deg(at, mine, theirs) < OVERLAP_DEG {
                        return Err(EditError::Crossing(e.id));
                    }
                }
                None => {
                    if segment_intersection(pa, pb, qa, qb, 0.0).is_some() {
                        return Err(EditError::Crossing(e.id));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn remove_edge(&mut self, id: EdgeId) -> bool {
        let before = self.edges.len();
        self.edges.retain(|e| e.id != id);
        self.edges.len() != before
    }

    /// Dragging from one node to another: makes the edge, or removes it if it is there.
    pub fn toggle_edge(&mut self, a: NodeId, b: NodeId, props: EdgeProps) -> Result<Toggled, EditError> {
        match self.check_edge(a, b) {
            Ok(()) => self.add_edge(a, b, props).map(Toggled::Added),
            Err(EditError::Exists(id)) => {
                self.remove_edge(id);
                Ok(Toggled::Removed(id))
            }
            Err(other) => Err(other),
        }
    }

    /// The nearest edge within `tolerance_m` of `p`.
    pub fn edge_at(&self, p: Point, tolerance_m: f32) -> Option<EdgeId> {
        self.edges
            .iter()
            .filter_map(|e| self.ends(e).map(|(a, b)| (e.id, distance_to_path(&[a, b], p))))
            .filter(|(_, d)| *d <= tolerance_m)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// Changes the properties of several edges at once (the ones that are there).
    pub fn change_props(&mut self, ids: &[EdgeId], change: impl Fn(EdgeProps) -> EdgeProps) {
        for e in self.edges.iter_mut().filter(|e| ids.contains(&e.id)) {
            e.props = change(e.props);
        }
    }
}

/// The angle at `at` between the directions to `a` and `b`, in degrees (0 to 180).
fn angle_deg(at: Point, a: Point, b: Point) -> f32 {
    let (u, v) = ((a.x - at.x, a.y - at.y), (b.x - at.x, b.y - at.y));
    let cos = (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1)).max(1e-6);
    cos.clamp(-1.0, 1.0).acos().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    /// Nodes at the corners of a 100 m square: a, b on top, c, d below.
    fn square() -> (EditGraph, [NodeId; 4]) {
        let mut g = EditGraph::new();
        let ids = [p(0.0, 0.0), p(100.0, 0.0), p(100.0, 100.0), p(0.0, 100.0)].map(|q| g.add_node(q).unwrap());
        (g, ids)
    }

    #[test]
    fn nodes_get_ids_and_keep_their_distance() {
        let mut g = EditGraph::new();
        assert!(g.is_empty());
        let a = g.add_node(p(10.0, 10.0)).unwrap();
        let b = g.add_node(p(20.0, 10.0)).unwrap();
        assert_ne!(a, b);
        assert_eq!(g.node(a).unwrap().pos, p(10.0, 10.0));
        assert_eq!(g.add_node(p(10.2, 10.1)), Err(EditError::TooClose(a)));
        assert_eq!(g.nodes().len(), 2);
        assert!(g.add_node(p(10.0, 10.0 + MIN_NODE_DISTANCE_M)).is_ok(), "exactly the distance is fine");
    }

    #[test]
    fn ids_are_not_used_again_after_a_removal() {
        let mut g = EditGraph::new();
        let a = g.add_node(p(0.0, 0.0)).unwrap();
        assert!(g.remove_node(a));
        let b = g.add_node(p(0.0, 0.0)).unwrap();
        assert_ne!(a, b, "a selection that held the old id cannot hit the new node");
        assert!(!g.remove_node(a));
    }

    #[test]
    fn an_edge_joins_two_nodes_and_removing_a_node_removes_its_edges() {
        let (mut g, [a, b, c, _]) = square();
        let ab = g.add_edge(a, b, EdgeProps::default()).unwrap();
        g.add_edge(b, c, EdgeProps::default()).unwrap();
        assert_eq!((g.degree(a), g.degree(b), g.degree(c)), (1, 2, 1));
        assert_eq!(g.edge(ab).unwrap().props, EdgeProps { class: RoadClass::Street, lanes: 2, one_way: false });
        assert!(g.remove_node(b));
        assert!(g.edges().is_empty() && g.nodes().len() == 3);
    }

    #[test]
    fn loops_unknown_nodes_and_double_edges_are_refused() {
        let (mut g, [a, b, ..]) = square();
        assert_eq!(g.add_edge(a, a, EdgeProps::default()), Err(EditError::Loop));
        assert_eq!(g.add_edge(a, 999, EdgeProps::default()), Err(EditError::UnknownNode));
        let ab = g.add_edge(a, b, EdgeProps::default()).unwrap();
        assert_eq!(g.add_edge(b, a, EdgeProps::default()), Err(EditError::Exists(ab)), "the direction does not matter");
        assert_eq!(g.edges().len(), 1);
    }

    #[test]
    fn dragging_twice_over_the_same_nodes_makes_and_removes_the_edge() {
        let (mut g, [a, b, ..]) = square();
        let first = g.toggle_edge(a, b, EdgeProps::default()).unwrap();
        let Toggled::Added(id) = first else { panic!("added") };
        assert_eq!(g.toggle_edge(b, a, EdgeProps::default()), Ok(Toggled::Removed(id)));
        assert!(g.edges().is_empty());
        assert!(matches!(g.toggle_edge(a, b, EdgeProps::default()), Ok(Toggled::Added(_))), "and again");
        assert_eq!(g.toggle_edge(a, a, EdgeProps::default()), Err(EditError::Loop));
    }

    #[test]
    fn edges_never_cross() {
        let (mut g, [a, b, c, d]) = square();
        let ac = g.add_edge(a, c, EdgeProps::default()).unwrap();
        assert_eq!(g.add_edge(b, d, EdgeProps::default()), Err(EditError::Crossing(ac)), "the two diagonals cross");
        assert!(g.add_edge(a, b, EdgeProps::default()).is_ok(), "edges that only meet at a node are fine");
        assert!(g.add_edge(b, c, EdgeProps::default()).is_ok());
    }

    #[test]
    fn an_edge_does_not_run_through_a_node_and_does_not_lie_along_another_edge() {
        let mut g = EditGraph::new();
        let a = g.add_node(p(0.0, 0.0)).unwrap();
        let m = g.add_node(p(50.0, 0.0)).unwrap();
        let b = g.add_node(p(100.0, 0.0)).unwrap();
        assert_eq!(g.add_edge(a, b, EdgeProps::default()), Err(EditError::ThroughNode(m)));
        let am = g.add_edge(a, m, EdgeProps::default()).unwrap();
        // A node a little to the side so that a-x lies along a-m (less than a degree apart, longer),
        // without passing through m (0.75 m from it).
        let x = g.add_node(p(80.0, 1.2)).unwrap();
        assert!(matches!(g.add_edge(a, x, EdgeProps::default()), Err(EditError::Crossing(e)) if e == am), "overlaps a-m");
    }

    #[test]
    fn nodes_and_edges_are_found_by_a_point_with_a_tolerance() {
        let (mut g, [a, b, c, _]) = square();
        let ab = g.add_edge(a, b, EdgeProps::default()).unwrap();
        g.add_edge(b, c, EdgeProps::default()).unwrap();
        assert_eq!(g.node_at(p(3.0, -2.0), 5.0), Some(a));
        assert_eq!(g.node_at(p(50.0, 50.0), 5.0), None);
        assert_eq!(g.node_at(p(99.0, 1.0), 200.0), Some(b), "the nearest");
        assert_eq!(g.edge_at(p(50.0, 3.0), 5.0), Some(ab));
        assert_eq!(g.edge_at(p(50.0, 30.0), 5.0), None);
        assert_eq!(g.edge_at(p(103.0, 50.0), 5.0).map(|id| g.edge(id).unwrap().a), Some(b));
    }

    #[test]
    fn the_properties_of_several_edges_change_together() {
        let (mut g, [a, b, c, d]) = square();
        let ids: Vec<EdgeId> = [(a, b), (b, c), (c, d)].iter().map(|&(x, y)| g.add_edge(x, y, EdgeProps::default()).unwrap()).collect();
        g.change_props(&ids[..2], |p| EdgeProps { class: RoadClass::Avenue, one_way: true, ..p }.with_lanes(4));
        for id in &ids[..2] {
            assert_eq!(g.edge(*id).unwrap().props, EdgeProps { class: RoadClass::Avenue, lanes: 4, one_way: true });
        }
        assert_eq!(g.edge(ids[2]).unwrap().props, EdgeProps::default(), "the third was not chosen");
    }

    #[test]
    fn lanes_stay_between_one_and_the_maximum() {
        assert_eq!(EdgeProps::default().with_lanes(0).lanes, 1);
        assert_eq!(EdgeProps::default().with_lanes(50).lanes, MAX_LANES);
        assert_eq!(EdgeProps::default().with_lanes(3).lanes, 3);
    }

    #[test]
    fn every_error_has_a_message() {
        for e in [EditError::TooClose(1), EditError::UnknownNode, EditError::Loop, EditError::Exists(1), EditError::Crossing(1), EditError::ThroughNode(1)] {
            assert!(!e.to_string().is_empty());
        }
    }
}
