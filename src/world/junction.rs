use super::Id;
use crate::geom::Point;

/// A place where roads meet or cross: a node of the road network.
#[derive(Clone, Debug, PartialEq)]
pub struct Junction {
    pub id: Id,
    pub position: Point,
    /// The roads that meet here, at least two.
    pub roads: Vec<Id>,
    /// Half the width of the widest road: the junction reaches this far from its position.
    pub radius_m: f32,
}
