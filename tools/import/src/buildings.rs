//! Buildings. A footprint with three or four corners is used as it is; any other becomes its
//! smallest enclosing rectangle. Which attributes are read and which are guessed:
//! `docs/ATTRIBUTES.md`.

use crate::areas::WardIndex;
use crate::context::Context;
use crate::evidence::Evidence;
use crate::extract::{Tags, Way};
use crate::geometry::Geometry;
use light::geom::{Point, Polygon, Rect};
use light::world::{Building, Footprint, Id, Usage, FLOOR_HEIGHT_M};
use std::collections::HashMap;

/// Smaller footprints (sheds, kiosks) are left out.
const MIN_AREA_M2: f32 = 20.0;
const MIN_SIDE_M: f32 = 2.5;
const NOW_YEAR: i32 = 2026;
const DEFAULT_AGE_YEARS: u16 = 30;
/// Share of the gross floor area that people can use.
const USABLE_SHARE: f32 = 0.8;
const MAX_FLOORS: f32 = 100.0;
/// A footprint that fills less than this share of its rectangle is drawn smaller.
const MIN_FILL: f32 = 0.75;
/// What OSM does not tell about a building: kept up well enough, neither shabby nor posh.
const DEFAULT_CONDITION: f32 = 0.8;

/// A footprint as a rectangle: the smallest rotated rectangle around all points.
pub fn min_rect(points: &[Point]) -> Option<Rect> {
    let hull = convex_hull(points);
    if hull.len() < 3 {
        return None;
    }
    let mut best: Option<(f32, Rect)> = None;
    for (a, b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
        let angle = (b.y - a.y).atan2(b.x - a.x);
        let (sin, cos) = angle.sin_cos();
        // Coordinates along the edge (u) and across it (v).
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &hull {
            let (u, v) = (p.x * cos + p.y * sin, -p.x * sin + p.y * cos);
            (u0, u1, v0, v1) = (u0.min(u), u1.max(u), v0.min(v), v1.max(v));
        }
        let (length, depth) = (u1 - u0, v1 - v0);
        let (cu, cv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let center = Point::new(cu * cos - cv * sin, cu * sin + cv * cos);
        let rect = if length >= depth {
            Rect { center, length, depth, angle }
        } else {
            Rect { center, length: depth, depth: length, angle: angle + std::f32::consts::FRAC_PI_2 }
        };
        if best.as_ref().is_none_or(|(area, _)| length * depth < *area) {
            best = Some((length * depth, rect));
        }
    }
    best.map(|(_, rect)| rect)
}

/// Andrew's monotone chain.
fn convex_hull(points: &[Point]) -> Vec<Point> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    sorted.dedup();
    if sorted.len() < 3 {
        return sorted;
    }
    let cross = |o: Point, a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut hull: Vec<Point> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let ordered: Vec<Point> = if pass == 0 { sorted.clone() } else { sorted.iter().rev().copied().collect() };
        for p in ordered {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// A rectangle that does not stick out far: an irregular footprint (an L, a curve) fills only part
/// of its enclosing rectangle, so the rectangle shrinks around its centre to the footprint's area.
fn fitted(rect: Rect, footprint_m2: f32) -> Rect {
    let fill = footprint_m2 / rect.area();
    if fill >= MIN_FILL { rect } else { Rect { length: rect.length * fill.sqrt(), depth: rect.depth * fill.sqrt(), ..rect } }
}

/// Whether the corners, in order, always turn the same way.
fn is_convex(points: &[Point]) -> bool {
    let n = points.len();
    let turns: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b, c) = (points[i], points[(i + 1) % n], points[(i + 2) % n]);
            (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x)
        })
        .collect();
    turns.iter().all(|&t| t > 0.0) || turns.iter().all(|&t| t < 0.0)
}

/// The shape on the ground for an outline: the triangle or the convex quadrilateral itself, else
/// the enclosing rectangle (shrunk if the footprint fills little of it).
fn footprint_of(outline: &[Point], area_m2: f32) -> Option<Footprint> {
    let mut corners = outline.to_vec();
    corners.dedup();
    if corners.len() > 1 && corners.first() == corners.last() {
        corners.pop();
    }
    match corners[..] {
        [a, b, c] => Some(Footprint::Triangle([a, b, c])),
        [a, b, c, d] if is_convex(&corners) => Some(Footprint::Quadrilateral([a, b, c, d])),
        _ => min_rect(&corners).map(|rect| Footprint::Rectangle(fitted(rect, area_m2))),
    }
}

