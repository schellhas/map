//! One city: rings and spokes bent by noise, split into districts of different kinds, each split
//! into wards, each ward cut into blocks by small streets and filled with buildings.
//!
//! The wards and districts are exactly the parts of the layout, so they tile their parent without
//! gaps. Rings and spokes are the main streets, the small streets run inside the wards.

use super::blocks::{self, Block, Obstacles, Site, SIDEWALK_M};
use super::layout::Layout;
use super::names::MINOR_STREET_SUFFIXES;
use super::zoning::{self, Character};
use super::Generator;
use crate::geom::{Point, Polygon};
use crate::world::{City, District, DistrictKind, Green, GreenKind, Id, RoadClass, Ward, World};
use std::ops::Range;

/// A block of at least this size per side is cut again by a small street.
const BLOCK_SIZE_M: f32 = 85.0;
const MAX_CUTS: usize = 2;
/// A park covers its block minus a little, so the streets around it stay visible.
const PARK_SHRINK: f32 = 0.94;
/// Blocks smaller than this are never parks.
const MIN_PARK_AREA_M2: f32 = 2500.0;
/// The open square in the middle of the city.
const PLAZA_RADIUS_M: f32 = 38.0;

/// The rings from `rings.start` to `rings.end`, divided into sectors (one district each) around
/// the city, and into wards of `ward_spokes` spokes.
pub struct Zone {
    pub rings: Range<usize>,
    pub ward_spokes: usize,
    pub sectors: &'static [DistrictKind],
}

pub struct Plan {
    pub center: Point,
    pub radii: &'static [f32],
    pub spokes: usize,
    pub zones: &'static [Zone],
    /// What the outermost ring is: a motorway around a big city, an avenue around a town.
    pub outer_ring: RoadClass,
}

impl Plan {
    /// Spokes per sector in the zone with the most sectors; the spokes between are plain streets.
    fn avenue_spacing(&self) -> usize {
        let sectors = self.zones.iter().map(|z| z.sectors.len()).max().unwrap_or(1);
        self.spokes / sectors
    }

    fn ring_class(&self, ring: usize) -> RoadClass {
        if ring + 1 == self.radii.len() {
            self.outer_ring
        } else if self.zones.iter().any(|z| z.rings.start == ring) {
            RoadClass::Avenue
        } else {
            RoadClass::Street
        }
    }

    fn spoke_class(&self, spoke: usize) -> RoadClass {
        if spoke.is_multiple_of(self.avenue_spacing()) { RoadClass::Avenue } else { RoadClass::Street }
    }
}

fn clearance(class: RoadClass) -> f32 {
    class.width_m() / 2.0 + SIDEWALK_M
}

pub fn add(g: &mut Generator, world: &mut World, plan: &Plan, layout: &Layout) {
    let (rings, spokes) = (layout.rings() as f32, layout.spokes() as f32);
    let mut obstacles = Obstacles::of(world);

    let city = City { id: g.ids.issue(), name: g.names.city(), outline: Polygon::new(layout.outline(0.0, rings, 0.0, spokes)) };
    add_main_streets(g, world, plan, layout);
    add_plaza(g, world, layout, &mut obstacles);

    for zone in plan.zones {
        let per_sector = plan.spokes / zone.sectors.len();
        for (index, &kind) in zone.sectors.iter().enumerate() {
            let (v0, v1) = ((index * per_sector) as f32, ((index + 1) * per_sector) as f32);
            let (u0, u1) = (zone.rings.start as f32, zone.rings.end as f32);
            let district = District {
                id: g.ids.issue(),
                name: g.names.district(kind),
                kind,
                city: city.id,
                outline: Polygon::new(layout.outline(u0, u1, v0, v1)),
            };
            let district_id = district.id;
            world.districts.push(district);
            for ring in zone.rings.clone() {
                for first in (index * per_sector..(index + 1) * per_sector).step_by(zone.ward_spokes) {
                    let area = Area { u: (ring as f32, ring as f32 + 1.0), v: (first as f32, (first + zone.ward_spokes) as f32) };
                    add_ward(g, world, plan, layout, &obstacles, district_id, kind, &area);
                }
            }
        }
    }
    world.cities.push(city);
}

