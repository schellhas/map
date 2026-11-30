//! A block is the part of a ward between four streets. It is either left as a park or filled with
//! buildings: on a grid of plots along the local direction of the streets, each plot with its own
//! size, height and use.

use super::layout::Layout;
use super::zoning::Character;
use super::Generator;
use crate::geom::{distance_to_path, Point, Polygon, Rect};
use crate::world::{Building, Id, World};

/// Buildings keep this far from a river bank (on top of half its width) and from a rail.
const RIVER_CLEARANCE_M: f32 = 12.0;
const RAIL_CLEARANCE_M: f32 = 14.0;
/// Free strip between two buildings.
const GAP_M: f32 = 3.0;
/// A building that does not fit is tried again at these fractions of its size.
const SHRINK_STEPS: [f32; 3] = [1.0, 0.8, 0.62];
/// Smaller buildings are not worth placing.
const MIN_SIDE_M: f32 = 8.0;
/// Space kept free between a building and the middle of the street next to it, besides half the
/// street's width.
pub const SIDEWALK_M: f32 = 2.0;

/// Things in the way of buildings: rivers, rails and open plazas.
pub struct Obstacles {
    lines: Vec<(Vec<Point>, f32)>,
    plazas: Vec<Polygon>,
}

impl Obstacles {
    pub fn of(world: &World) -> Self {
        let rivers = world.rivers.iter().map(|r| (r.path.clone(), r.width_m / 2.0 + RIVER_CLEARANCE_M));
        let rails = world.rails.iter().map(|r| (r.path.clone(), RAIL_CLEARANCE_M));
        Self { lines: rivers.chain(rails).collect(), plazas: Vec::new() }
    }

    pub fn add_plaza(&mut self, outline: Polygon) {
        self.plazas.push(outline);
    }

    fn blocks(&self, p: Point) -> bool {
        self.lines.iter().any(|(path, clearance)| distance_to_path(path, p) < *clearance) || self.plazas.iter().any(|z| z.contains(p))
    }
}

/// The four streets around a block and how far buildings must keep from each.
pub struct Block {
    pub outline: Polygon,
    /// The clearances to the edges, in the order `new` takes them.
    pub margins: [f32; 4],
    edges: Vec<(Vec<Point>, f32)>,
}

impl Block {
    /// The block between rings `u` and spokes `v`; `margins` are the clearances to the edges at
    /// `u.0`, `v.1`, `u.1` and `v.0`, in that order.
    pub fn new(layout: &Layout, u: (f32, f32), v: (f32, f32), margins: [f32; 4]) -> Self {
        let edges = vec![
            (layout.arc(u.0, v.0, v.1), margins[0]),
            (layout.spoke(v.1, u.0, u.1), margins[1]),
            (layout.arc(u.1, v.0, v.1), margins[2]),
            (layout.spoke(v.0, u.0, u.1), margins[3]),
        ];
        Self { outline: Polygon::new(layout.outline(u.0, u.1, v.0, v.1)), margins, edges }
    }

    /// True when the whole rectangle lies inside the block and clear of its streets.
    fn fits(&self, rect: &Rect) -> bool {
        rect.corners().iter().all(|&c| self.outline.contains(c) && self.edges.iter().all(|(path, margin)| distance_to_path(path, c) >= *margin))
    }
}

/// Where in the layout a block is, and what is built there.
pub struct Site<'a> {
    pub layout: &'a Layout,
    pub block: &'a Block,
    pub u: (f32, f32),
    pub v: (f32, f32),
    pub ward: Id,
    pub character: &'a Character,
    pub obstacles: &'a Obstacles,
}

