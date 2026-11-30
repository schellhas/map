use super::Id;
use crate::geom::Polygon;

/// A lake or the sea.
#[derive(Clone, Debug, PartialEq)]
pub struct Lake {
    pub id: Id,
    pub name: String,
    pub outline: Polygon,
    pub depth_m: f32,
    pub navigable: bool,
    /// 0 (polluted) to 1 (clean).
    pub water_quality: f32,
}
