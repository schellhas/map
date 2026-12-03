//! From a block to buildings: the block is shrunk by its streets, cut into lots (recursively, along
//! its longer side, after Parish and Müller) and a building is placed on every lot that is not
//! in the way of water, rail or a motorway.

use super::shapes::{contains, inset, inset_by_cutting, min_rect, nearest_on_path, signed_area, split_by_line};
use super::zoning::Style;
use crate::geom::{Bounds, Point, Polygon, Rect};
use crate::rng::Rng;
use crate::world::{Building, Id, Lake, Rail, Road, World};
use std::collections::HashMap;

/// Space between the edge of a street and the first lot, for the pavement.
const PAVEMENT_M: f32 = 2.5;
/// Blocks smaller than this are not built on.
const MIN_BLOCK_M2: f32 = 250.0;
/// Lots smaller than this are dropped.
const MIN_LOT_M2: f32 = 45.0;
/// A lot is left empty at the border of its building: the building stands this far from the lot line.
const SETBACK_M: f32 = 1.5;
const MIN_SIDE_M: f32 = 4.0;
/// Lots are cut until they are at most this much bigger than the target.
const LOT_SLACK: f32 = 1.7;
const MAX_CUTS: usize = 10;
/// The cut may be this far (in lot lengths) from the middle.
const CUT_JITTER: f32 = 0.12;
/// Buildings stand on lots within this distance of a street; the inside of a huge block stays open.
const FRONTAGE_DEPTH_M: f32 = 55.0;
/// How often a footprint is shrunk to fit into an odd lot.
const FIT_TRIES: usize = 5;
const FIT_SHRINK: f32 = 0.88;
/// Distance buildings keep from water, rails and motorways, beyond the edge.
const OBSTACLE_MARGIN_M: f32 = 3.0;

/// What buildings must keep away from: water, rails, motorways and every street (a dead end that
/// reaches into a block is not part of the block's outline).
pub struct Obstacles {
    lakes: Vec<Polygon>,
    /// Lines with the half width of what runs along them.
    lines: Vec<(Vec<Point>, f32)>,
    /// Which lines have a segment near a cell of the map, to find the near ones quickly.
    index: HashMap<(i32, i32), Vec<usize>>,
}

/// Size of a cell of the index, in metres.
const CELL_M: f32 = 64.0;

impl Obstacles {
    pub fn new(world: &World) -> Self {
        let mut lines: Vec<(Vec<Point>, f32)> = Vec::new();
        lines.extend(world.rivers.iter().map(|r| (r.path.clone(), r.width_m / 2.0)));
        lines.extend(world.rails.iter().map(|r: &Rail| (r.path.clone(), r.bed_width_m() / 2.0)));
        lines.extend(world.roads.iter().map(|r: &Road| (r.path.clone(), r.width_m / 2.0)));
        let mut index: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, (path, half)) in lines.iter().enumerate() {
            let reach = half + OBSTACLE_MARGIN_M;
            for segment in path.windows(2) {
                let b = Bounds::enclosing(segment).inset(-reach);
                for x in cell(b.min.x)..=cell(b.max.x) {
                    for y in cell(b.min.y)..=cell(b.max.y) {
                        let list = index.entry((x, y)).or_default();
                        if list.last() != Some(&i) {
                            list.push(i);
                        }
                    }
                }
            }
        }
        Self { lakes: world.lakes.iter().map(|l: &Lake| l.outline.clone()).collect(), lines, index }
    }

    pub fn blocks(&self, p: Point) -> bool {
        let near_line = self
            .index
            .get(&(cell(p.x), cell(p.y)))
            .is_some_and(|ids| ids.iter().any(|&i| nearest_on_path(&self.lines[i].0, p).is_some_and(|(_, d)| d < self.lines[i].1 + OBSTACLE_MARGIN_M)));
        near_line || self.lakes.iter().any(|l| l.contains(p))
    }

    fn blocks_rect(&self, rect: &Rect) -> bool {
        self.blocks(rect.center) || rect.corners().iter().any(|&c| self.blocks(c))
    }
}

fn cell(v: f32) -> i32 {
    (v / CELL_M).floor() as i32
}

