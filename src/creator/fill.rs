//! Builds a world from a street network: the streets and junctions, the districts and wards, and
//! (the automatic filling) the buildings in the blocks between the streets, from a few settings:
//! how much of each zone there should be, how dense it is built and how well off the place is.

use super::edit_graph::{EdgeProps, EditGraph};
use super::mix::Mix;
use super::network::Network;
use crate::generate::districts::tile;
use crate::generate::graph::{Edge, Graph};
use crate::generate::lots::{self, Block, Obstacles};
use crate::generate::noise::Noise;
use crate::generate::shapes::contains;
use crate::generate::zoning::Style;
use crate::generate::city::add_roads;
use crate::generate::Generator;
use crate::geom::{Bounds, Point, Polygon};
use crate::rng::Rng;
use crate::world::{City, District, DistrictKind, Green, GreenKind, Id, RoadClass, Usage, Ward, World};

/// The kinds of zone the player mixes. Every ward is one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Living,
    Commercial,
    Office,
    Industry,
    Services,
    Culture,
}

impl Zone {
    pub const ALL: [Zone; 6] = [Self::Living, Self::Commercial, Self::Office, Self::Industry, Self::Services, Self::Culture];

    pub fn label(self) -> &'static str {
        match self {
            Self::Living => "Living",
            Self::Commercial => "Commercial",
            Self::Office => "Office",
            Self::Industry => "Industry",
            Self::Services => "Services",
            Self::Culture => "Culture",
        }
    }

    /// What is built there, with weights.
    fn uses(self) -> &'static [(Usage, u32)] {
        match self {
            Self::Living => &[(Usage::Housing, 1)],
            Self::Commercial => &[(Usage::Commerce, 1)],
            Self::Office => &[(Usage::Office, 1)],
            Self::Industry => &[(Usage::Industry, 1)],
            Self::Services => &[(Usage::Health, 30), (Usage::Education, 35), (Usage::Civic, 35)],
            Self::Culture => &[(Usage::Culture, 1)],
        }
    }

    /// The kind of district that is mostly this zone (it decides the colour of the zone).
    pub fn district_kind(self) -> DistrictKind {
        match self {
            Self::Living => DistrictKind::Housing,
            Self::Commercial => DistrictKind::Commerce,
            Self::Office => DistrictKind::Centre,
            Self::Industry => DistrictKind::Industry,
            Self::Services => DistrictKind::Government,
            Self::Culture => DistrictKind::OldTown,
        }
    }

    /// How much bigger the plots of this zone are than normal, and the share of the tallest
    /// possible building that is built there.
    fn plot_factor(self) -> f32 {
        match self {
            Self::Living | Self::Commercial => 1.0,
            Self::Office => 1.3,
            Self::Industry => 2.2,
            Self::Services => 1.6,
            Self::Culture => 1.4,
        }
    }

    fn height_factor(self) -> f32 {
        match self {
            Self::Office => 1.0,
            Self::Commercial => 0.7,
            Self::Services => 0.6,
            Self::Living | Self::Culture => 0.5,
            Self::Industry => 0.3,
        }
    }
}

/// What the player chose for one field (block) by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockChoice {
    /// The field is filled as this zone, whatever the zones of the area say.
    Zone(Zone),
    /// Nothing is built in the field.
    Empty,
}

/// A choice for the field whose middle is at `at` (a field is found again by its middle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockOverride {
    pub at: Point,
    pub choice: BlockChoice,
}

/// A choice belongs to the field if its middle is this near (in metres).
const OVERRIDE_MATCH_M: f32 = 1.0;

/// Approximate target lot area for the building-size slider, in square metres.
pub fn typical_plot_area_m2(value: u32) -> f32 {
    16.0 * 400.0_f32.powf(value.min(100) as f32 / 100.0)
}

/// The settings of the automatic filling.
#[derive(Clone, Debug, PartialEq)]
pub struct FillParams {
    /// The share of each zone, in the order of `Zone::ALL`.
    pub zones: Mix,
    /// 0 (very scarce, open country) to 100 (super dense, the tightest city).
    pub density: u32,
    /// 0 (run down, cheap) to 100 (posh, expensive): how the buildings are kept and what the shops cost.
    pub wealth: u32,
    /// 0 (tiny plots) to 100 (large plots), independent of how fully the area is occupied.
    pub building_size: u32,
}

impl FillParams {
    pub fn zone_share(&self, zone: Zone) -> u32 {
        self.zones.share(Zone::ALL.iter().position(|&z| z == zone).expect("every zone is in the list"))
    }
}

impl Default for FillParams {
    fn default() -> Self {
        Self { zones: Mix::new(&[50, 20, 10, 10, 7, 3]), density: 50, wealth: 50, building_size: 50 }
    }
}

