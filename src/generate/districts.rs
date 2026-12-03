//! The name hierarchy of the city: the outline of the city, districts that tile it, and wards that
//! tile every district. Districts and wards are the cells of a Voronoi diagram around random
//! seed points, so they fit together without gaps.

use super::shapes::{clip_half_plane, contains, nearest_on_path};
use super::site::Site;
use crate::geom::{Bounds, Point, Polygon};
use crate::rng::Rng;
use crate::world::DistrictKind;
use std::f32::consts::TAU;

/// The outline of the city is found along this many rays from its centre.
const OUTLINE_RAYS: usize = 72;
const OUTLINE_STEP_M: f32 = 15.0;
/// District seeds keep this far from each other, in city radii, and there are this many of them.
const DISTRICT_SPACING: f32 = 0.34;
const DISTRICTS: std::ops::RangeInclusive<usize> = 9..=13;
/// A ward covers about this much area.
const WARD_AREA_M2: f32 = 120_000.0;
const SEED_TRIES: usize = 4000;
/// The share of the districts (not counting the centre) that is inner city, and the share at the rim.
const INNER_SHARE: f32 = 0.3;
const RIM_SHARE: f32 = 0.3;
/// Industry lies near the rail: districts closer than this to it.
const INDUSTRY_RAIL_DISTANCE_M: f32 = 320.0;

pub struct District {
    pub kind: DistrictKind,
    pub outline: Vec<Point>,
    pub wards: Vec<Vec<Point>>,
}

pub struct Plan {
    pub outline: Vec<Point>,
    pub districts: Vec<District>,
}

/// The outline of the region `inside` around the centre, found by walking out along rays.
pub fn city_outline(center: Point, inside: &dyn Fn(Point) -> bool, max_radius: f32) -> Vec<Point> {
    (0..OUTLINE_RAYS)
        .map(|i| {
            let angle = TAU * i as f32 / OUTLINE_RAYS as f32;
            let at = |r: f32| Point::new(center.x + r * angle.cos(), center.y + r * angle.sin());
            let mut r = 0.0;
            while r < max_radius && inside(at(r + OUTLINE_STEP_M)) {
                r += OUTLINE_STEP_M;
            }
            at(r)
        })
        .collect()
}

pub fn plan(rng: &mut Rng, site: &Site, outline: Vec<Point>, rail: &[Point]) -> Plan {
    let seeds = scatter(rng, &outline, site.center, site.radius_m);
    let cells = voronoi(&outline, &seeds);
    let kinds = assign_kinds(rng, &seeds, site, rail);
    let districts = cells
        .into_iter()
        .zip(kinds)
        .filter(|(cell, _)| cell.len() >= 3)
        .map(|(outline, kind)| {
            let area = Polygon::new(outline.clone()).area();
            let count = ((area / WARD_AREA_M2).round() as usize).max(2);
            let ward_seeds = scatter_in(rng, &outline, count, 0.0);
            let wards = voronoi(&outline, &ward_seeds).into_iter().filter(|c| c.len() >= 3).collect();
            District { kind, outline, wards }
        })
        .collect();
    Plan { outline, districts }
}

/// District seeds: the centre first, then random points inside the city, spread out.
fn scatter(rng: &mut Rng, outline: &[Point], center: Point, radius: f32) -> Vec<Point> {
    let wanted = *DISTRICTS.start() + rng.below(DISTRICTS.end() - DISTRICTS.start() + 1);
    let mut seeds = vec![center];
    let spacing = radius * DISTRICT_SPACING;
    seeds.extend(scatter_in(rng, outline, wanted - 1, spacing).into_iter().filter(|p| p.distance(center) >= spacing));
    seeds
}

/// Up to `count` random points inside `outline`, at least `spacing` apart.
fn scatter_in(rng: &mut Rng, outline: &[Point], count: usize, spacing: f32) -> Vec<Point> {
    let bounds = Bounds::enclosing(outline);
    let mut points: Vec<Point> = Vec::new();
    for _ in 0..SEED_TRIES {
        if points.len() >= count {
            break;
        }
        let p = Point::new(rng.range(bounds.min.x, bounds.max.x), rng.range(bounds.min.y, bounds.max.y));
        if contains(outline, p) && points.iter().all(|q| q.distance(p) >= spacing) {
            points.push(p);
        }
    }
    if points.is_empty() {
        points.push(Polygon::new(outline.to_vec()).centroid());
    }
    points
}

/// The outline cut into `count` cells: the Voronoi cells of random points that keep `spacing`
/// apart (fewer cells if they do not fit).
pub(crate) fn tile(rng: &mut Rng, outline: &[Point], count: usize, spacing: f32) -> Vec<Vec<Point>> {
    let seeds = scatter_in(rng, outline, count, spacing);
    voronoi(outline, &seeds).into_iter().filter(|c| c.len() >= 3).collect()
}

/// The Voronoi cell of every seed, cut to `outline`.
pub fn voronoi(outline: &[Point], seeds: &[Point]) -> Vec<Vec<Point>> {
    seeds
        .iter()
        .enumerate()
        .map(|(i, &seed)| {
            let mut cell = outline.to_vec();
            for (j, &other) in seeds.iter().enumerate() {
                if i == j || cell.len() < 3 {
                    continue;
                }
                // The side of the line halfway between the two seeds that `seed` is on.
                let (dx, dy) = (seed.x - other.x, seed.y - other.y);
                let len = dx.hypot(dy).max(1e-3);
                cell = clip_half_plane(&cell, seed.lerp(other, 0.5), (dx / len, dy / len));
            }
            cell
        })
        .collect()
}

