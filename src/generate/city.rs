//! The city: streets from the tensor field, cut into a graph, the districts and wards, and the
//! buildings on every block.

use super::districts::{self, Plan};
use super::field::{Field, Level};
use super::graph::{self, Graph, Line};
use super::landscape::Coast;
use super::lots::{self, Block, Obstacles};
use super::region::Region;
use super::shapes::contains;
use super::site::Site;
use super::streamlines::{trace, Params, Rules};
use super::zoning::character;
use super::Generator;
use crate::geom::{Point, Polygon};
use crate::world::{City, District, DistrictKind, Green, GreenKind, Id, Junction, RoadClass, Ward, World};

/// Distance between neighbouring streets of every kind, from the middle of the city (first) to
/// its rim (second), in metres.
const AVENUE_ALONG_M: (f32, f32) = (240.0, 380.0);
const AVENUE_ACROSS_M: (f32, f32) = (300.0, 460.0);
const STREET_M: (f32, f32) = (58.0, 115.0);

const STEP_M: f32 = 12.0;
const AVENUE_PARAMS: Params = Params { step_m: STEP_M, max_length_m: 3500.0, min_length_m: 250.0, random_failures: 150, merge_share: 0.5 };
const STREET_PARAMS: Params = Params { step_m: STEP_M, max_length_m: 1200.0, min_length_m: 70.0, random_failures: 250, merge_share: 0.55 };

/// The weights of the basis fields.
const GRID_WEIGHT: f32 = 0.9;
const RADIAL_WEIGHT: f32 = 0.8;
const RADIAL_REACH_M: f32 = 750.0;
const RIVER_WEIGHT: f32 = 1.4;
const RIVER_REACH_M: f32 = 170.0;

/// A junction reaches a little beyond the edge of its widest road.
const JUNCTION_MARGIN_M: f32 = 2.0;
/// Streets and the outline of the city are searched for out to this many city radii.
const MAX_RAY_FACTOR: f32 = 2.0;

pub fn add(g: &mut Generator, world: &mut World, site: &Site, coast: Coast) {
    let noise = g.noise;
    let region = Region::new(site, coast, noise, world);
    let lines = streets(g, &region, site);
    let graph = graph::build(lines);

    let rail: Vec<Point> = world.rails.first().map(|r| r.path.clone()).unwrap_or_default();
    let outline = districts::city_outline(site.center, &|p| region.in_city(p), site.radius_m * MAX_RAY_FACTOR);
    let plan = districts::plan(&mut g.rng, site, outline, &rail);
    let places = add_areas(g, world, plan);

    add_roads(g, world, &graph);
    add_blocks(g, world, &graph, &places);
}

/// All streets of the city, big ones first.
fn streets(g: &mut Generator, region: &Region, site: &Site) -> Vec<Line> {
    let mut field = Field::new(g.noise).with_grid(site.grid_angle, GRID_WEIGHT).with_radial(site.center, RADIAL_WEIGHT, RADIAL_REACH_M);
    if let Some(river) = region.river_path() {
        field = field.with_along(river.to_vec(), RIVER_WEIGHT, RIVER_REACH_M);
    }
    let reach = site.radius_m * MAX_RAY_FACTOR;
    let bounds = (Point::new(site.center.x - reach, site.center.y - reach), Point::new(site.center.x + reach, site.center.y + reach));
    let spread = |range: (f32, f32)| {
        let (center, radius) = (site.center, site.radius_m);
        move |p: Point| {
            let t = (p.distance(center) / radius).clamp(0.0, 1.0);
            range.0 + (range.1 - range.0) * t.powf(1.3)
        }
    };
    let inside = |p: Point| region.in_city(p);
    let big = |p: Point| region.passable_for_big_roads(p);
    let small = |p: Point| region.passable_for_streets(p);

    // (level, spacing, params, class, may cross the river)
    let stages: [(Level, (f32, f32), &Params, RoadClass); 4] = [
        (Level::Major, AVENUE_ALONG_M, &AVENUE_PARAMS, RoadClass::Avenue),
        (Level::Minor, AVENUE_ACROSS_M, &AVENUE_PARAMS, RoadClass::Avenue),
        (Level::Major, STREET_M, &STREET_PARAMS, RoadClass::Street),
        (Level::Minor, STREET_M, &STREET_PARAMS, RoadClass::Street),
    ];
    let mut lines: Vec<Line> = Vec::new();
    // Streets keep their distance from the ones that run the same way, and cross the others.
    let (mut along, mut across): (Vec<Vec<Point>>, Vec<Vec<Point>>) = (Vec::new(), Vec::new());
    for (level, range, params, class) in stages {
        let so_far = if level == Level::Major { &mut along } else { &mut across };
        let spacing = spread(range);
        let passable: &dyn Fn(Point) -> bool = if class == RoadClass::Avenue { &big } else { &small };
        let rules = Rules { inside: &inside, passable, spacing: &spacing };
        let found = trace(&field, level, &rules, params, bounds, so_far, &mut g.rng);
        for points in found {
            let name = if class == RoadClass::Avenue { g.names.avenue() } else { g.names.street() };
            so_far.push(points.clone());
            lines.push(Line { points, class, name });
        }
    }
    lines
}

