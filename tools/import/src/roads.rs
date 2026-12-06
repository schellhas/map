//! The road network. Every OSM way is cut into edges at the nodes it shares with other ways, so
//! each road runs from one junction to the next, and every junction is a node of the network.
//! Which attributes are read and which are guessed: `docs/ATTRIBUTES.md`.

use crate::clip::clip_line;
use crate::context::Context;
use crate::extract::{Tags, Way};
use light::geom::Point;
use light::world::{Id, Junction, Road, RoadClass, Surface};
use std::collections::HashMap;

/// A junction reaches a little beyond the edge of its widest road.
const REACH_MARGIN_M: f32 = 2.0;
/// How many road ends must meet for a junction (two are one road going on, or bending).
const MIN_ENDS_FOR_JUNCTION: usize = 3;
/// A condition of a road that OSM does not tell: new enough.
const DEFAULT_CONDITION: f32 = 0.8;

struct Kind {
    class: RoadClass,
    lanes: u8,
}

fn kind(tags: &Tags) -> Option<Kind> {
    if tags.get("tunnel").is_some_and(|t| t != "no") || tags.get("layer").and_then(|l| l.parse::<i32>().ok()).is_some_and(|l| l < 0) {
        return None;
    }
    let class = match tags.get("highway")? {
        "motorway" | "motorway_link" => RoadClass::Highway,
        "trunk" | "trunk_link" | "primary" | "primary_link" | "secondary" | "secondary_link" => RoadClass::Avenue,
        "tertiary" | "tertiary_link" | "residential" | "unclassified" | "living_street" => RoadClass::Street,
        "service" if !matches!(tags.get("service"), Some("parking_aisle" | "driveway" | "drive-through")) => RoadClass::Alley,
        _ => return None,
    };
    let default_lanes = match class {
        RoadClass::Highway | RoadClass::Avenue => 4,
        RoadClass::Street => 2,
        RoadClass::Alley => 1,
    };
    let tagged = tags.get("lanes").and_then(|l| l.parse::<u8>().ok()).filter(|&l| l > 0);
    // Both directions together, so always an even number except for alleys.
    let lanes = match (class, tagged) {
        (RoadClass::Alley, _) => 1,
        (_, Some(l)) => l.div_ceil(2) * 2,
        (_, None) => default_lanes,
    };
    Some(Kind { class, lanes: lanes.min(12) })
}

fn name(tags: &Tags, class: RoadClass) -> String {
    let fallback = match class {
        RoadClass::Highway => "Unnamed motorway",
        RoadClass::Avenue => "Unnamed avenue",
        RoadClass::Street => "Unnamed street",
        RoadClass::Alley => "Unnamed alley",
    };
    tags.name().or(tags.get("ref")).unwrap_or(fallback).to_string()
}

/// A piece of a way between two shared nodes.
struct Edge {
    from: i64,
    to: i64,
    points: Vec<Point>,
}

/// Cuts a way at every node that other ways also use (`uses` counts how often a node is used).
fn split(way: &Way, points_of: impl Fn(i64) -> Option<Point>, uses: &HashMap<i64, u32>) -> Vec<Edge> {
    let nodes: Vec<(i64, Point)> = way.refs.iter().filter_map(|&r| points_of(r).map(|p| (r, p))).collect();
    let mut edges = Vec::new();
    let mut start = 0;
    for i in 1..nodes.len() {
        let is_cut = i == nodes.len() - 1 || uses.get(&nodes[i].0).copied().unwrap_or(0) > 1;
        if is_cut {
            edges.push(Edge { from: nodes[start].0, to: nodes[i].0, points: nodes[start..=i].iter().map(|(_, p)| *p).collect() });
            start = i;
        }
    }
    edges
}