/// A rectangle of the layout.
struct Area {
    u: (f32, f32),
    v: (f32, f32),
}

/// Every ring and every spoke is one named street; together they are the main streets.
fn add_main_streets(g: &mut Generator, world: &mut World, plan: &Plan, layout: &Layout) {
    let (rings, spokes) = (layout.rings(), layout.spokes());
    for ring in 1..=rings {
        let class = plan.ring_class(ring);
        let name = name_for(g, class);
        let path = layout.arc(ring as f32, 0.0, spokes as f32);
        world.roads.push(g.road(name, class, path));
    }
    for spoke in 0..spokes {
        let class = plan.spoke_class(spoke);
        let name = name_for(g, class);
        let path = layout.spoke(spoke as f32, 0.0, rings as f32);
        world.roads.push(g.road(name, class, path));
    }
}

fn name_for(g: &mut Generator, class: RoadClass) -> String {
    match class {
        RoadClass::Highway => g.names.highway(),
        RoadClass::Avenue => g.names.avenue(),
        _ => g.names.street(),
    }
}

/// A small public square in the very middle: a park where nothing is built.
fn add_plaza(g: &mut Generator, world: &mut World, layout: &Layout, obstacles: &mut Obstacles) {
    let center = layout.center();
    let outline = Polygon::new(
        (0..24)
            .map(|i| {
                let angle = std::f32::consts::TAU * i as f32 / 24.0;
                Point::new(center.x + PLAZA_RADIUS_M * angle.cos(), center.y + PLAZA_RADIUS_M * angle.sin())
            })
            .collect(),
    );
    obstacles.add_plaza(outline.clone());
    world.greens.push(park(g, outline));
}

fn park(g: &mut Generator, outline: Polygon) -> Green {
    let kind = GreenKind::Park;
    Green {
        id: g.ids.issue(),
        kind,
        outline,
        buildable: kind.buildable(),
        fertility: kind.base_fertility(),
        wetness: kind.base_wetness(),
    }
}