/// The shortest side of a footprint: very thin ones are not buildings.
fn shortest_side(footprint: Footprint) -> f32 {
    match footprint {
        Footprint::Rectangle(rect) => rect.depth.min(rect.length),
        other => {
            let points = other.points();
            (0..points.len()).map(|i| points[i].distance(points[(i + 1) % points.len()])).fold(f32::MAX, f32::min)
        }
    }
}

fn floors(tags: &Tags, footprint_m2: f32) -> u8 {
    let number = |key: &str| tags.get(key).and_then(|v| v.trim_end_matches(" m").parse::<f32>().ok()).filter(|v| *v > 0.0);
    let floors = number("building:levels")
        .or_else(|| number("height").map(|h| (h / FLOOR_HEIGHT_M).round()))
        // Unmapped: big buildings in a city centre are tall.
        .unwrap_or(if footprint_m2 >= 2000.0 { 6.0 } else if footprint_m2 >= 600.0 { 4.0 } else { 2.0 });
    floors.clamp(1.0, MAX_FLOORS) as u8
}

/// Where the use of a building came from, best evidence first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The tags of the building itself.
    Tag,
    /// A shop or institution inside its footprint.
    Point,
    /// The land-use area it lies in.
    LandUse,
    /// Nothing mapped: by the height.
    Height,
}

/// The use that the tags of the building say, if they say one.
fn usage_from_tags(tags: &Tags) -> Option<Usage> {
    match tags.get("building").unwrap_or("yes") {
        "apartments" | "residential" | "house" | "detached" | "semidetached_house" | "terrace" | "dormitory" | "bungalow" => Some(Usage::Housing),
        "commercial" | "retail" | "supermarket" | "kiosk" | "hotel" => Some(Usage::Commerce),
        "office" => Some(Usage::Office),
        "industrial" | "warehouse" | "factory" | "manufacture" => Some(Usage::Industry),
        "school" | "university" | "college" | "kindergarten" => Some(Usage::Education),
        "hospital" | "clinic" => Some(Usage::Health),
        "government" | "civic" | "public" | "fire_station" | "police" | "train_station" | "transportation" => Some(Usage::Civic),
        "museum" | "theatre" | "temple" | "shrine" | "church" | "cathedral" | "stadium" | "religious" => Some(Usage::Culture),
        _ => match (tags.get("amenity"), tags.get("shop"), tags.get("office")) {
            (Some("hospital" | "clinic"), ..) => Some(Usage::Health),
            (Some("school" | "university" | "college"), ..) => Some(Usage::Education),
            (_, Some(_), _) => Some(Usage::Commerce),
            (.., Some(_)) => Some(Usage::Office),
            _ => None,
        },
    }
}

/// Nothing mapped: tall buildings are offices, mid-rise ones shops, low ones homes.
fn usage_by_height(floors: u8) -> Usage {
    if floors >= 8 {
        Usage::Office
    } else if floors >= 4 {
        Usage::Commerce
    } else {
        Usage::Housing
    }
}

/// The use of a building and where it came from: its tags, then what is inside it, then the land
/// use around it, then its height.
fn usage(tags: &Tags, floors: u8, footprint: &Polygon, evidence: &Evidence) -> (Usage, Source) {
    if let Some(u) = usage_from_tags(tags) {
        return (u, Source::Tag);
    }
    if let Some(u) = evidence.by_points(footprint) {
        return (u, Source::Point);
    }
    let middle = footprint.centroid();
    if let Some(u) = evidence.by_land_use(middle) {
        return (u, Source::LandUse);
    }
    (usage_by_height(floors), Source::Height)
}

/// How well off a place is, which OSM does not tell: a guess by use and height. Offices and
/// institutions are posh, tall ones more, low industry is plain.
fn quality_of(usage: Usage, floors: u8) -> f32 {
    let base = match usage {
        Usage::Office => 0.65,
        Usage::Civic | Usage::Culture => 0.6,
        Usage::Commerce | Usage::Education | Usage::Health => 0.55,
        Usage::Housing => 0.5,
        Usage::Industry => 0.3,
    };
    (base + f32::from(floors.min(30)) * 0.004).clamp(0.0, 1.0)
}

fn age_years(tags: &Tags) -> u16 {
    tags.get("start_date")
        .and_then(|d| d.get(..4))
        .and_then(|y| y.parse::<i32>().ok())
        .map_or(DEFAULT_AGE_YEARS, |year| (NOW_YEAR - year).clamp(0, 500) as u16)
}

