//! The fields (blocks) of a hand-built street graph: the closed areas that the streets enclose.
//! They are what the player selects and gives a zone, and what the automatic filling fills with
//! buildings. Pure code; the work of finding them is done by `generate::graph` (faces of a planar
//! graph).

use super::edit_graph::EditGraph;
use crate::generate::graph::{Edge, Graph};
use crate::geom::{Point, Polygon};

/// One field: the ring of points around it (along the middle of the streets) and what follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub ring: Vec<Point>,
    pub centroid: Point,
    /// In square metres, to the middle of the streets.
    pub area: f32,
}

impl Block {
    /// Whether a point lies inside the field.
    pub fn contains(&self, p: Point) -> bool {
        Polygon::new(self.ring.clone()).contains(p)
    }
}

/// All closed fields of the graph. A graph without a closed loop of streets has none.
pub fn blocks(graph: &EditGraph) -> Vec<Block> {
    let index = |id| graph.nodes().iter().position(|n| n.id == id).expect("an edge joins nodes that are there");
    let streets = Graph {
        nodes: graph.nodes().iter().map(|n| n.pos).collect(),
        edges: graph
            .edges()
            .iter()
            .map(|e| {
                let (a, b) = (index(e.a), index(e.b));
                Edge { a, b, points: vec![graph.nodes()[a].pos, graph.nodes()[b].pos], class: e.props.class, name: String::new() }
            })
            .collect(),
    };
    streets
        .faces(|class| class.width_m() / 2.0)
        .into_iter()
        .map(|face| {
            let polygon = Polygon::new(face.ring.clone());
            Block { centroid: polygon.centroid(), area: polygon.area(), ring: face.ring }
        })
        .collect()
}

/// The field that a point lies in (the smallest, if fields lie inside each other).
pub fn block_at(blocks: &[Block], p: Point) -> Option<usize> {
    blocks.iter().enumerate().filter(|(_, b)| b.contains(p)).min_by(|a, b| a.1.area.total_cmp(&b.1.area)).map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creator::edit_graph::EdgeProps;

    fn graph(nodes: &[(f32, f32)], edges: &[(usize, usize)]) -> EditGraph {
        let mut g = EditGraph::new();
        let ids: Vec<_> = nodes.iter().map(|&(x, y)| g.add_node(Point::new(x, y)).unwrap()).collect();
        for &(a, b) in edges {
            g.add_edge(ids[a], ids[b], EdgeProps::default()).unwrap();
        }
        g
    }

    const SQUARE: [(f32, f32); 4] = [(0.0, 0.0), (400.0, 0.0), (400.0, 400.0), (0.0, 400.0)];

    #[test]
    fn a_closed_loop_of_streets_is_one_field() {
        let b = blocks(&graph(&SQUARE, &[(0, 1), (1, 2), (2, 3), (3, 0)]));
        assert_eq!(b.len(), 1);
        assert!((b[0].area - 160_000.0).abs() < 1.0);
        assert!(b[0].centroid.distance(Point::new(200.0, 200.0)) < 1.0);
    }

    #[test]
    fn streets_that_do_not_close_make_no_field() {
        assert!(blocks(&graph(&SQUARE, &[(0, 1), (1, 2), (2, 3)])).is_empty());
        assert!(blocks(&EditGraph::new()).is_empty());
    }

    #[test]
    fn a_street_across_the_square_makes_two_fields() {
        let mut nodes = SQUARE.to_vec();
        nodes.extend([(200.0, 0.0), (200.0, 400.0)]);
        let b = blocks(&graph(&nodes, &[(0, 4), (4, 1), (1, 2), (2, 5), (5, 3), (3, 0), (4, 5)]));
        assert_eq!(b.len(), 2);
        assert!(b.iter().all(|f| (f.area - 80_000.0).abs() < 1.0));
        assert!(block_at(&b, Point::new(100.0, 200.0)) != block_at(&b, Point::new(300.0, 200.0)));
    }

    #[test]
    fn a_point_is_found_in_its_field_and_a_point_outside_is_in_none() {
        let b = blocks(&graph(&SQUARE, &[(0, 1), (1, 2), (2, 3), (3, 0)]));
        assert_eq!(block_at(&b, Point::new(10.0, 10.0)), Some(0));
        assert_eq!(block_at(&b, Point::new(-10.0, 10.0)), None);
        assert!(b[0].contains(Point::new(399.0, 399.0)));
    }

    #[test]
    fn the_smallest_of_nested_fields_wins() {
        let big = Block { ring: vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(100.0, 100.0), Point::new(0.0, 100.0)], centroid: Point::new(50.0, 50.0), area: 10_000.0 };
        let small = Block { ring: vec![Point::new(40.0, 40.0), Point::new(60.0, 40.0), Point::new(60.0, 60.0), Point::new(40.0, 60.0)], centroid: Point::new(50.0, 50.0), area: 400.0 };
        assert_eq!(block_at(&[big, small], Point::new(50.0, 50.0)), Some(1));
    }
}
