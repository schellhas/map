//! From a block to buildings: the block is shrunk by its streets, cut into lots (recursively, along
//! its longer side, after Parish and Müller) and a building is placed on a density-selected share
//! of viable lots, avoiding water, rail and roads.

use super::shapes::{contains, inset, inset_by_cutting, min_rect, nearest_on_path, signed_area, split_by_line};
use super::zoning::Style;
use crate::geom::{Bounds, Point, Polygon, Rect};
use crate::rng::Rng;
use crate::world::{Building, Id, Lake, Rail, Road, World};
use std::collections::HashMap;

/// Space between the edge of a street and the first lot, for the pavement.
const PAVEMENT_M: f32 = 2.5;
/// Any usable block with room for an 8 m² footprint is eligible for buildings.
const MIN_BLOCK_M2: f32 = 8.0;
/// Smaller fragments cannot hold the minimum 8 m² building footprint.
const MIN_LOT_M2: f32 = 8.0;
/// A small clearance keeps buildings off lot boundaries without ruling out compact footprints.
const SETBACK_M: f32 = 0.5;
const MIN_SIDE_M: f32 = 2.0;
const MIN_FOOTPRINT_M2: f32 = 8.0;
/// Lots are cut until they are at most this much bigger than the target.
const LOT_SLACK: f32 = 1.3;
const MAX_CUTS: usize = 10;
/// The cut may be this far (in lot lengths) from the middle.
const CUT_JITTER: f32 = 0.12;
/// How often a footprint is shrunk to fit into an odd lot.
const FIT_TRIES: usize = 5;
const FIT_SHRINK: f32 = 0.88;
/// Clearance buildings keep beyond the edge of water, rails and roads.
const OBSTACLE_MARGIN_M: f32 = 3.0;