/// A world made from a network, and how the zones really came out.
pub struct Built {
    pub world: World,
    /// The share of the ward area (0 to 1) that every zone got, in the order of `Zone::ALL`.
    /// All zero when no buildings were asked for.
    pub zone_shares: [f32; 6],
    /// The zone of every ward.
    pub ward_zones: Vec<(Id, Zone)>,
}

// ---- the street part ----

/// A ward is about this big.
const WARD_AREA_M2: f32 = 90_000.0;
/// A district is made of about this many wards.
const WARDS_PER_DISTRICT: f32 = 4.0;
/// Avenues are the longest of the streets between busy junctions: this share of all streets.
const AVENUE_SHARE: f32 = 0.18;
/// Streets run straight on at a junction if the angle between them is at least this many degrees.
const STRAIGHT_DEG: f32 = 150.0;
/// How big the zones are, in metres: the scale of the noise that clusters them.
const ZONE_SCALE_M: f32 = 600.0;
/// Rounds of balancing the zones to their shares, and how hard every round pushes.
const BALANCE_ROUNDS: usize = 80;
const BALANCE_PUSH: f32 = 0.5;

/// Streets and junctions, districts and wards; with `fill` also parks and buildings. The same
/// seed gives the same world, and the streets are the same with and without the buildings.
pub fn build_world(network: &Network, fill: Option<&FillParams>, seed: u64) -> World {
    build(network, fill, seed).world
}

pub fn build(network: &Network, fill: Option<&FillParams>, seed: u64) -> Built {
    build_with(network, None, fill, &[], seed)
}

/// A network from the graph that the player built by hand, and the properties of its edges in the
/// order of the network's edges. Nodes are numbered in the order of the graph's nodes.
pub fn network_from_graph(graph: &EditGraph, bounds: Bounds) -> (Network, Vec<EdgeProps>) {
    let index = |id| graph.nodes().iter().position(|n| n.id == id).expect("an edge joins nodes that are there");
    let edges: Vec<(usize, usize)> = graph.edges().iter().map(|e| (index(e.a), index(e.b))).collect();
    let props = graph.edges().iter().map(|e| e.props).collect();
    (Network { bounds, nodes: graph.nodes().iter().map(|n| n.pos).collect(), edges, spacing_m: 0.0 }, props)
}

/// The world of a graph that the player built by hand: the streets as asked for (class, lanes,
/// one-way), the areas, and with `fill` the buildings in the blocks.
pub fn build_manual(graph: &EditGraph, bounds: Bounds, fill: Option<&FillParams>, overrides: &[BlockOverride], seed: u64) -> Built {
    let (network, props) = network_from_graph(graph, bounds);
    build_with(&network, Some(&props), fill, overrides, seed)
}

/// `props` are the properties of the edges, if the player chose them; otherwise the classes follow
/// from the shape of the network.
fn build_with(network: &Network, props: Option<&[EdgeProps]>, fill: Option<&FillParams>, overrides: &[BlockOverride], seed: u64) -> Built {
    let mut g = Generator::new(seed);
    let b = network.bounds;
    let mut world = World::new(Bounds::new(b.min.x, b.min.y, b.width(), b.height()));
    let graph = street_graph(&mut g, network, props);
    add_roads(&mut g, &mut world, &graph);
    if let Some(props) = props {
        // The roads are in the order of the edges.
        for (road, p) in world.roads.iter_mut().zip(props) {
            road.lanes = p.lanes;
            road.width_m = p.class.width_with_lanes(p.lanes);
            road.one_way = p.one_way;
        }
    }
    let plain = Green { id: g.ids.issue(), kind: GreenKind::Plain, outline: b.to_polygon(), buildable: true, fertility: 0.6, wetness: 0.4 };
    world.greens.push(plain);

    let mut zone_shares = [0.0; 6];
    let mut ward_zones = Vec::new();
    let areas = lay_out_areas(&mut g, &mut world, network);
    if let Some(fill) = fill {
        let zones = assign_zones(&areas, &fill.zones, seed);
        let area_total: f32 = areas.wards.iter().map(|w| Polygon::new(w.outline.clone()).area()).sum();
        for (ward, zone) in areas.wards.iter().zip(&zones) {
            zone_shares[Zone::ALL.iter().position(|z| z == zone).expect("a known zone")] += Polygon::new(ward.outline.clone()).area() / area_total;
        }
        ward_zones = areas.wards.iter().zip(&zones).map(|(w, &z)| (w.id, z)).collect();
        name_districts_by_zone(&mut world, &areas, &zones);
        add_buildings(&mut g, &mut world, &graph, &areas, &zones, fill, overrides);
    }
    Built { world, zone_shares, ward_zones }
}

