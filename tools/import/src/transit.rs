//! Rails and the stations on them. Which attributes are read and which are guessed:
//! `docs/ATTRIBUTES.md`.

use crate::clip::clip_line;
use crate::context::Context;
use crate::extract::Way;
use light::geom::{distance_to_path, Point};
use light::world::{Rail, RailKind, Station, StationKind};

const SPEED_LIMIT_KMH: u16 = 80;
const CONDITION: f32 = 0.8;
const PLATFORMS: u8 = 2;
const PASSENGERS_PER_HOUR: u32 = 3000;
/// A station must be this close to a rail to belong to it.
const MAX_RAIL_DISTANCE_M: f32 = 150.0;
/// Station nodes with the same name closer than this are one station.
const SAME_STATION_M: f32 = 250.0;

fn kind(way: &Way) -> Option<RailKind> {
    if way.tags.get("tunnel").is_some_and(|t| t != "no") {
        return None;
    }
    match way.tags.get("railway")? {
        "rail" | "light_rail" | "narrow_gauge" => Some(RailKind::Regional),
        "tram" => Some(RailKind::Tram),
        _ => None,
    }
}

/// Every mapped track is one rail with one track: OSM draws double track as two ways.
pub fn add_rails(ctx: &mut Context) {
    let mut ways: Vec<(&i64, &Way)> = ctx.data().ways.iter().filter(|(_, w)| kind(w).is_some()).collect();
    ways.sort_by_key(|(id, _)| **id);
    for (_, way) in ways {
        for path in clip_line(&ctx.geometry.line(way), ctx.area().bounds()) {
            let id = ctx.ids.issue();
            ctx.world.rails.push(Rail {
                id,
                kind: kind(way).expect("filtered"),
                tracks: 1,
                electrified: way.tags.get("electrified").is_none_or(|e| e != "no"),
                speed_limit_kmh: SPEED_LIMIT_KMH,
                condition: CONDITION,
                path,
            });
        }
    }
}

pub fn add_stations(ctx: &mut Context) {
    let mut placed: Vec<(String, Point)> = Vec::new();
    for station in &ctx.data().stations {
        let Some(name) = station.tags.name().map(str::to_string) else { continue };
        let position = ctx.area().project(station.node.lat, station.node.lon);
        if placed.iter().any(|(n, p)| *n == name && p.distance(position) < SAME_STATION_M) {
            continue;
        }
        let nearest = ctx.world.rails.iter().map(|r| (r.id, distance_to_path(&r.path, position))).min_by(|a, b| a.1.total_cmp(&b.1));
        let Some(rail) = nearest.filter(|(_, d)| *d <= MAX_RAIL_DISTANCE_M).map(|(id, _)| id) else { continue };
        let id = ctx.ids.issue();
        ctx.world.stations.push(Station { id, name: name.clone(), rail, position, kind: StationKind::Regional, platforms: PLATFORMS, passengers_per_hour: PASSENGERS_PER_HOUR });
        placed.push((name, position));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::Tags;

    fn way(pairs: &[(&str, &str)]) -> Way {
        Way { tags: Tags::from_pairs(pairs), refs: vec![] }
    }

    #[test]
    fn surface_rails_are_rails_and_tunnels_and_subways_are_not() {
        assert_eq!(kind(&way(&[("railway", "rail")])), Some(RailKind::Regional));
        assert_eq!(kind(&way(&[("railway", "tram")])), Some(RailKind::Tram));
        assert_eq!(kind(&way(&[("railway", "subway")])), None);
        assert_eq!(kind(&way(&[("railway", "rail"), ("tunnel", "yes")])), None);
        assert_eq!(kind(&way(&[("highway", "primary")])), None);
    }
}