/// Where a block belongs: its district and ward, found by position.
struct Places {
    districts: Vec<PlaceDistrict>,
}

struct PlaceDistrict {
    kind: DistrictKind,
    outline: Vec<Point>,
    wards: Vec<(Id, Vec<Point>)>,
}

impl Places {
    /// The kind of district and the ward at a point: where it lies, or else the nearest ward.
    fn locate(&self, p: Point) -> Option<(DistrictKind, Id)> {
        if let Some(d) = self.districts.iter().find(|d| contains(&d.outline, p))
            && let Some((id, _)) = d.wards.iter().find(|(_, w)| contains(w, p))
        {
            return Some((d.kind, *id));
        }
        let distance = |outline: &[Point]| Polygon::new(outline.to_vec()).centroid().distance(p);
        self.districts
            .iter()
            .flat_map(|d| d.wards.iter().map(move |(id, w)| (d.kind, *id, w)))
            .min_by(|a, b| distance(a.2).total_cmp(&distance(b.2)))
            .map(|(kind, id, _)| (kind, id))
    }
}

fn add_areas(g: &mut Generator, world: &mut World, plan: Plan) -> Places {
    let city = g.ids.issue();
    let name = g.names.city();
    world.cities.push(City { id: city, name, outline: Polygon::new(plan.outline) });
    let mut districts = Vec::new();
    let mut ward_lists: Vec<Vec<Vec<Point>>> = Vec::new();
    for d in plan.districts {
        let id = g.ids.issue();
        let name = g.names.district(d.kind);
        world.districts.push(District { id, name, kind: d.kind, city, outline: Polygon::new(d.outline.clone()) });
        districts.push((id, d.kind, d.outline));
        ward_lists.push(d.wards);
    }
    let mut places = Places { districts: Vec::new() };
    for ((district, kind, outline), wards) in districts.into_iter().zip(ward_lists) {
        let mut placed = Vec::new();
        for outline in wards {
            let id = g.ids.issue();
            let name = g.names.ward();
            world.wards.push(Ward { id, name, district, outline: Polygon::new(outline.clone()) });
            placed.push((id, outline));
        }
        places.districts.push(PlaceDistrict { kind, outline, wards: placed });
    }
    places
}

/// Every edge of the graph is a road, and every node where three or more meet is a junction.
pub(crate) fn add_roads(g: &mut Generator, world: &mut World, graph: &Graph) {
    let mut at_node: Vec<Vec<Id>> = vec![Vec::new(); graph.nodes.len()];
    for edge in &graph.edges {
        let road = g.road(edge.name.clone(), edge.class, edge.points.clone());
        at_node[edge.a].push(road.id);
        if edge.b != edge.a {
            at_node[edge.b].push(road.id);
        }
        world.roads.push(road);
    }
    for (node, roads) in at_node.into_iter().enumerate() {
        if roads.len() < 3 {
            continue;
        }
        let widest = roads.iter().filter_map(|&id| world.road(id)).map(|r| r.width_m).fold(0.0, f32::max);
        world.junctions.push(Junction { id: g.ids.issue(), position: graph.nodes[node], roads, radius_m: widest / 2.0 + JUNCTION_MARGIN_M });
    }
}

/// Parks and buildings on every block.
fn add_blocks(g: &mut Generator, world: &mut World, graph: &Graph, places: &Places) {
    let obstacles = Obstacles::new(world);
    for face in graph.faces(|class| class.width_m() / 2.0) {
        let Some(usable) = lots::usable_area(&face.ring, &face.half_widths) else { continue };
        let center = Polygon::new(usable.clone()).centroid();
        let Some((kind, _)) = places.locate(center) else { continue };
        let c = character(kind);
        let style = c.style();
        if g.rng.chance(c.park_chance) && !obstacles.blocks(center) {
            let id = g.ids.issue();
            let kind = GreenKind::Park;
            world.greens.push(Green { id, kind, outline: Polygon::new(usable), buildable: kind.buildable(), fertility: kind.base_fertility(), wetness: kind.base_wetness() });
            continue;
        }
        let ids = &mut g.ids;
        let built = lots::buildings(&Block { style: &style, ward_of: &|p| places.locate(p).map_or(Id(0), |(_, ward)| ward) }, usable, &obstacles, &mut g.rng, || ids.issue());
        world.buildings.extend(built);
    }
}