/// What every district is for, by how far it is from the middle: the middle is the centre, around
/// it shops, one government quarter and one old town, then housing with industry by the rail, and
/// suburbs at the rim.
fn assign_kinds(rng: &mut Rng, seeds: &[Point], site: &Site, rail: &[Point]) -> Vec<DistrictKind> {
    let mut by_distance: Vec<usize> = (1..seeds.len()).collect();
    by_distance.sort_by(|&a, &b| seeds[a].distance(site.center).total_cmp(&seeds[b].distance(site.center)));
    let others = by_distance.len();
    let inner = ((others as f32 * INNER_SHARE).round() as usize).max(1);
    let rim = ((others as f32 * RIM_SHARE).round() as usize).max(1);

    let mut kinds = vec![DistrictKind::Housing; seeds.len()];
    kinds[0] = DistrictKind::Centre;
    for (rank, &i) in by_distance.iter().enumerate() {
        kinds[i] = if rank < inner {
            DistrictKind::Commerce
        } else if rank >= others.saturating_sub(rim) {
            DistrictKind::Suburb
        } else if nearest_on_path(rail, seeds[i]).is_some_and(|(_, d)| d < INDUSTRY_RAIL_DISTANCE_M) {
            DistrictKind::Industry
        } else {
            DistrictKind::Housing
        };
    }
    // One government quarter and one old town among the inner districts (if there is room).
    for special in [DistrictKind::Government, DistrictKind::OldTown] {
        let candidates: Vec<usize> = by_distance.iter().copied().filter(|&i| kinds[i] == DistrictKind::Commerce).collect();
        if candidates.len() > 1 {
            kinds[candidates[rng.below(candidates.len())]] = special;
        }
    }
    kinds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Polygon;

    fn square() -> Vec<Point> {
        Bounds::new(0.0, 0.0, 1000.0, 1000.0).to_polygon().points
    }

    fn area(points: &[Point]) -> f32 {
        Polygon::new(points.to_vec()).area()
    }

    #[test]
    fn the_cells_of_a_voronoi_diagram_tile_the_outline() {
        let seeds = [Point::new(200.0, 300.0), Point::new(700.0, 200.0), Point::new(500.0, 800.0), Point::new(900.0, 900.0)];
        let cells = voronoi(&square(), &seeds);
        let total: f32 = cells.iter().map(|c| area(c)).sum();
        assert!((total - 1_000_000.0).abs() < 100.0, "{total}");
        for (cell, seed) in cells.iter().zip(seeds) {
            assert!(contains(cell, seed), "a cell contains its own seed");
        }
    }

    #[test]
    fn a_point_belongs_to_the_cell_of_the_nearest_seed() {
        let seeds = [Point::new(100.0, 100.0), Point::new(900.0, 900.0)];
        let cells = voronoi(&square(), &seeds);
        assert!(contains(&cells[0], Point::new(300.0, 300.0)) && !contains(&cells[1], Point::new(300.0, 300.0)));
        assert!(contains(&cells[1], Point::new(700.0, 600.0)));
    }

    #[test]
    fn the_outline_follows_the_region() {
        let inside = |p: Point| p.distance(Point::new(0.0, 0.0)) < 300.0 && p.x < 100.0;
        let outline = city_outline(Point::new(0.0, 0.0), &inside, 2000.0);
        assert_eq!(outline.len(), OUTLINE_RAYS);
        assert!(outline.iter().all(|p| p.x <= 100.0 + OUTLINE_STEP_M && p.distance(Point::new(0.0, 0.0)) <= 300.0 + OUTLINE_STEP_M));
        assert!(outline.iter().any(|p| p.x < -250.0));
    }

    fn plan_for(seed: u64) -> (Plan, Site) {
        let mut rng = Rng::new(seed);
        let site = Site::new(&mut rng);
        let outline = city_outline(site.center, &|p| p.distance(site.center) < site.radius_m, site.radius_m * 2.0);
        let rail = vec![Point::new(0.0, site.center.y + 100.0), Point::new(4000.0, site.center.y + 100.0)];
        (plan(&mut rng, &site, outline, &rail), site)
    }

    #[test]
    fn districts_tile_the_city_and_wards_tile_their_district() {
        for seed in 0..8 {
            let (plan, _) = plan_for(seed);
            let city = area(&plan.outline);
            let districts: f32 = plan.districts.iter().map(|d| area(&d.outline)).sum();
            assert!((districts - city).abs() < city * 0.001, "seed {seed}: {districts} of {city}");
            for d in &plan.districts {
                let wards: f32 = d.wards.iter().map(|w| area(w)).sum();
                assert!((wards - area(&d.outline)).abs() < area(&d.outline) * 0.001, "seed {seed}");
                assert!(d.wards.len() >= 2);
            }
        }
    }

    #[test]
    fn the_city_has_one_centre_and_the_kinds_follow_the_distance() {
        for seed in 0..8 {
            let (plan, site) = plan_for(seed);
            assert!(plan.districts.len() >= 5, "seed {seed}");
            let centres: Vec<_> = plan.districts.iter().filter(|d| d.kind == DistrictKind::Centre).collect();
            assert_eq!(centres.len(), 1, "seed {seed}");
            assert!(contains(&centres[0].outline, site.center), "the centre is in the middle");
            let far_suburbs = plan.districts.iter().filter(|d| d.kind == DistrictKind::Suburb).all(|d| Polygon::new(d.outline.clone()).centroid().distance(site.center) > site.radius_m * 0.4);
            assert!(far_suburbs, "seed {seed}");
        }
    }

    #[test]
    fn the_plan_is_deterministic() {
        let a = plan_for(3).0;
        let b = plan_for(3).0;
        assert_eq!(a.districts.len(), b.districts.len());
        assert!(a.districts.iter().zip(&b.districts).all(|(x, y)| x.kind == y.kind && x.outline == y.outline));
    }
}