/// The network as a graph of streets with a class and a name, ready for `add_roads`.
fn street_graph(g: &mut Generator, network: &Network, props: Option<&[EdgeProps]>) -> Graph {
    let degrees = network.degrees();
    let length = |&(a, b): &(usize, usize)| network.nodes[a].distance(network.nodes[b]);
    let mut lengths: Vec<f32> = network.edges.iter().map(length).collect();
    lengths.sort_by(f32::total_cmp);
    let avenue_from = lengths.get(((1.0 - AVENUE_SHARE) * lengths.len() as f32) as usize).copied().unwrap_or(f32::MAX);
    let names = street_names(network);
    let mut chain_name: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    let mut edges = Vec::new();
    for (i, &(a, b)) in network.edges.iter().enumerate() {
        let class = if let Some(props) = props {
            props[i].class
        } else if degrees[a] == 1 || degrees[b] == 1 {
            RoadClass::Alley
        } else if degrees[a] >= 3 && degrees[b] >= 3 && length(&(a, b)) >= avenue_from {
            RoadClass::Avenue
        } else {
            RoadClass::Street
        };
        // A street that runs on keeps its name; the name is made when its first piece comes by.
        let name = chain_name
            .entry(names[i])
            .or_insert_with(|| if class >= RoadClass::Avenue { g.names.avenue() } else { g.names.street() })
            .clone();
        edges.push(Edge { a, b, points: vec![network.nodes[a], network.nodes[b]], class, name });
    }
    Graph { nodes: network.nodes.clone(), edges }
}

/// For every edge, the number of the street it belongs to: at a junction the edge that runs most
/// straight on is the same street.
fn street_names(network: &Network) -> Vec<usize> {
    let mut group: Vec<usize> = (0..network.edges.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let mut at_node: Vec<Vec<usize>> = vec![Vec::new(); network.nodes.len()];
    for (i, &(a, b)) in network.edges.iter().enumerate() {
        at_node[a].push(i);
        at_node[b].push(i);
    }
    let direction = |edge: usize, from: usize| {
        let (a, b) = network.edges[edge];
        let (p, q) = if a == from { (network.nodes[a], network.nodes[b]) } else { (network.nodes[b], network.nodes[a]) };
        (q.x - p.x, q.y - p.y)
    };
    for (node, edges) in at_node.iter().enumerate() {
        for (i, &e) in edges.iter().enumerate() {
            // The edge that bends least away from straight on, if it is straight enough.
            let straightest = edges[i + 1..]
                .iter()
                .map(|&f| (f, angle_deg(direction(e, node), direction(f, node))))
                .filter(|&(_, angle)| angle >= STRAIGHT_DEG)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((f, _)) = straightest {
                let (ra, rb) = (root(&mut group, e), root(&mut group, f));
                group[ra] = rb;
            }
        }
    }
    (0..network.edges.len()).map(|i| root(&mut group, i)).collect()
}

/// The angle between two directions, in degrees (0 to 180).
fn angle_deg(u: (f32, f32), v: (f32, f32)) -> f32 {
    ((u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1)).max(1e-6)).clamp(-1.0, 1.0).acos().to_degrees()
}

// ---- the areas ----

struct WardPlace {
    id: Id,
    district: usize,
    outline: Vec<Point>,
}

struct Areas {
    wards: Vec<WardPlace>,
}

impl Areas {
    /// The ward at a point: where it lies, or else the nearest.
    fn ward_index_at(&self, p: Point) -> usize {
        self.wards
            .iter()
            .position(|w| contains(&w.outline, p))
            .or_else(|| {
                let distance = |w: &WardPlace| Polygon::new(w.outline.clone()).centroid().distance(p);
                (0..self.wards.len()).min_by(|&a, &b| distance(&self.wards[a]).total_cmp(&distance(&self.wards[b])))
            })
            .unwrap_or(0)
    }
}

/// The city, its districts and their wards, as cells that tile the map.
fn lay_out_areas(g: &mut Generator, world: &mut World, network: &Network) -> Areas {
    let outline = network.bounds.to_polygon();
    let city = g.ids.issue();
    let name = g.names.city();
    world.cities.push(City { id: city, name, outline: outline.clone() });
    let area = outline.area();
    let ward_count = (area / WARD_AREA_M2).round().max(2.0) as usize;
    let district_count = ((ward_count as f32 / WARDS_PER_DISTRICT).round() as usize).max(1);
    let spacing = (area / district_count as f32).sqrt() * 0.45;
    let cells = tile(&mut g.rng, &outline.points, district_count, spacing);
    let mut district_ids = Vec::new();
    let mut wards = Vec::new();
    let mut ward_lists: Vec<Vec<Vec<Point>>> = Vec::new();
    for cell in cells {
        let id = g.ids.issue();
        let name = g.names.district(DistrictKind::Housing);
        // The kind is set once the zones are known.
        world.districts.push(District { id, name, kind: DistrictKind::Housing, city, outline: Polygon::new(cell.clone()) });
        let in_cell = ((Polygon::new(cell.clone()).area() / WARD_AREA_M2).round() as usize).max(2);
        ward_lists.push(tile(&mut g.rng, &cell, in_cell, 0.0));
        district_ids.push(id);
    }
    for (district, list) in ward_lists.into_iter().enumerate() {
        for cell in list {
            let id = g.ids.issue();
            let name = g.names.ward();
            world.wards.push(Ward { id, name, district: district_ids[district], outline: Polygon::new(cell.clone()) });
            wards.push(WardPlace { id, district, outline: cell });
        }
    }
    Areas { wards }
}