/// Points closer together than this on a block's outline are one.
const MERGE_M: f32 = 6.0;
/// A point that lies this close to the line between its neighbours is dropped.
const STRAIGHT_M: f32 = 0.4;
/// If a block is too narrow for its full margins, a little less is tried (shares of the margin;
/// never less than the street itself needs).
const MARGIN_SHARES: [f32; 2] = [1.0, 0.9];

/// The block shrunk by its streets and the pavement; `None` if nothing usable is left.
pub fn usable_area(ring: &[Point], half_widths: &[f32]) -> Option<Vec<Point>> {
    let (ring, widths) = simplify(ring, half_widths);
    MARGIN_SHARES.iter().find_map(|share| {
        let offsets: Vec<f32> = widths.iter().map(|w| (w + PAVEMENT_M) * share).collect();
        inset(&ring, &offsets).or_else(|| inset_by_cutting(&ring, &offsets)).filter(|inner| signed_area(inner).abs() >= MIN_BLOCK_M2)
    })
}

/// The outline without points that crowd together or lie on a straight line, so that the
/// shrinking does not trip over tiny edges. `widths[i]` belongs to the edge after point `i`.
fn simplify(ring: &[Point], widths: &[f32]) -> (Vec<Point>, Vec<f32>) {
    let mut points: Vec<Point> = Vec::new();
    let mut kept: Vec<f32> = Vec::new();
    for (&p, &w) in ring.iter().zip(widths) {
        if points.last().is_some_and(|last| last.distance(p) < MERGE_M) {
            continue;
        }
        points.push(p);
        kept.push(w);
    }
    // Drop points that lie on the line between their neighbours and where the street stays the same.
    let mut i = 0;
    while points.len() > 3 && i < points.len() {
        let n = points.len();
        let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let off_line = nearest_on_path(&[a, c], b).map_or(f32::MAX, |(_, d)| d);
        if off_line < STRAIGHT_M && kept[(i + n - 1) % n] == kept[i] {
            points.remove(i);
            kept.remove(i);
        } else {
            i += 1;
        }
    }
    (points, kept)
}

/// Cuts a polygon into lots of about `target` m².
pub fn subdivide(polygon: Vec<Point>, target: f32, rng: &mut Rng) -> Vec<Vec<Point>> {
    let mut lots = Vec::new();
    cut(polygon, target, rng, 0, &mut lots);
    lots
}

fn cut(polygon: Vec<Point>, target: f32, rng: &mut Rng, depth: usize, out: &mut Vec<Vec<Point>>) {
    let area = signed_area(&polygon).abs();
    if area < MIN_LOT_M2 {
        return;
    }
    let Some(rect) = min_rect(&polygon) else { return };
    if area <= target * LOT_SLACK || depth >= MAX_CUTS || rect.length < 2.0 * MIN_SIDE_M {
        out.push(polygon);
        return;
    }
    // Cut across the longer side, a little off the middle.
    let direction = (rect.angle.cos(), rect.angle.sin());
    let offset = rng.range(-CUT_JITTER, CUT_JITTER) * rect.length;
    let origin = Point::new(rect.center.x + direction.0 * offset, rect.center.y + direction.1 * offset);
    let (a, b) = split_by_line(&polygon, origin, direction);
    for part in [a, b] {
        if !part.is_empty() {
            cut(part, target, rng, depth + 1, out);
        }
    }
}

/// The footprint of a building on a lot: the lot's enclosing rectangle, set back from the lot
/// line and shrunk to cover only `cover` of it, and shrunk further until its corners are on the
/// lot.
pub fn footprint(lot: &[Point], cover: f32) -> Option<Rect> {
    let rect = min_rect(lot)?;
    let (mut length, mut depth) = (rect.length - 2.0 * SETBACK_M, rect.depth - 2.0 * SETBACK_M);
    if length < MIN_SIDE_M || depth < MIN_SIDE_M {
        return None;
    }
    let k = cover.clamp(0.05, 1.0).sqrt();
    (length, depth) = ((length * k).max(MIN_SIDE_M), (depth * k).max(MIN_SIDE_M));
    for _ in 0..FIT_TRIES {
        let fitted = Rect { length, depth, ..rect };
        if fitted.corners().iter().all(|&c| contains(lot, c)) {
            return Some(fitted);
        }
        (length, depth) = (length * FIT_SHRINK, depth * FIT_SHRINK);
        if length < MIN_SIDE_M || depth < MIN_SIDE_M {
            return None;
        }
    }
    None
}

