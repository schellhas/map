//! Water and green: lakes and ponds, rivers and canals, parks and woods. Which attributes are read
//! and which are guessed: `docs/ATTRIBUTES.md`.

use crate::clip::{clip_line, clip_polygon};
use crate::context::Context;
use crate::extract::{Relation, Tags, Way};
use crate::geometry::Geometry;
use light::geom::{Point, Polygon};
use light::world::{BankKind, Green, GreenKind, Lake, River};
use std::collections::HashSet;

const DEFAULT_RIVER_WIDTH_M: f32 = 30.0;
const DEFAULT_CANAL_WIDTH_M: f32 = 12.0;
const RIVER_FLOW_M3S: f32 = 40.0;
const CANAL_FLOW_M3S: f32 = 5.0;
const WATER_DEPTH_M: f32 = 3.0;
const WATER_QUALITY: f32 = 0.6;

pub fn is_water(tags: &Tags) -> bool {
    tags.is("natural", "water") || tags.is("waterway", "riverbank") || tags.is("landuse", "reservoir") || tags.is("landuse", "basin")
}

pub fn green_kind(tags: &Tags) -> Option<GreenKind> {
    if matches!(tags.get("leisure"), Some("park" | "garden" | "recreation_ground" | "nature_reserve")) {
        return Some(GreenKind::Park);
    }
    if tags.is("natural", "wood") || tags.is("landuse", "forest") {
        return Some(GreenKind::LightForest);
    }
    if matches!(tags.get("landuse"), Some("grass" | "meadow" | "village_green" | "recreation_ground" | "cemetery" | "greenfield")) {
        return Some(GreenKind::Meadow);
    }
    if matches!(tags.get("landuse"), Some("farmland" | "orchard" | "vineyard")) {
        return Some(GreenKind::Farmland);
    }
    None
}

/// An area of the map: its outlines, with name and tags.
struct Shape<'a> {
    tags: &'a Tags,
    outlines: Vec<Vec<Point>>,
}

/// Areas made of one closed way or of a multipolygon relation. Ways that are part of such a
/// relation are not areas of their own.
fn shapes<'a>(ctx: &Context<'a>, wanted: impl Fn(&Tags) -> bool) -> Vec<Shape<'a>> {
    let data = ctx.data();
    let geometry: &Geometry = &ctx.geometry;
    let relations: Vec<&Relation> = data.relations.iter().filter(|r| r.tags.is("type", "multipolygon") && wanted(&r.tags)).collect();
    let members: HashSet<i64> = relations.iter().flat_map(|r| r.ways.iter().map(|(id, _)| *id)).collect();
    let mut shapes: Vec<Shape> = relations.into_iter().map(|r| Shape { tags: &r.tags, outlines: geometry.areas(r) }).collect();
    let mut ways: Vec<(&i64, &Way)> = data.ways.iter().filter(|(id, w)| !members.contains(id) && Geometry::is_closed(w) && wanted(&w.tags)).collect();
    ways.sort_by_key(|(id, _)| **id);
    for (_, way) in ways {
        let clipped = clip_polygon(&geometry.outline(way), ctx.area().bounds());
        shapes.push(Shape { tags: &way.tags, outlines: vec![clipped] });
    }
    shapes.retain(|s| s.outlines.iter().any(|o| o.len() >= 3));
    shapes
}

pub fn add_rivers(ctx: &mut Context) {
    let data = ctx.data();
    let mut ways: Vec<(&i64, &Way)> = data.ways.iter().filter(|(_, w)| matches!(w.tags.get("waterway"), Some("river" | "canal"))).collect();
    ways.sort_by_key(|(id, _)| **id);
    for (_, way) in ways {
        if way.tags.get("tunnel").is_some_and(|t| t != "no") {
            continue;
        }
        let canal = way.tags.is("waterway", "canal");
        let width = way.tags.get("width").and_then(|w| w.parse().ok()).unwrap_or(if canal { DEFAULT_CANAL_WIDTH_M } else { DEFAULT_RIVER_WIDTH_M });
        for path in clip_line(&ctx.geometry.line(way), ctx.area().bounds()) {
            let id = ctx.ids.issue();
            ctx.world.rivers.push(River {
                id,
                name: way.tags.name().unwrap_or(if canal { "Canal" } else { "River" }).to_string(),
                path,
                flow_m3s: if canal { CANAL_FLOW_M3S } else { RIVER_FLOW_M3S },
                depth_m: WATER_DEPTH_M,
                width_m: width,
                navigable: true,
                bank: BankKind::Embanked,
                water_quality: WATER_QUALITY,
            });
        }
    }
}

pub fn add_lakes(ctx: &mut Context) {
    for shape in shapes(ctx, is_water) {
        for outline in shape.outlines.into_iter().filter(|o| o.len() >= 3) {
            let id = ctx.ids.issue();
            ctx.world.lakes.push(Lake {
                id,
                name: shape.tags.name().unwrap_or("Water").to_string(),
                outline: Polygon::new(outline),
                depth_m: WATER_DEPTH_M,
                navigable: shape.tags.is("waterway", "riverbank"),
                water_quality: WATER_QUALITY,
            });
        }
    }
}

/// The plain under everything, then the parks and woods on top of it.
pub fn add_greens(ctx: &mut Context) {
    let push = |ctx: &mut Context, kind: GreenKind, outline: Polygon| {
        let id = ctx.ids.issue();
        ctx.world.greens.push(Green { id, kind, outline, buildable: kind.buildable(), fertility: kind.base_fertility(), wetness: kind.base_wetness() });
    };
    let plain = ctx.area().bounds().to_polygon();
    push(ctx, GreenKind::Plain, plain);
    for shape in shapes(ctx, |t| green_kind(t).is_some()) {
        let kind = green_kind(shape.tags).expect("filtered");
        for outline in shape.outlines.into_iter().filter(|o| o.len() >= 3) {
            push(ctx, kind, Polygon::new(outline));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        Tags::from_pairs(pairs)
    }

    #[test]
    fn water_is_recognised() {
        assert!(is_water(&tags(&[("natural", "water")])));
        assert!(is_water(&tags(&[("waterway", "riverbank")])));
        assert!(!is_water(&tags(&[("waterway", "river")])));
        assert!(!is_water(&tags(&[("building", "yes")])));
    }

    #[test]
    fn green_kinds_follow_the_tags() {
        assert_eq!(green_kind(&tags(&[("leisure", "park")])), Some(GreenKind::Park));
        assert_eq!(green_kind(&tags(&[("natural", "wood")])), Some(GreenKind::LightForest));
        assert_eq!(green_kind(&tags(&[("landuse", "grass")])), Some(GreenKind::Meadow));
        assert_eq!(green_kind(&tags(&[("landuse", "farmland")])), Some(GreenKind::Farmland));
        assert_eq!(green_kind(&tags(&[("landuse", "retail")])), None);
    }
}