/// Fills the block with buildings. The plots lie on a grid inside the block, kept back from the
/// streets by their clearances, so that nearly every plot can really be built on.
pub fn fill(g: &mut Generator, world: &mut World, site: &Site) {
    let (u_mid, v_mid) = ((site.u.0 + site.u.1) / 2.0, (site.v.0 + site.v.1) / 2.0);
    let (full_w, full_d) = (site.layout.arc_length(u_mid, site.v.0, site.v.1), site.layout.spoke_length(v_mid, site.u.0, site.u.1));
    let [m_u0, m_v1, m_u1, m_v0] = site.block.margins;
    let (width_m, depth_m) = (full_w - m_v0 - m_v1, full_d - m_u0 - m_u1);
    if width_m < MIN_SIDE_M || depth_m < MIN_SIDE_M {
        return;
    }
    let u = (site.u.0 + (site.u.1 - site.u.0) * m_u0 / full_d, site.u.1 - (site.u.1 - site.u.0) * m_u1 / full_d);
    let v = (site.v.0 + (site.v.1 - site.v.0) * m_v0 / full_w, site.v.1 - (site.v.1 - site.v.0) * m_v1 / full_w);

    // Every block has its own plot size, so neighbouring blocks differ.
    let plot_w = site.character.plot_m.0 * g.rng.range(0.85, 1.3);
    let plot_d = site.character.plot_m.1 * g.rng.range(0.85, 1.3);
    let (cols, rows) = ((width_m / plot_w).round().max(1.0) as usize, (depth_m / plot_d).round().max(1.0) as usize);
    let (cell_w, cell_d) = (width_m / cols as f32, depth_m / rows as f32);

    let mut placed: Vec<Rect> = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            if !g.rng.chance(site.character.occupancy) {
                continue;
            }
            let (pu, pv) = (u.0 + (u.1 - u.0) * (row as f32 + 0.5) / rows as f32, v.0 + (v.1 - v.0) * (col as f32 + 0.5) / cols as f32);
            let (cover_w, cover_d) = (g.rng.range(site.character.cover.0, site.character.cover.1), g.rng.range(site.character.cover.0, site.character.cover.1));
            // A building leaves a gap to its neighbours on the plot grid.
            let ideal = Rect {
                center: site.layout.at(pu, pv),
                length: (cell_w * cover_w).min(cell_w - GAP_M),
                depth: (cell_d * cover_d).min(cell_d - GAP_M),
                angle: site.layout.heading(pu, pv),
            };
            // Where the block is narrow or curved, a smaller building may still fit.
            let Some(footprint) = SHRINK_STEPS.iter().map(|&k| Rect { length: ideal.length * k, depth: ideal.depth * k, ..ideal }).find(|r| {
                r.length >= MIN_SIDE_M
                    && r.depth >= MIN_SIDE_M
                    && site.block.fits(r)
                    && !site.obstacles.blocks(r.center)
                    && r.corners().iter().all(|&c| !site.obstacles.blocks(c))
                    && placed.iter().all(|other| !r.grown(GAP_M / 2.0).overlaps(other))
            }) else {
                continue;
            };
            placed.push(footprint);
            let building = building(g, site, footprint);
            world.buildings.push(building);
        }
    }
}

fn building(g: &mut Generator, site: &Site, footprint: Rect) -> Building {
    let character = site.character;
    let usage = g.rng.pick_weighted(character.uses);
    let (lo, hi) = character.floors;
    let floors = lo + g.rng.below(usize::from(hi - lo) + 1) as u8;
    let (youngest, oldest) = character.age_years;
    let age_years = youngest + g.rng.below(usize::from(oldest - youngest) + 1) as u16;
    // Floor area is a bit smaller than footprint times floors: walls, stairs, lifts.
    let floor_area = footprint.area() * f32::from(floors) * 0.75;
    Building {
        id: g.ids.issue(),
        ward: site.ward,
        footprint,
        floors,
        usage,
        capacity: ((floor_area / usage.area_per_person()).round() as u32).max(1),
        age_years,
        condition: (1.0 - f32::from(age_years) / 250.0 + g.rng.range(-0.12, 0.12)).clamp(0.05, 1.0),
    }
}