#[allow(clippy::too_many_arguments)]
fn add_ward(g: &mut Generator, world: &mut World, plan: &Plan, layout: &Layout, obstacles: &Obstacles, district: Id, kind: DistrictKind, area: &Area) {
    let ward = Ward {
        id: g.ids.issue(),
        name: g.names.ward(),
        district,
        outline: Polygon::new(layout.outline(area.u.0, area.u.1, area.v.0, area.v.1)),
    };
    let ward_id = ward.id;
    let ward_name = ward.name.clone();
    world.wards.push(ward);

    // Cut the ward into blocks. Along the rings the ward is as deep as one ring. Around the city it
    // is cut at every spoke that runs through it (those are main streets already) and, where a
    // stretch is long, by small streets of its own.
    let (u_mid, v_mid) = ((area.u.0 + area.u.1) / 2.0, (area.v.0 + area.v.1) / 2.0);
    let cuts = |length: f32| ((length / BLOCK_SIZE_M).round() as usize).clamp(1, MAX_CUTS);
    let down = cuts(layout.spoke_length(v_mid, area.u.0, area.u.1));
    let u_lines: Vec<(f32, bool)> = (0..=down).map(|i| (lerp(area.u, i, down), i == 0 || i == down)).collect();
    let mut v_lines: Vec<(f32, bool)> = Vec::new();
    for spoke in area.v.0 as usize..area.v.1 as usize {
        let across = cuts(layout.arc_length(u_mid, spoke as f32, spoke as f32 + 1.0));
        v_lines.extend((0..across).map(|i| (spoke as f32 + i as f32 / across as f32, i == 0)));
    }
    v_lines.push((area.v.1, true));

    let mut street_names = MINOR_STREET_SUFFIXES.iter();
    let mut minor_street = |g: &mut Generator, world: &mut World, path: Vec<Point>| {
        let suffix = street_names.next().expect("a ward has fewer small streets than street endings");
        world.roads.push(g.road(format!("{ward_name} {suffix}"), RoadClass::Street, path));
    };
    for &(u, is_main) in &u_lines {
        if !is_main {
            minor_street(g, world, layout.arc(u, area.v.0, area.v.1));
        }
    }
    for &(v, is_main) in &v_lines {
        if !is_main {
            minor_street(g, world, layout.spoke(v, area.u.0, area.u.1));
        }
    }

    // Build on every block. Edges that are main streets keep buildings further away.
    let character = zoning::character(kind);
    let edge = |is_main: bool, class: RoadClass| clearance(if is_main { class } else { RoadClass::Street });
    let spoke_at = |v: f32| plan.spoke_class(v.round() as usize % plan.spokes);
    for rows in u_lines.windows(2) {
        for cols in v_lines.windows(2) {
            let (u, v) = ((rows[0].0, rows[1].0), (cols[0].0, cols[1].0));
            let margins = [
                edge(rows[0].1, plan.ring_class(rows[0].0.round() as usize)),
                edge(cols[1].1, spoke_at(cols[1].0)),
                edge(rows[1].1, plan.ring_class(rows[1].0.round() as usize)),
                edge(cols[0].1, spoke_at(cols[0].0)),
            ];
            let block = Block::new(layout, u, v, margins);
            build_block(g, world, layout, obstacles, character, ward_id, &block, u, v);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_block(g: &mut Generator, world: &mut World, layout: &Layout, obstacles: &Obstacles, character: &Character, ward: Id, block: &Block, u: (f32, f32), v: (f32, f32)) {
    if block.outline.area() >= MIN_PARK_AREA_M2 && g.rng.chance(character.park_chance) {
        let center = block.outline.centroid();
        let shrunk = block.outline.points.iter().map(|p| center.lerp(*p, PARK_SHRINK)).collect();
        world.greens.push(park(g, Polygon::new(shrunk)));
        return;
    }
    blocks::fill(g, world, &Site { layout, block, u, v, ward, character, obstacles });
}

/// The `i`-th of `n` equal steps from `range.0` to `range.1`.
fn lerp(range: (f32, f32), i: usize, n: usize) -> f32 {
    range.0 + (range.1 - range.0) * i as f32 / n as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZONES: &[Zone] = &[
        Zone { rings: 0..1, ward_spokes: 4, sectors: &[DistrictKind::Centre] },
        Zone { rings: 1..3, ward_spokes: 2, sectors: &[DistrictKind::Housing, DistrictKind::Industry] },
    ];
    const PLAN: Plan = Plan { center: Point::new(0.0, 0.0), radii: &[0.0, 100.0, 200.0, 300.0], spokes: 8, zones: ZONES, outer_ring: RoadClass::Highway };

    #[test]
    fn main_streets_get_their_class_from_where_they_are() {
        assert_eq!(PLAN.ring_class(3), RoadClass::Highway);
        assert_eq!(PLAN.ring_class(1), RoadClass::Avenue, "the border of a zone");
        assert_eq!(PLAN.ring_class(2), RoadClass::Street);
        assert_eq!(PLAN.spoke_class(0), RoadClass::Avenue);
        assert_eq!(PLAN.spoke_class(4), RoadClass::Avenue, "the border between two sectors");
        assert_eq!(PLAN.spoke_class(3), RoadClass::Street);
    }

    #[test]
    fn wider_streets_keep_buildings_further_away() {
        assert!(clearance(RoadClass::Highway) > clearance(RoadClass::Street));
        assert!(clearance(RoadClass::Street) > SIDEWALK_M);
    }

    #[test]
    fn lerp_divides_a_range_evenly() {
        assert_eq!(lerp((2.0, 4.0), 0, 4), 2.0);
        assert_eq!(lerp((2.0, 4.0), 2, 4), 3.0);
        assert_eq!(lerp((2.0, 4.0), 4, 4), 4.0);
    }
}