/// What to build in a block: the lots and their buildings, in the order of the lots.
pub struct Block<'a> {
    pub style: &'a Style<'a>,
    /// The ward at a point: every building belongs to the ward it stands in.
    pub ward_of: &'a dyn Fn(Point) -> Id,
}

/// The buildings of one block (ids are issued by `issue`).
pub fn buildings(block: &Block, usable: Vec<Point>, obstacles: &Obstacles, rng: &mut Rng, mut issue: impl FnMut() -> Id) -> Vec<Building> {
    let c = block.style;
    let target = c.plot_m.0 * c.plot_m.1 * rng.range(0.7, 1.4);
    let border = Polygon::new(usable.clone());
    let mut out = Vec::new();
    for lot in subdivide(usable, target, rng) {
        let lot_poly = Polygon::new(lot.clone());
        if border.distance_to_boundary(lot_poly.centroid()) > FRONTAGE_DEPTH_M || !rng.chance(c.occupancy) {
            continue;
        }
        let Some(rect) = footprint(&lot, rng.range(c.cover.0, c.cover.1)) else { continue };
        if obstacles.blocks_rect(&rect) {
            continue;
        }
        let (lo, hi) = c.floors;
        let u = rng.unit();
        let floors = lo + ((f32::from(hi - lo) + 0.999) * u * u) as u8;
        let usage = rng.pick_weighted(c.uses);
        let capacity = (rect.area() * f32::from(floors) * 0.8 / usage.area_per_person()) as u32;
        let age = c.age_years;
        out.push(Building {
            id: issue(),
            ward: (block.ward_of)(rect.center),
            footprint: rect,
            floors,
            usage,
            capacity,
            age_years: age.0 + rng.below(usize::from(age.1 - age.0) + 1) as u16,
            condition: rng.range(c.condition.0, c.condition.1),
            quality: rng.range(c.quality.0, c.quality.1),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Bounds;
    use crate::world::{DistrictKind, Id};

    fn rect_poly(w: f32, h: f32) -> Vec<Point> {
        Bounds::new(0.0, 0.0, w, h).to_polygon().points
    }

    fn area(p: &[Point]) -> f32 {
        signed_area(p).abs()
    }

    #[test]
    fn a_block_shrinks_by_its_streets_and_the_pavement() {
        let inner = usable_area(&rect_poly(100.0, 100.0), &[4.0; 4]).unwrap();
        let side = 100.0 - 2.0 * (4.0 + PAVEMENT_M);
        assert!((area(&inner) - side * side).abs() < 1.0);
        assert!(usable_area(&rect_poly(10.0, 10.0), &[4.0; 4]).is_none(), "nothing is left of a tiny block");
        assert!(usable_area(&rect_poly(30.0, 30.0), &[0.0; 4]).is_some_and(|a| area(&a) < 900.0));
    }

    #[test]
    fn crowded_and_straight_points_do_not_stop_a_block_from_being_used() {
        let mut ring = Vec::new();
        let mut widths = Vec::new();
        // A square of 100 m with a point every 2 m along every side.
        for (from, to) in [((0.0, 0.0), (100.0, 0.0)), ((100.0, 0.0), (100.0, 100.0)), ((100.0, 100.0), (0.0, 100.0)), ((0.0, 100.0), (0.0, 0.0))] {
            for k in 0..50 {
                let t = k as f32 / 50.0;
                ring.push(Point::new(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t));
                widths.push(4.0);
            }
        }
        let inner = usable_area(&ring, &widths).expect("usable");
        let side = 100.0 - 2.0 * (4.0 + PAVEMENT_M);
        assert!((area(&inner) - side * side).abs() < 2.0);
        assert!(inner.len() <= 8, "the straight points are gone: {}", inner.len());
    }

    #[test]
    fn lots_tile_the_block_and_are_about_the_target_size() {
        let mut rng = Rng::new(3);
        let block = rect_poly(180.0, 90.0);
        let lots = subdivide(block, 600.0, &mut rng);
        let total: f32 = lots.iter().map(|l| area(l)).sum();
        assert!((total - 180.0 * 90.0).abs() < 1.0, "the lots cover the block: {total}");
        assert!(lots.len() >= 16 && lots.len() <= 40, "{} lots", lots.len());
        assert!(lots.iter().all(|l| area(l) <= 600.0 * LOT_SLACK + 1.0));
    }

    #[test]
    fn a_small_block_is_one_lot() {
        assert_eq!(subdivide(rect_poly(20.0, 20.0), 600.0, &mut Rng::new(1)).len(), 1);
    }

    #[test]
    fn the_footprint_lies_on_its_lot_and_covers_only_part_of_it() {
        let lot = rect_poly(30.0, 20.0);
        let f = footprint(&lot, 0.8).unwrap();
        assert!(f.corners().iter().all(|&c| contains(&lot, c)));
        assert!(f.area() < 600.0 * 0.85 && f.area() > 600.0 * 0.4, "{}", f.area());
        assert!(footprint(&rect_poly(5.0, 5.0), 1.0).is_none(), "a lot too small for a building");
    }

    #[test]
    fn an_odd_shaped_lot_still_gets_a_footprint_inside_it() {
        let wedge = vec![Point::new(0.0, 0.0), Point::new(40.0, 0.0), Point::new(10.0, 20.0)];
        if let Some(f) = footprint(&wedge, 0.9) {
            assert!(f.corners().iter().all(|&c| contains(&wedge, c)));
        }
    }

    #[test]
    fn buildings_keep_away_from_water_rails_and_motorways() {
        let mut world = World::default();
        world.rivers.push(crate::world::River {
            id: Id(1),
            name: "r".into(),
            path: vec![Point::new(0.0, 50.0), Point::new(200.0, 50.0)],
            flow_m3s: 1.0,
            depth_m: 1.0,
            width_m: 20.0,
            navigable: false,
            bank: crate::world::BankKind::Natural,
            water_quality: 1.0,
        });
        let obstacles = Obstacles::new(&world);
        assert!(obstacles.blocks(Point::new(100.0, 55.0)));
        assert!(obstacles.blocks(Point::new(100.0, 62.0)), "inside the margin");
        assert!(!obstacles.blocks(Point::new(100.0, 90.0)));
    }

    #[test]
    fn a_block_gets_buildings_that_belong_to_its_ward_and_stand_on_it() {
        let character = super::super::zoning::character(DistrictKind::Housing);
        let ward_of = |_: Point| Id(9);
        let style = character.style();
        let block = Block { style: &style, ward_of: &ward_of };
        let usable = rect_poly(160.0, 80.0);
        let mut next = 0;
        let made = buildings(&block, usable.clone(), &Obstacles::new(&World::default()), &mut Rng::new(2), || {
            next += 1;
            Id(next)
        });
        assert!(made.len() >= 8, "{} buildings", made.len());
        for b in &made {
            assert_eq!(b.ward, Id(9));
            assert!(b.footprint.corners().iter().all(|&c| contains(&usable, c)));
            assert!((character.floors.0..=character.floors.1).contains(&b.floors));
            assert!(b.capacity > 0);
        }
        // No two buildings overlap.
        for (i, a) in made.iter().enumerate() {
            assert!(made.iter().skip(i + 1).all(|b| !a.footprint.overlaps(&b.footprint)));
        }
    }

    #[test]
    fn the_middle_of_a_huge_block_stays_open() {
        let character = super::super::zoning::character(DistrictKind::Housing);
        let ward_of = |_: Point| Id(1);
        let style = character.style();
        let block = Block { style: &style, ward_of: &ward_of };
        let usable = rect_poly(600.0, 600.0);
        let mut next = 0;
        let made = buildings(&block, usable, &Obstacles::new(&World::default()), &mut Rng::new(4), || {
            next += 1;
            Id(next)
        });
        assert!(!made.is_empty());
        assert!(made.iter().all(|b| {
            let p = b.footprint.center;
            p.x.min(600.0 - p.x).min(p.y.min(600.0 - p.y)) < FRONTAGE_DEPTH_M + 20.0
        }));
    }
}