/// A street that goes on over several OSM ways would change its width at every seam (the mapped
/// lane counts differ), which shows as bulges. Roads that simply continue into each other (same
/// class and name) get the widest of the chain.
fn harmonise(roads: &mut [Road], continuations: &[(Id, Id)]) {
    let index = |id: Id| roads.binary_search_by_key(&id, |r| r.id).ok();
    let mut group: Vec<usize> = (0..roads.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for &(a, b) in continuations {
        let (Some(a), Some(b)) = (index(a), index(b)) else { continue };
        if roads[a].class == roads[b].class && roads[a].name == roads[b].name {
            let (ra, rb) = (root(&mut group, a), root(&mut group, b));
            group[ra] = rb;
        }
    }
    let mut widest: HashMap<usize, u8> = HashMap::new();
    for (i, road) in roads.iter().enumerate() {
        let entry = widest.entry(root(&mut group, i)).or_insert(0);
        *entry = (*entry).max(road.lanes);
    }
    for (i, road) in roads.iter_mut().enumerate() {
        road.lanes = widest[&root(&mut group, i)];
        road.width_m = road.class.width_with_lanes(road.lanes);
    }
}

pub fn add(ctx: &mut Context) {
    let data = ctx.data();
    let area = ctx.area();
    let bounds = area.bounds();
    let mut ways: Vec<(&i64, &Way, Kind)> = data.ways.iter().filter_map(|(id, w)| kind(&w.tags).map(|k| (id, w, k))).collect();
    ways.sort_by_key(|(id, _, _)| **id);

    let mut uses: HashMap<i64, u32> = HashMap::new();
    for (_, way, _) in &ways {
        for r in &way.refs {
            *uses.entry(*r).or_default() += 1;
        }
    }
    let position = |r: i64| data.nodes.get(&r).map(|n| area.project(n.lat, n.lon));

    let mut meeting: HashMap<i64, Vec<Id>> = HashMap::new();
    let mut at: HashMap<i64, Point> = HashMap::new();
    for (_, way, kind) in &ways {
        let speed = way.tags.get("maxspeed").and_then(|s| s.trim_end_matches(" km/h").parse().ok()).unwrap_or(kind.class.speed_limit_kmh());
        for edge in split(way, position, &uses) {
            let (first, last) = (edge.points[0], edge.points[edge.points.len() - 1]);
            for piece in clip_line(&edge.points, bounds) {
                let id = ctx.ids.issue();
                ctx.world.roads.push(Road {
                    id,
                    name: name(&way.tags, kind.class),
                    class: kind.class,
                    lanes: kind.lanes,
                    width_m: kind.class.width_with_lanes(kind.lanes),
                    speed_limit_kmh: speed,
                    one_way: way.tags.is("oneway", "yes"),
                    surface: Surface::Asphalt,
                    sidewalks: matches!(kind.class, RoadClass::Street | RoadClass::Avenue),
                    bike_lanes: false,
                    parking: false,
                    condition: DEFAULT_CONDITION,
                    path: piece.clone(),
                });
                // A piece that was cut at the edge of the map does not end at its node.
                for (node, end, point) in [(edge.from, first, piece[0]), (edge.to, last, piece[piece.len() - 1])] {
                    if end == point {
                        meeting.entry(node).or_default().push(id);
                        at.insert(node, point);
                    }
                }
            }
        }
    }

    let mut nodes: Vec<i64> = meeting.keys().copied().collect();
    nodes.sort_unstable();
    let continuations: Vec<(Id, Id)> = nodes
        .iter()
        .filter_map(|n| match meeting[n][..] {
            [a, b] if a != b => Some((a, b)),
            _ => None,
        })
        .collect();
    harmonise(&mut ctx.world.roads, &continuations);
    for node in nodes {
        let mut roads = meeting.remove(&node).unwrap_or_default();
        // Two ends are only one road going on (or bending), three or more are a junction.
        if roads.len() < MIN_ENDS_FOR_JUNCTION {
            continue;
        }
        roads.sort_unstable();
        roads.dedup();
        let widest = roads.iter().filter_map(|&id| ctx.world.road(id)).map(|r| r.width_m).fold(0.0, f32::max);
        let id = ctx.ids.issue();
        ctx.world.junctions.push(Junction { id, position: at[&node], roads, radius_m: widest / 2.0 + REACH_MARGIN_M });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        Tags::from_pairs(pairs)
    }

    #[test]
    fn ways_get_a_class_and_an_even_lane_count() {
        let k = kind(&tags(&[("highway", "primary"), ("lanes", "3")])).unwrap();
        assert_eq!((k.class, k.lanes), (RoadClass::Avenue, 4));
        let k = kind(&tags(&[("highway", "residential")])).unwrap();
        assert_eq!((k.class, k.lanes), (RoadClass::Street, 2));
        let k = kind(&tags(&[("highway", "motorway")])).unwrap();
        assert_eq!(k.class, RoadClass::Highway);
        let k = kind(&tags(&[("highway", "service")])).unwrap();
        assert_eq!((k.class, k.lanes), (RoadClass::Alley, 1));
    }

    #[test]
    fn footpaths_tunnels_and_parking_aisles_are_not_roads() {
        for t in [
            &[("highway", "footway")][..],
            &[("highway", "primary"), ("tunnel", "yes")],
            &[("highway", "primary"), ("layer", "-1")],
            &[("highway", "service"), ("service", "parking_aisle")],
            &[("building", "yes")],
        ] {
            assert!(kind(&tags(t)).is_none(), "{t:?}");
        }
        assert!(kind(&tags(&[("highway", "primary"), ("bridge", "yes"), ("layer", "1")])).is_some());
    }

    #[test]
    fn a_road_is_named_by_its_english_name_then_its_ref_then_its_class() {
        assert_eq!(name(&tags(&[("name:en", "Chuo Street"), ("ref", "R1")]), RoadClass::Avenue), "Chuo Street");
        assert_eq!(name(&tags(&[("ref", "R1")]), RoadClass::Avenue), "R1");
        assert_eq!(name(&tags(&[]), RoadClass::Alley), "Unnamed alley");
    }

    fn road(id: u32, name: &str, class: RoadClass, lanes: u8) -> Road {
        Road {
            id: Id(id),
            name: name.into(),
            class,
            lanes,
            width_m: class.width_with_lanes(lanes),
            speed_limit_kmh: 30,
            one_way: false,
            surface: Surface::Asphalt,
            sidewalks: true,
            bike_lanes: false,
            parking: false,
            condition: 1.0,
            path: vec![],
        }
    }

    #[test]
    fn a_road_that_goes_on_keeps_one_width() {
        let mut roads = vec![road(1, "Main", RoadClass::Avenue, 2), road(2, "Main", RoadClass::Avenue, 6), road(3, "Main", RoadClass::Avenue, 4)];
        harmonise(&mut roads, &[(Id(1), Id(2)), (Id(2), Id(3))]);
        assert!(roads.iter().all(|r| r.lanes == 6 && r.width_m == RoadClass::Avenue.width_with_lanes(6)));
    }

    #[test]
    fn roads_of_another_name_or_class_or_not_linked_keep_their_width() {
        let mut roads = vec![road(1, "A", RoadClass::Avenue, 2), road(2, "B", RoadClass::Avenue, 6), road(3, "A", RoadClass::Street, 2), road(4, "A", RoadClass::Avenue, 8)];
        harmonise(&mut roads, &[(Id(1), Id(2)), (Id(1), Id(3))]);
        assert_eq!(roads.iter().map(|r| r.lanes).collect::<Vec<_>>(), vec![2, 6, 2, 8]);
    }

    fn way(refs: &[i64]) -> Way {
        Way { tags: Tags::default(), refs: refs.to_vec() }
    }

    fn at(r: i64) -> Option<Point> {
        Some(Point::new(r as f32, 0.0))
    }

    #[test]
    fn a_way_is_cut_at_the_nodes_other_ways_use() {
        let uses = HashMap::from([(1, 1), (2, 1), (3, 2), (4, 1), (5, 1)]);
        let edges = split(&way(&[1, 2, 3, 4, 5]), at, &uses);
        assert_eq!(edges.iter().map(|e| (e.from, e.to, e.points.len())).collect::<Vec<_>>(), vec![(1, 3, 3), (3, 5, 3)]);
    }

    #[test]
    fn a_way_nobody_touches_stays_in_one_piece() {
        let uses = HashMap::from([(1, 1), (2, 1), (3, 1)]);
        assert_eq!(split(&way(&[1, 2, 3]), at, &uses).len(), 1);
    }
}