/// A zone for every ward, so that the zones cover the shares of the area that were asked for and
/// every zone lies in clusters: every zone has its own smooth noise, a ward goes to the zone
/// with the highest noise plus a bias, and the biases are nudged until the shares fit.
fn assign_zones(areas: &Areas, mix: &Mix, seed: u64) -> Vec<Zone> {
    let noises: Vec<Noise> = (0..Zone::ALL.len()).map(|i| Noise::new((seed as u32).wrapping_mul(31).wrapping_add(i as u32 * 7919 + 1))).collect();
    let wards: Vec<(Point, f32)> = areas.wards.iter().map(|w| (Polygon::new(w.outline.clone()).centroid(), Polygon::new(w.outline.clone()).area())).collect();
    let total: f32 = wards.iter().map(|w| w.1).sum();
    let wanted = mix.fractions();
    let value = |zone: usize, at: Point| noises[zone].fbm(at.x / ZONE_SCALE_M, at.y / ZONE_SCALE_M, 2);
    let mut bias = vec![0.0f32; Zone::ALL.len()];
    let choose = |bias: &[f32]| -> Vec<usize> {
        wards
            .iter()
            .map(|&(at, _)| (0..bias.len()).filter(|&z| wanted[z] > 0.0).max_by(|&a, &b| (value(a, at) + bias[a]).total_cmp(&(value(b, at) + bias[b]))).unwrap_or(0))
            .collect()
    };
    let shares = |chosen: &[usize]| -> Vec<f32> {
        let mut got = vec![0.0f32; wanted.len()];
        for (&z, w) in chosen.iter().zip(&wards) {
            got[z] += w.1 / total;
        }
        got
    };
    let error = |got: &[f32]| got.iter().zip(&wanted).map(|(g, w)| (g - w).abs()).sum::<f32>();
    // The best of all rounds is kept: the discrete choice can overshoot.
    let mut chosen = choose(&bias);
    let mut best = (error(&shares(&chosen)), chosen.clone());
    for _ in 0..BALANCE_ROUNDS {
        let got = shares(&chosen);
        for z in 0..bias.len() {
            bias[z] += BALANCE_PUSH * (wanted[z] - got[z]);
        }
        chosen = choose(&bias);
        let e = error(&shares(&chosen));
        if e < best.0 {
            best = (e, chosen.clone());
        }
    }
    let chosen = best.1;
    chosen.into_iter().map(|z| Zone::ALL[z]).collect()
}

/// Every district is the kind of its biggest zone.
fn name_districts_by_zone(world: &mut World, areas: &Areas, zones: &[Zone]) {
    for (i, district) in world.districts.iter_mut().enumerate() {
        let mut area_of = [0.0f32; 6];
        for (ward, zone) in areas.wards.iter().zip(zones).filter(|(w, _)| w.district == i) {
            area_of[Zone::ALL.iter().position(|z| z == zone).expect("a known zone")] += Polygon::new(ward.outline.clone()).area();
        }
        let best = (0..6).max_by(|&a, &b| area_of[a].total_cmp(&area_of[b])).unwrap_or(0);
        district.kind = Zone::ALL[best].district_kind();
    }
}

// ---- the buildings ----

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// How a zone is built at a density and wealth (0 to 1 each).
fn style(zone: Zone, density: f32, wealth: f32, building_size: u32) -> Style<'static> {
    // Plot size is independent of density: the player can choose many small or fewer large
    // buildings at any occupancy level.
    let plot_area = typical_plot_area_m2(building_size);
    let side = plot_area.sqrt();
    let scale = zone.plot_factor().sqrt();
    let plot = (side * scale, side / scale);
    let tallest = 2.0 + density.powf(1.6) * 38.0;
    let floors_hi = (tallest * zone.height_factor()).round().clamp(2.0, 60.0) as u8;
    let floors_lo = (1.0 + density * 3.0).round().clamp(1.0, f32::from(floors_hi)) as u8;
    Style {
        occupancy: lerp(0.18, 1.0, density.powf(0.8)),
        floors: (floors_lo, floors_hi),
        plot_m: (plot.0 * scale, plot.1 * scale),
        cover: (lerp(0.3, 0.9, density), lerp(0.5, 1.0, density)),
        age_years: (5 + ((1.0 - wealth) * 40.0) as u16, 30 + ((1.0 - wealth) * 120.0) as u16),
        park_chance: lerp(0.04, 0.12, wealth) * (1.0 - density).powf(2.0),
        uses: zone.uses(),
        condition: (0.1 + 0.6 * wealth, 0.45 + 0.55 * wealth),
        quality: (0.05 + 0.6 * wealth, (0.3 + 0.7 * wealth).min(1.0)),
    }
}