/// What buildings must keep away from: water, rails, motorways and every street (a dead end that
/// reaches into a block is not part of the block's outline).
pub struct Obstacles {
    lakes: Vec<Polygon>,
    /// Lines with the half width of what runs along them.
    lines: Vec<(Vec<Point>, f32)>,
    /// First road centerline in `lines`; roads follow water and rail lines.
    road_line_start: usize,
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
        let road_line_start = lines.len();
        lines.extend(world.roads.iter().map(|r: &Road| (r.path.clone(), r.width_m / 2.0)));
        let mut index: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, (path, half)) in lines.iter().enumerate() {
            let frontage_allowance = if i >= road_line_start { 6.0 } else { 0.0 };
            let reach = half + OBSTACLE_MARGIN_M + frontage_allowance;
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
        Self { lakes: world.lakes.iter().map(|l: &Lake| l.outline.clone()).collect(), lines, road_line_start, index }
    }

    pub fn blocks(&self, p: Point) -> bool {
        let near_line = self
            .index
            .get(&(cell(p.x), cell(p.y)))
            .is_some_and(|ids| ids.iter().any(|&i| nearest_on_path(&self.lines[i].0, p).is_some_and(|(_, d)| d < self.lines[i].1 + OBSTACLE_MARGIN_M)));
        near_line || self.lakes.iter().any(|l| l.contains(p))
    }

    /// A frontage is one whole building side near the same road, not just a corner near it.
    fn has_street_frontage(&self, footprint: crate::world::Footprint) -> bool {
        if self.lines.len() == self.road_line_start {
            return true;
        }
        let points = footprint.points();
        (0..points.len()).any(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            let samples = [a, a.lerp(b, 0.5), b];
            samples.iter()
                .filter_map(|point| self.index.get(&(cell(point.x), cell(point.y))))
                .flatten()
                .copied()
                .filter(|&i| i >= self.road_line_start)
                .any(|i| {
                    let (path, half_width) = &self.lines[i];
                    let reach = half_width + PAVEMENT_M + SETBACK_M + 6.0;
                    samples.iter().all(|&point| nearest_on_path(path, point).is_some_and(|(_, distance)| distance <= reach))
                })
        })
    }

    fn blocks_footprint(&self, footprint: crate::world::Footprint) -> bool {
        let points = footprint.points();
        self.blocks(footprint.center())
            || points.iter().any(|&p| self.blocks(p))
            || points.iter().enumerate().any(|(i, &p)| self.blocks(p.lerp(points[(i + 1) % points.len()], 0.5)))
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
pub fn rectangular_footprint(lot: &[Point], cover: f32) -> Option<Rect> {
    let rect = min_rect(lot)?;
    let (max_length, max_depth) = (rect.length - 2.0 * SETBACK_M, rect.depth - 2.0 * SETBACK_M);
    let max_area = max_length * max_depth;
    if max_length < MIN_SIDE_M || max_depth < MIN_SIDE_M || max_area < MIN_FOOTPRINT_M2 {
        return None;
    }
    // Respect the density-driven cover where possible, but never shrink a viable lot below 8 m².
    let minimum_cover = ((MIN_FOOTPRINT_M2 + 0.01) / max_area).sqrt();
    let k = cover.clamp(0.05, 1.0).sqrt().max(minimum_cover);
    let (mut length, mut depth) = ((max_length * k).max(MIN_SIDE_M), (max_depth * k).max(MIN_SIDE_M));
    for _ in 0..FIT_TRIES {
        let fitted = Rect { length, depth, ..rect };
        if fitted.corners().iter().all(|&c| contains(lot, c)) {
            return (fitted.area() >= MIN_FOOTPRINT_M2).then_some(fitted);
        }
        (length, depth) = (length * FIT_SHRINK, depth * FIT_SHRINK);
        if length < MIN_SIDE_M || depth < MIN_SIDE_M || length * depth < MIN_FOOTPRINT_M2 {
            return None;
        }
    }
    None
}

/// Gives a rectangular lot a slightly irregular quadrilateral footprint, keeping every corner
/// inside the lot while avoiding a city of identical right-angled boxes.
pub fn irregular_footprint(lot: &[Point], cover: f32, rng: &mut Rng) -> Option<[Point; 4]> {
    let rect = rectangular_footprint(lot, cover)?;
    if rect.area() < MIN_FOOTPRINT_M2 * 1.5 {
        return None;
    }
    let center = rect.center;
    let points = rect.corners().map(|corner| center.lerp(corner, rng.range(0.82, 1.0)));
    let footprint = crate::world::Footprint::Quadrilateral(points);
    (footprint.area() >= MIN_FOOTPRINT_M2 && points.iter().all(|&point| contains(lot, point))).then_some(points)
}

/// Makes a compact triangle at an acute lot corner, where a rectangular footprint would leave a
/// useless wedge. The triangle is inset from both street-facing sides and never smaller than 8 m².
pub fn triangular_footprint(lot: &[Point], cover: f32) -> Option<[Point; 3]> {
    if lot.len() < 3 {
        return None;
    }
    let area_sign = signed_area(lot).signum();
    let center = Polygon::new(lot.to_vec()).centroid();
    let mut candidates = Vec::new();
    for i in 0..lot.len() {
        let previous = lot[(i + lot.len() - 1) % lot.len()];
        let tip = lot[i];
        let next = lot[(i + 1) % lot.len()];
        let (to_previous, to_next) = (previous.distance(tip), next.distance(tip));
        if to_previous <= SETBACK_M || to_next <= SETBACK_M {
            continue;
        }
        let cross = (tip.x - previous.x) * (next.y - tip.y) - (tip.y - previous.y) * (next.x - tip.x);
        if cross * area_sign <= 0.0 {
            continue;
        }
        let (a, b) = (previous.x - tip.x, previous.y - tip.y);
        let (c, d) = (next.x - tip.x, next.y - tip.y);
        let angle = ((a * c + b * d) / (to_previous * to_next)).clamp(-1.0, 1.0).acos();
        if angle >= 80.0_f32.to_radians() {
            continue;
        }
        let side_a = to_previous - SETBACK_M;
        let side_b = to_next - SETBACK_M;
        let max_area = 0.5 * side_a * side_b * angle.sin();
        if max_area < MIN_FOOTPRINT_M2 {
            continue;
        }
        let mut scale = cover.clamp(0.05, 1.0).sqrt().max(((MIN_FOOTPRINT_M2 + 0.01) / max_area).sqrt());
        let inset = (center.distance(tip) - SETBACK_M).max(0.0) / center.distance(tip).max(1e-6);
        let inner_tip = tip.lerp(center, 1.0 - inset);
        let make_triangle = |scale: f32| [inner_tip, tip.lerp(previous, side_a * scale / to_previous), tip.lerp(next, side_b * scale / to_next)];
        let mut points = make_triangle(scale);
        let mut triangle_area = crate::world::Footprint::Triangle(points).area();
        if triangle_area < MIN_FOOTPRINT_M2 {
            scale = (scale * ((MIN_FOOTPRINT_M2 + 0.01) / triangle_area).sqrt()).min(1.0);
            points = make_triangle(scale);
            triangle_area = crate::world::Footprint::Triangle(points).area();
        }
        if triangle_area < MIN_FOOTPRINT_M2 {
            continue;
        }
        let centroid = Point::new(points.iter().map(|p| p.x).sum::<f32>() / 3.0, points.iter().map(|p| p.y).sum::<f32>() / 3.0);
        let samples = [points[0], points[1], points[2], points[0].lerp(points[1], 0.5), points[1].lerp(points[2], 0.5), points[2].lerp(points[0], 0.5), centroid];
        if samples.iter().all(|&p| contains(lot, p)) {
            candidates.push((angle, points));
        }
    }
    candidates.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, points)| points)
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
    let mut out = Vec::new();
    for lot in subdivide(usable, target, rng) {
        if !rng.chance(c.occupancy) {
            continue;
        }
        let cover = rng.range(c.cover.0, c.cover.1);
        let footprint = if rng.chance(0.12) {
            triangular_footprint(&lot, cover)
                .map(crate::world::Footprint::Triangle)
                .or_else(|| rectangular_footprint(&lot, cover).map(crate::world::Footprint::Rectangle))
        } else if rng.chance(0.35) {
            irregular_footprint(&lot, cover, rng)
                .map(crate::world::Footprint::Quadrilateral)
                .or_else(|| rectangular_footprint(&lot, cover).map(crate::world::Footprint::Rectangle))
        } else {
            rectangular_footprint(&lot, cover).map(crate::world::Footprint::Rectangle)
        };
        let Some(footprint) = footprint else { continue };
        if !obstacles.has_street_frontage(footprint) || obstacles.blocks_footprint(footprint) {
            continue;
        }
        let (lo, hi) = c.floors;
        let u = rng.unit();
        let floors = lo + ((f32::from(hi - lo) + 0.999) * u * u) as u8;
        let usage = rng.pick_weighted(c.uses);
        let capacity = (footprint.area() * f32::from(floors) * 0.8 / usage.area_per_person()) as u32;
        let capacity = capacity.max(1);
        let age = c.age_years;
        out.push(Building {
            id: issue(),
            ward: (block.ward_of)(footprint.center()),
            footprint,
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
        let f = rectangular_footprint(&lot, 0.8).unwrap();
        assert!(f.corners().iter().all(|&c| contains(&lot, c)));
        assert!(f.area() < 600.0 * 0.85 && f.area() > 600.0 * 0.4, "{}", f.area());
        let small = rectangular_footprint(&rect_poly(4.0, 4.0), 0.1).expect("compact 4 x 4 m buildings are supported");
        assert!(small.area() >= MIN_FOOTPRINT_M2);
        assert!(small.corners().iter().all(|&c| contains(&rect_poly(4.0, 4.0), c)));
        assert!(rectangular_footprint(&rect_poly(2.0, 3.0), 1.0).is_none(), "a lot below 8 m² cannot hold a building");
    }

    #[test]
    fn a_four_by_four_metre_lot_can_hold_an_eight_square_metre_building() {
        let mut style = super::super::zoning::character(DistrictKind::Housing).style();
        style.occupancy = 1.0;
        style.cover = (0.1, 0.2);
        style.park_chance = 0.0;
        let ward_of = |_: Point| Id(9);
        let block = Block { style: &style, ward_of: &ward_of };
        let made = buildings(&block, rect_poly(4.0, 4.0), &Obstacles::new(&World::default()), &mut Rng::new(1), || Id(1));
        assert_eq!(made.len(), 1);
        assert!(made[0].footprint.area() >= MIN_FOOTPRINT_M2);
        assert!(made[0].capacity > 0);
    }

    #[test]
    fn an_odd_shaped_lot_still_gets_a_footprint_inside_it() {
        let wedge = vec![Point::new(0.0, 0.0), Point::new(40.0, 0.0), Point::new(10.0, 20.0)];
        if let Some(f) = rectangular_footprint(&wedge, 0.9) {
            assert!(f.corners().iter().all(|&c| contains(&wedge, c)));
        }
    }

    #[test]
    fn irregular_building_corners_are_inside_the_lot_and_not_all_right_angles() {
        let lot = rect_poly(30.0, 20.0);
        let points = irregular_footprint(&lot, 0.9, &mut Rng::new(73)).expect("large lot supports a skewed building");
        let footprint = crate::world::Footprint::Quadrilateral(points);
        assert!(footprint.area() >= MIN_FOOTPRINT_M2);
        assert!(points.iter().all(|&point| contains(&lot, point)));
        let has_non_right_angle = (0..4).any(|i| {
            let a = points[(i + 3) % 4];
            let b = points[i];
            let c = points[(i + 1) % 4];
            let u = (a.x - b.x, a.y - b.y);
            let v = (c.x - b.x, c.y - b.y);
            (u.0 * v.0 + u.1 * v.1).abs() > 0.01 * a.distance(b) * c.distance(b)
        });
        assert!(has_non_right_angle, "the footprint should not be a perfect rectangle");
    }

    #[test]
    fn acute_triangular_lots_can_hold_eight_square_metre_buildings() {
        let wedge = vec![Point::new(0.0, 0.0), Point::new(30.0, 0.0), Point::new(4.0, 20.0)];
        let triangle = triangular_footprint(&wedge, 0.9).expect("an acute corner can be built on");
        let area = crate::world::Footprint::Triangle(triangle).area();
        assert!(area >= MIN_FOOTPRINT_M2, "triangle area {area}");
        assert!(triangle.iter().all(|&p| contains(&wedge, p)));
    }

    #[test]
    fn a_building_needs_a_full_side_facing_a_nearby_street() {
        let mut world = World::default();
        world.roads.push(Road {
            id: Id(1),
            name: "Frontage".into(),
            class: crate::world::RoadClass::Street,
            lanes: 2,
            width_m: 8.0,
            speed_limit_kmh: 30,
            one_way: false,
            surface: crate::world::Surface::Asphalt,
            sidewalks: true,
            bike_lanes: false,
            parking: false,
            condition: 1.0,
            path: vec![Point::new(0.0, -2.0), Point::new(100.0, -2.0)],
        });
        let obstacles = Obstacles::new(&world);
        let front = rectangular_footprint(&rect_poly(40.0, 20.0), 0.8).unwrap();
        let back = rectangular_footprint(&Bounds::new(0.0, 100.0, 40.0, 20.0).to_polygon().points, 0.8).unwrap();
        assert!(obstacles.has_street_frontage(crate::world::Footprint::Rectangle(front)));
        assert!(!obstacles.has_street_frontage(crate::world::Footprint::Rectangle(back)));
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
            assert!(made.iter().skip(i + 1).all(|b| !a.footprint.overlaps(b.footprint)));
        }
    }

    #[test]
    fn buildings_can_fill_the_middle_of_a_huge_block() {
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
        assert!(made.iter().any(|b| {
            let p = b.footprint.center();
            p.x.min(600.0 - p.x).min(p.y.min(600.0 - p.y)) > 100.0
        }), "interior lots are built too");
    }
}
