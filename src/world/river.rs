use super::Id;
use crate::geom::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankKind {
    Natural,
    Embanked,
}

/// A river. The path runs from the source to the mouth, so the flow direction is the path direction.
#[derive(Clone, Debug, PartialEq)]
pub struct River {
    pub id: Id,
    pub name: String,
    pub path: Vec<Point>,
    pub flow_m3s: f32,
    pub depth_m: f32,
    pub width_m: f32,
    pub navigable: bool,
    pub bank: BankKind,
    /// 0 (polluted) to 1 (clean).
    pub water_quality: f32,
}