/// Builds the building of one way (without an id), if it is one worth having. `ward_of` says
/// which ward a point lies in.
pub fn building(way: &Way, geometry: &Geometry, evidence: &Evidence, ward_of: impl Fn(Point) -> Option<Id>) -> Option<(Building, Source)> {
    if !Geometry::is_closed(way) || way.tags.get("building").is_none_or(|b| b == "no") {
        return None;
    }
    let outline = geometry.outline(way);
    let area = Polygon::new(outline.clone()).area();
    let footprint = footprint_of(&outline, area)?;
    let center = footprint.center();
    if !geometry.area.bounds().contains(center) || area < MIN_AREA_M2 || shortest_side(footprint) < MIN_SIDE_M {
        return None;
    }
    let floors = floors(&way.tags, area);
    let (usage, source) = usage(&way.tags, floors, &Polygon::new(outline), evidence);
    let capacity = (footprint.area() * f32::from(floors) * USABLE_SHARE / usage.area_per_person()) as u32;
    Some((Building {
        id: Id(0),
        ward: ward_of(center)?,
        footprint,
        floors,
        usage,
        capacity,
        age_years: age_years(&way.tags),
        condition: DEFAULT_CONDITION,
        quality: quality_of(usage, floors),
    }, source))
}

/// Adds every building near the map to the world; the wards must be there already. Returns how
/// many buildings got their use from which kind of evidence.
pub fn add(ctx: &mut Context) -> HashMap<Source, usize> {
    let evidence = Evidence::collect(ctx);
    let mut sources: HashMap<Source, usize> = HashMap::new();
    let mut ways: Vec<(&i64, &Way)> = ctx.data().ways.iter().filter(|(_, w)| w.tags.get("building").is_some()).collect();
    ways.sort_by_key(|(id, _)| **id);
    let wards = WardIndex::new(&ctx.world);
    for (_, way) in ways {
        if let Some((mut b, source)) = building(way, &ctx.geometry, &evidence, |p| wards.find(p)) {
            b.id = ctx.ids.issue();
            ctx.world.buildings.push(b);
            *sources.entry(source).or_default() += 1;
        }
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn an_axis_aligned_box_is_its_own_rectangle() {
        let r = min_rect(&[p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)]).unwrap();
        assert!((r.length - 20.0).abs() < 1e-3 && (r.depth - 10.0).abs() < 1e-3);
        assert!(r.center.distance(p(10.0, 5.0)) < 1e-3);
    }

    #[test]
    fn a_tilted_box_keeps_its_size_and_the_rectangle_covers_every_corner() {
        let outline = Rect { center: p(50.0, 40.0), length: 30.0, depth: 12.0, angle: 0.6 }.corners();
        let r = min_rect(&outline).unwrap();
        assert!((r.length - 30.0).abs() < 0.01 && (r.depth - 12.0).abs() < 0.01, "{r:?}");
        assert!(r.center.distance(p(50.0, 40.0)) < 0.01);
        assert!(r.length >= r.depth);
    }

    #[test]
    fn fewer_than_three_corners_are_no_building() {
        assert!(min_rect(&[p(0.0, 0.0), p(1.0, 1.0)]).is_none());
        assert!(min_rect(&[p(0.0, 0.0), p(1.0, 1.0), p(2.0, 2.0)]).is_none());
    }

    #[test]
    fn a_rectangle_around_a_thin_footprint_shrinks_to_its_area() {
        let rect = Rect { center: p(0.0, 0.0), length: 40.0, depth: 10.0, angle: 0.3 };
        assert_eq!(fitted(rect, 380.0), rect);
        let small = fitted(rect, 200.0);
        assert!((small.area() - 200.0).abs() < 1e-2);
        assert_eq!((small.center, small.angle), (rect.center, rect.angle));
    }

    #[test]
    fn a_triangle_and_a_convex_quadrilateral_are_kept_as_they_are() {
        let triangle = [p(0.0, 0.0), p(20.0, 0.0), p(5.0, 15.0)];
        assert_eq!(footprint_of(&triangle, 150.0), Some(Footprint::Triangle(triangle)));
        let quad = [p(0.0, 0.0), p(20.0, 2.0), p(22.0, 14.0), p(-1.0, 12.0)];
        assert_eq!(footprint_of(&quad, 270.0), Some(Footprint::Quadrilateral(quad)));
        // The closing point that OSM repeats does not count as a corner.
        let closed = [quad[0], quad[1], quad[2], quad[3], quad[0]];
        assert_eq!(footprint_of(&closed, 270.0), Some(Footprint::Quadrilateral(quad)));
    }

    #[test]
    fn a_concave_four_cornered_footprint_and_any_longer_one_become_a_rectangle() {
        let dart = [p(0.0, 0.0), p(20.0, 0.0), p(5.0, 5.0), p(0.0, 20.0)];
        assert!(matches!(footprint_of(&dart, 150.0), Some(Footprint::Rectangle(_))));
        let l_shape = [p(0.0, 0.0), p(20.0, 0.0), p(20.0, 5.0), p(5.0, 5.0), p(5.0, 20.0), p(0.0, 20.0)];
        assert!(matches!(footprint_of(&l_shape, 175.0), Some(Footprint::Rectangle(_))));
    }

    #[test]
    fn the_shortest_side_tells_a_thin_footprint() {
        assert!((shortest_side(Footprint::Rectangle(Rect { center: p(0.0, 0.0), length: 30.0, depth: 2.0, angle: 0.0 })) - 2.0).abs() < 1e-4);
        assert!((shortest_side(Footprint::Triangle([p(0.0, 0.0), p(10.0, 0.0), p(0.0, 10.0)])) - 10.0).abs() < 1e-4);
    }

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        Tags::from_pairs(pairs)
    }

    #[test]
    fn floors_come_from_levels_then_height_then_size() {
        assert_eq!(floors(&tags(&[("building:levels", "12")]), 50.0), 12);
        assert_eq!(floors(&tags(&[("height", "32 m")]), 50.0), 10);
        assert_eq!(floors(&tags(&[]), 50.0), 2);
        assert_eq!(floors(&tags(&[]), 700.0), 4);
        assert_eq!(floors(&tags(&[]), 5000.0), 6);
        assert_eq!(floors(&tags(&[("building:levels", "500")]), 50.0), 100);
    }

    fn square() -> Polygon {
        Polygon::new(vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)])
    }

    #[test]
    fn usage_follows_the_tags_first() {
        let none = Evidence::for_test(vec![], vec![]);
        assert_eq!(usage(&tags(&[("building", "apartments")]), 1, &square(), &none), (Usage::Housing, Source::Tag));
        assert_eq!(usage(&tags(&[("building", "yes"), ("shop", "mall")]), 2, &square(), &none), (Usage::Commerce, Source::Tag));
        assert_eq!(usage(&tags(&[("building", "yes"), ("amenity", "hospital")]), 2, &square(), &none), (Usage::Health, Source::Tag));
    }

    #[test]
    fn without_tags_a_point_inside_decides_then_the_land_use_then_the_height() {
        let t = tags(&[("building", "yes")]);
        let both = Evidence::for_test(vec![(p(5.0, 5.0), Usage::Health)], vec![(Usage::Industry, vec![p(-50.0, -50.0), p(50.0, -50.0), p(50.0, 50.0), p(-50.0, 50.0)])]);
        assert_eq!(usage(&t, 2, &square(), &both), (Usage::Health, Source::Point), "a clinic inside beats the land use");
        let land = Evidence::for_test(vec![(p(500.0, 500.0), Usage::Health)], vec![(Usage::Industry, vec![p(-50.0, -50.0), p(50.0, -50.0), p(50.0, 50.0), p(-50.0, 50.0)])]);
        assert_eq!(usage(&t, 12, &square(), &land), (Usage::Industry, Source::LandUse), "the land use beats the height");
        let none = Evidence::for_test(vec![], vec![]);
        assert_eq!(usage(&t, 12, &square(), &none), (Usage::Office, Source::Height));
        assert_eq!(usage(&t, 5, &square(), &none), (Usage::Commerce, Source::Height));
        assert_eq!(usage(&t, 2, &square(), &none), (Usage::Housing, Source::Height));
    }

    #[test]
    fn quality_is_a_guess_by_use_and_height_inside_zero_to_one() {
        assert!(quality_of(Usage::Office, 20) > quality_of(Usage::Housing, 3));
        assert!(quality_of(Usage::Housing, 3) > quality_of(Usage::Industry, 3));
        assert!(quality_of(Usage::Office, 20) > quality_of(Usage::Office, 2), "taller is posher");
        for usage in [Usage::Housing, Usage::Health, Usage::Office, Usage::Education, Usage::Commerce, Usage::Industry, Usage::Culture, Usage::Civic] {
            for floors in [1, 10, 100] {
                assert!((0.0..=1.0).contains(&quality_of(usage, floors)));
            }
        }
    }

    #[test]
    fn age_comes_from_the_start_date() {
        assert_eq!(age_years(&tags(&[("start_date", "1996-05")])), 30);
        assert_eq!(age_years(&tags(&[("start_date", "2020")])), 6);
        assert_eq!(age_years(&tags(&[])), DEFAULT_AGE_YEARS);
    }
}