fn add_buildings(g: &mut Generator, world: &mut World, graph: &Graph, areas: &Areas, zones: &[Zone], fill: &FillParams, overrides: &[BlockOverride]) {
    let (density, wealth) = (fill.density as f32 / 100.0, fill.wealth as f32 / 100.0);
    let styles: Vec<Style<'static>> = Zone::ALL.iter().map(|&z| style(z, density, wealth, fill.building_size)).collect();
    let style_of = |ward: usize| &styles[Zone::ALL.iter().position(|&z| z == zones[ward]).expect("a known zone")];
    let obstacles = Obstacles::new(world);
    let mut rng = Rng::new(g.rng.next_u64());
    for face in graph.faces(|class| class.width_m() / 2.0) {
        let Some(usable) = lots::usable_area(&face.ring, &face.half_widths) else { continue };
        let center = Polygon::new(usable.clone()).centroid();
        let ward = areas.ward_index_at(center);
        let ring_middle = Polygon::new(face.ring.clone()).centroid();
        let chosen = overrides.iter().find(|o| o.at.distance(ring_middle) < OVERRIDE_MATCH_M).map(|o| o.choice);
        let style = match chosen {
            Some(BlockChoice::Empty) => continue,
            Some(BlockChoice::Zone(zone)) => &styles[Zone::ALL.iter().position(|&z| z == zone).expect("a known zone")],
            None => style_of(ward),
        };
        if rng.chance(style.park_chance) && !obstacles.blocks(center) {
            let kind = GreenKind::Park;
            world.greens.push(Green { id: g.ids.issue(), kind, outline: Polygon::new(usable), buildable: kind.buildable(), fertility: kind.base_fertility(), wetness: kind.base_wetness() });
            continue;
        }
        // A block belongs to one ward, and so do its buildings (its zone decides what they are).
        let ward_id = areas.wards[ward].id;
        let ward_of = |_: Point| ward_id;
        let ids = &mut g.ids;
        let built = lots::buildings(&Block { style, ward_of: &ward_of }, usable, &obstacles, &mut rng, || ids.issue());
        world.buildings.extend(built);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creator::network::{generate, NetworkParams};
    use crate::geom::segment_intersection;

    fn network(seed: u64, density: f32) -> Network {
        generate(&NetworkParams { width_m: 2000.0, height_m: 1500.0, nodes_per_km2: density, degree_mix: Mix::new(&[5, 20, 40, 25, 8, 2]), right_angle_percent: 40, seed })
    }

    fn params(zones: &[u32], density: u32, wealth: u32) -> FillParams {
        FillParams { zones: Mix::new(zones), density, wealth, building_size: 50 }
    }

    // ---- graphs built by hand ----

    /// A 400 m square of four streets with a diagonal, on a 600 m map.
    fn drawn() -> (EditGraph, Bounds) {
        use crate::creator::edit_graph::EditGraph;
        let mut g = EditGraph::new();
        let ids: Vec<_> = [(100.0, 100.0), (500.0, 100.0), (500.0, 500.0), (100.0, 500.0)].iter().map(|&(x, y)| g.add_node(Point::new(x, y)).unwrap()).collect();
        for i in 0..4 {
            g.add_edge(ids[i], ids[(i + 1) % 4], EdgeProps::default()).unwrap();
        }
        (g, Bounds::new(0.0, 0.0, 600.0, 600.0))
    }

    #[test]
    fn a_hand_built_graph_gives_one_road_per_edge_with_the_chosen_properties() {
        let (mut g, bounds) = drawn();
        let first = g.edges()[0].id;
        g.change_props(&[first], |p| EdgeProps { class: RoadClass::Avenue, one_way: true, ..p }.with_lanes(6));
        let w = build_manual(&g, bounds, None, &[], 1).world;
        assert_eq!(w.roads.len(), 4);
        let r = &w.roads[0];
        assert_eq!((r.class, r.lanes, r.one_way), (RoadClass::Avenue, 6, true));
        assert_eq!(r.width_m, RoadClass::Avenue.width_with_lanes(6));
        assert_eq!(r.path, [Point::new(100.0, 100.0), Point::new(500.0, 100.0)]);
        assert!(w.roads[1..].iter().all(|r| r.class == RoadClass::Street && r.lanes == 2 && !r.one_way && r.width_m == RoadClass::Street.width_m()));
        assert_eq!(w.junctions.len(), 0, "corners have two roads: no junction");
        assert_eq!(w.bounds, bounds);
    }

    #[test]
    fn a_block_made_by_hand_is_filled_automatically() {
        let (g, bounds) = drawn();
        let bare = build_manual(&g, bounds, None, &[], 2).world;
        let full = build_manual(&g, bounds, Some(&FillParams { density: 80, ..FillParams::default() }), &[], 2).world;
        assert!(bare.buildings.is_empty() && full.buildings.len() > 10, "{} buildings", full.buildings.len());
        assert_eq!(bare.roads, full.roads);
        assert!(full.buildings.iter().all(|b| {
            let c = b.footprint.center();
            c.x > 100.0 && c.x < 500.0 && c.y > 100.0 && c.y < 500.0
        }), "inside the square");
        assert_eq!(build_manual(&g, bounds, Some(&FillParams::default()), &[], 2).world, build_manual(&g, bounds, Some(&FillParams::default()), &[], 2).world);
    }

    fn middle() -> Point {
        Point::new(300.0, 300.0)
    }

    #[test]
    fn a_field_can_be_given_a_zone_by_hand_or_be_left_empty() {
        let (g, bounds) = drawn();
        let fill = FillParams { density: 80, ..FillParams::default() };
        let usages = |choice| {
            let o = [BlockOverride { at: middle(), choice }];
            build_manual(&g, bounds, Some(&fill), &o, 7).world.buildings.iter().map(|b| b.usage).collect::<Vec<_>>()
        };
        let industry = usages(BlockChoice::Zone(Zone::Industry));
        assert!(industry.len() > 5 && industry.iter().all(|&u| u == Usage::Industry), "{industry:?}");
        let culture = usages(BlockChoice::Zone(Zone::Culture));
        assert!(!culture.is_empty() && culture.iter().all(|&u| u == Usage::Culture));
        assert!(usages(BlockChoice::Empty).is_empty(), "left empty: no buildings and no park");
    }

    #[test]
    fn a_choice_for_a_place_where_there_is_no_field_changes_nothing() {
        let (g, bounds) = drawn();
        let fill = FillParams { density: 80, ..FillParams::default() };
        let plain = build_manual(&g, bounds, Some(&fill), &[], 8).world;
        let far = [BlockOverride { at: Point::new(5.0, 5.0), choice: BlockChoice::Empty }, BlockOverride { at: Point::new(302.0, 300.0), choice: BlockChoice::Empty }];
        assert_eq!(build_manual(&g, bounds, Some(&fill), &far, 8).world, plain, "2 m away is another field");
    }

    #[test]
    fn only_the_chosen_field_changes_when_there_are_two() {
        use crate::creator::edit_graph::EditGraph;
        let mut g = EditGraph::new();
        let ids: Vec<_> = [(100.0, 100.0), (300.0, 100.0), (500.0, 100.0), (500.0, 500.0), (300.0, 500.0), (100.0, 500.0)].iter().map(|&(x, y)| g.add_node(Point::new(x, y)).unwrap()).collect();
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0), (1, 4)] {
            g.add_edge(ids[a], ids[b], EdgeProps::default()).unwrap();
        }
        let bounds = Bounds::new(0.0, 0.0, 600.0, 600.0);
        let fill = FillParams { density: 80, ..FillParams::default() };
        let blocks = crate::creator::blocks::blocks(&g);
        assert_eq!(blocks.len(), 2);
        let o = [BlockOverride { at: blocks[0].centroid, choice: BlockChoice::Empty }];
        let w = build_manual(&g, bounds, Some(&fill), &o, 9).world;
        let inside = |b: &Polygon, p: Point| b.contains(p);
        let (first, second) = (Polygon::new(blocks[0].ring.clone()), Polygon::new(blocks[1].ring.clone()));
        assert!(w.buildings.iter().all(|b| !inside(&first, b.footprint.center())), "nothing in the first field");
        assert!(w.buildings.iter().any(|b| inside(&second, b.footprint.center())), "the second is filled");
    }

    #[test]
    fn an_empty_graph_is_an_empty_world_with_its_areas() {
        let w = build_manual(&EditGraph::new(), Bounds::new(0.0, 0.0, 500.0, 500.0), Some(&FillParams::default()), &[], 3).world;
        assert!(w.roads.is_empty() && w.buildings.is_empty() && w.cities.len() == 1);
    }

    #[test]
    fn a_street_that_runs_on_over_a_node_keeps_its_name_in_a_hand_built_graph() {
        use crate::creator::edit_graph::EditGraph;
        let mut g = EditGraph::new();
        let ids: Vec<_> = [(0.0, 0.0), (100.0, 0.0), (200.0, 0.0), (100.0, 100.0)].iter().map(|&(x, y)| g.add_node(Point::new(x, y)).unwrap()).collect();
        g.add_edge(ids[0], ids[1], EdgeProps::default()).unwrap();
        g.add_edge(ids[1], ids[2], EdgeProps::default()).unwrap();
        g.add_edge(ids[1], ids[3], EdgeProps::default()).unwrap();
        let w = build_manual(&g, Bounds::new(-10.0, -10.0, 300.0, 300.0), None, &[], 4).world;
        assert_eq!(w.roads[0].name, w.roads[1].name);
        assert_ne!(w.roads[0].name, w.roads[2].name);
        assert_eq!(w.junctions.len(), 1, "the T has three roads");
    }

    #[test]
    fn the_world_of_a_hand_built_graph_survives_saving() {
        let (g, bounds) = drawn();
        let w = build_manual(&g, bounds, Some(&FillParams::default()), &[], 5).world;
        assert_eq!(crate::world::format::read(&crate::world::format::write(&w)).expect("readable"), w);
    }

    #[test]
    fn the_street_world_has_streets_junctions_and_areas_but_no_buildings() {
        let n = network(1, 100.0);
        let w = build_world(&n, None, 5);
        assert_eq!(w.roads.len(), n.edges.len());
        assert!(w.junctions.len() > 20 && w.cities.len() == 1 && w.districts.len() >= 3 && w.wards.len() >= 8);
        assert!(w.buildings.is_empty());
        assert_eq!(w.bounds, Bounds::new(0.0, 0.0, 2000.0, 1500.0));
        assert!(w.districts.iter().all(|d| w.city(d.city).is_some()) && w.wards.iter().all(|x| w.district(x.district).is_some()));
    }

    #[test]
    fn filling_adds_buildings_and_keeps_the_streets_as_they_were() {
        let n = network(2, 100.0);
        let bare = build_world(&n, None, 9);
        let full = build_world(&n, Some(&FillParams::default()), 9);
        assert!(full.buildings.len() > 300, "{} buildings", full.buildings.len());
        assert_eq!(bare.roads, full.roads);
        assert_eq!(bare.junctions, full.junctions);
        assert_eq!(build_world(&n, Some(&FillParams::default()), 9), full, "deterministic");
    }

    #[test]
    fn dead_ends_are_alleys_and_the_longest_streets_between_busy_junctions_are_avenues() {
        let n = network(3, 120.0);
        let w = build_world(&n, None, 1);
        let degrees = n.degrees();
        for (road, &(a, b)) in w.roads.iter().zip(&n.edges) {
            if degrees[a] == 1 || degrees[b] == 1 {
                assert_eq!(road.class, RoadClass::Alley);
            }
        }
        let avenues = w.roads.iter().filter(|r| r.class == RoadClass::Avenue).count();
        assert!(avenues > 0 && avenues < w.roads.len() / 3, "{avenues} avenues of {}", w.roads.len());
    }

    #[test]
    fn a_street_that_runs_straight_on_keeps_its_name_and_a_side_street_has_another() {
        // Three nodes in a line, and a fourth that branches off the middle one.
        let nodes = vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(200.0, 0.0), Point::new(100.0, 100.0)];
        let n = Network { bounds: Bounds::new(-10.0, -10.0, 300.0, 300.0), nodes, edges: vec![(0, 1), (1, 2), (1, 3)], spacing_m: 100.0 };
        let names = street_names(&n);
        assert_eq!(names[0], names[1], "the straight street");
        assert_ne!(names[0], names[2], "the side street");
    }

    #[test]
    fn the_zones_cover_the_shares_that_were_asked_for() {
        for (mix, seed) in [([50, 20, 10, 10, 7, 3], 1), ([10, 40, 10, 30, 5, 5], 2), ([80, 5, 5, 5, 3, 2], 3), ([0, 0, 0, 100, 0, 0], 4), ([25, 25, 25, 25, 0, 0], 5)] {
            let built = build(&network(seed, 100.0), Some(&params(&mix, 50, 50)), seed);
            let asked = Mix::new(&mix).fractions();
            for (z, (&got, &want)) in built.zone_shares.iter().zip(&asked).enumerate() {
                assert!((got - want).abs() <= 0.10, "mix {mix:?}: {} asked {want:.2} got {got:.2}", Zone::ALL[z].label());
            }
            assert!((built.zone_shares.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn a_zone_that_is_not_wanted_is_not_built() {
        let built = build(&network(6, 100.0), Some(&params(&[60, 0, 0, 40, 0, 0], 60, 50)), 6);
        assert!(built.world.buildings.iter().all(|b| matches!(b.usage, Usage::Housing | Usage::Industry)));
        assert!(built.world.buildings.iter().any(|b| b.usage == Usage::Housing) && built.world.buildings.iter().any(|b| b.usage == Usage::Industry));
    }

    #[test]
    fn buildings_have_the_use_of_the_zone_of_their_ward() {
        let built = build(&network(7, 100.0), Some(&FillParams::default()), 7);
        for b in &built.world.buildings {
            let zone = built.ward_zones.iter().find(|(id, _)| *id == b.ward).expect("a ward with a zone").1;
            assert!(zone.uses().iter().any(|(u, _)| *u == b.usage), "{:?} in a {zone:?} ward", b.usage);
        }
    }

    fn stats(built: &Built) -> (usize, f32) {
        let w = &built.world;
        (w.buildings.len(), w.buildings.iter().map(|b| f32::from(b.floors)).sum::<f32>() / w.buildings.len().max(1) as f32)
    }

    #[test]
    fn maximum_density_keeps_full_occupancy_independent_of_building_size() {
        let style = style(Zone::Living, 1.0, 0.5, 0);
        assert_eq!(style.occupancy, 1.0);
        assert!(style.plot_m.0 * style.plot_m.1 >= 16.0);
        assert!(style.cover.0 >= 0.9 && style.cover.1 == 1.0);
        assert_eq!(style.park_chance, 0.0);
    }

    #[test]
    fn the_building_size_setting_changes_plot_scale_without_changing_occupancy() {
        let small = style(Zone::Living, 1.0, 0.5, 0);
        let large = style(Zone::Living, 1.0, 0.5, 100);
        assert_eq!(small.occupancy, large.occupancy);
        assert!(large.plot_m.0 * large.plot_m.1 > small.plot_m.0 * small.plot_m.1 * 100.0);
    }

    #[test]
    fn a_higher_density_means_more_and_taller_buildings() {
        let n = network(8, 100.0);
        let counts: Vec<(usize, f32)> = [0, 35, 70, 100].iter().map(|&d| stats(&build(&n, Some(&params(&[50, 20, 10, 10, 7, 3], d, 50)), 8))).collect();
        assert!(counts.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1), "{counts:?}");
        assert!(counts[0].1 < 2.5 && counts[3].1 > 8.0, "scarce is low and dense is high: {counts:?}");
    }

    #[test]
    fn a_higher_wealth_means_better_kept_and_dearer_buildings() {
        let n = network(9, 100.0);
        let mean = |wealth| {
            let b = build(&n, Some(&params(&[50, 20, 10, 10, 7, 3], 50, wealth)), 9).world.buildings;
            let len = b.len() as f32;
            (b.iter().map(|b| b.condition).sum::<f32>() / len, b.iter().map(|b| b.quality).sum::<f32>() / len, b.iter().map(|b| f32::from(b.age_years)).sum::<f32>() / len)
        };
        let (poor, rich) = (mean(0), mean(100));
        assert!(rich.0 > poor.0 + 0.3, "condition {poor:?} {rich:?}");
        assert!(rich.1 > poor.1 + 0.3, "quality {poor:?} {rich:?}");
        assert!(rich.2 < poor.2, "poor places are older: {poor:?} {rich:?}");
    }

    #[test]
    fn buildings_do_not_overlap_and_stay_clear_of_streets() {
        for (seed, density) in [(10, 100), (11, 30), (12, 100)] {
            let n = network(seed, 90.0);
            let w = build_world(&n, Some(&params(&[40, 30, 10, 10, 5, 5], density, 50)), seed);
            for (i, a) in w.buildings.iter().enumerate() {
                for b in &w.buildings[i + 1..] {
                    if a.footprint.center().distance(b.footprint.center()) < 150.0 {
                        assert!(!a.footprint.overlaps(b.footprint), "seed {seed}: {:?} overlaps {:?}", a.id, b.id);
                    }
                }
                for corner in a.footprint.corners() {
                    for road in &w.roads {
                        let d = crate::geom::distance_to_path(&road.path, corner);
                        assert!(d >= road.width_m / 2.0 - 0.5, "seed {seed}: {:?} is on {}", a.id, road.name);
                    }
                }
            }
        }
        let _ = segment_intersection;
    }

    #[test]
    fn the_world_is_sound_and_survives_saving() {
        let n = network(13, 100.0);
        let w = build_world(&n, Some(&FillParams::default()), 13);
        assert!(w.buildings.iter().all(|b| w.ward(b.ward).is_some()));
        assert_eq!(crate::world::format::read(&crate::world::format::write(&w)).expect("readable"), w);
    }
}
