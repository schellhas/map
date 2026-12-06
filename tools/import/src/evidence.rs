//! Evidence for what a building is used for, when its own tags do not say: the shops and
//! institutions inside its footprint, and the land-use area it lies in. Rules and their order:
//! `docs/ATTRIBUTES.md`.

use crate::clip::clip_polygon;
use crate::context::Context;
use crate::extract::Tags;
use light::geom::{Bounds, Point, Polygon};
use light::world::Usage;
use std::collections::HashMap;

/// The use that a point of interest (a shop, a school, a clinic ...) says its building has.
pub fn poi_usage(tags: &Tags) -> Option<Usage> {
    if tags.get("office").is_some() {
        return Some(Usage::Office);
    }
    if tags.get("shop").is_some() || tags.get("tourism").is_some_and(|t| matches!(t, "hotel" | "hostel" | "guest_house")) {
        return Some(Usage::Commerce);
    }
    Some(match tags.get("amenity")? {
        "school" | "kindergarten" | "college" | "university" | "language_school" | "library" => Usage::Education,
        "hospital" | "clinic" | "doctors" | "dentist" | "pharmacy" => Usage::Health,
        "townhall" | "police" | "fire_station" | "courthouse" | "post_office" | "public_building" | "embassy" => Usage::Civic,
        "theatre" | "cinema" | "arts_centre" | "place_of_worship" | "community_centre" => Usage::Culture,
        "restaurant" | "cafe" | "bar" | "pub" | "fast_food" | "bank" | "marketplace" => Usage::Commerce,
        _ => return None,
    })
}

/// The use of a land-use or institution area.
pub fn area_usage(tags: &Tags) -> Option<Usage> {
    match tags.get("landuse") {
        Some("residential") => return Some(Usage::Housing),
        Some("commercial" | "retail") => return Some(Usage::Commerce),
        Some("industrial") => return Some(Usage::Industry),
        Some("institutional") => return Some(Usage::Civic),
        _ => {}
    }
    match tags.get("amenity")? {
        "school" | "kindergarten" | "college" | "university" => Some(Usage::Education),
        "hospital" | "clinic" => Some(Usage::Health),
        _ => None,
    }
}

struct UseArea {
    usage: Usage,
    outline: Polygon,
    bounds: Bounds,
    area: f32,
}

/// Where the points of interest are, and the land-use areas.
pub struct Evidence {
    pois: Vec<(Point, Usage)>,
    areas: Vec<UseArea>,
}

impl Evidence {
    pub fn collect(ctx: &Context) -> Self {
        let data = ctx.data();
        let pois = data.pois.iter().filter_map(|p| poi_usage(&p.tags).map(|u| (ctx.area().project(p.node.lat, p.node.lon), u))).collect();
        let mut areas = Vec::new();
        let mut push = |usage: Usage, outline: Vec<Point>| {
            if outline.len() >= 3 {
                let outline = Polygon::new(outline);
                areas.push(UseArea { usage, bounds: Bounds::enclosing(&outline.points), area: outline.area(), outline });
            }
        };
        for way in data.ways.values().filter(|w| crate::geometry::Geometry::is_closed(w)) {
            if let Some(usage) = area_usage(&way.tags) {
                push(usage, clip_polygon(&ctx.geometry.outline(way), ctx.area().bounds()));
            }
        }
        for relation in data.relations.iter().filter(|r| r.tags.is("type", "multipolygon")) {
            if let Some(usage) = area_usage(&relation.tags) {
                for outline in ctx.geometry.areas(relation) {
                    push(usage, outline);
                }
            }
        }
        Self { pois, areas }
    }

    /// The use the points of interest inside the footprint say (the most common one).
    pub fn by_points(&self, footprint: &Polygon) -> Option<Usage> {
        let bounds = Bounds::enclosing(&footprint.points);
        let mut count: HashMap<Usage, usize> = HashMap::new();
        for (at, usage) in &self.pois {
            if bounds.contains(*at) && footprint.contains(*at) {
                *count.entry(*usage).or_default() += 1;
            }
        }
        // Ties go to the use that sorts first, so that the result does not depend on the order.
        count.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(format!("{:?}", b.0).cmp(&format!("{:?}", a.0)))).map(|(u, _)| u)
    }

    /// The use of the smallest land-use area that contains the point.
    pub fn by_land_use(&self, at: Point) -> Option<Usage> {
        self.areas.iter().filter(|a| a.bounds.contains(at) && a.outline.contains(at)).min_by(|a, b| a.area.total_cmp(&b.area)).map(|a| a.usage)
    }

    #[cfg(test)]
    pub fn for_test(pois: Vec<(Point, Usage)>, areas: Vec<(Usage, Vec<Point>)>) -> Self {
        let areas = areas
            .into_iter()
            .map(|(usage, outline)| {
                let outline = Polygon::new(outline);
                UseArea { usage, bounds: Bounds::enclosing(&outline.points), area: outline.area(), outline }
            })
            .collect();
        Self { pois, areas }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        Tags::from_pairs(pairs)
    }

    fn square(x: f32, y: f32, size: f32) -> Vec<Point> {
        vec![Point::new(x, y), Point::new(x + size, y), Point::new(x + size, y + size), Point::new(x, y + size)]
    }

    #[test]
    fn points_of_interest_say_what_a_building_is_for() {
        assert_eq!(poi_usage(&tags(&[("shop", "convenience")])), Some(Usage::Commerce));
        assert_eq!(poi_usage(&tags(&[("amenity", "restaurant")])), Some(Usage::Commerce));
        assert_eq!(poi_usage(&tags(&[("amenity", "clinic")])), Some(Usage::Health));
        assert_eq!(poi_usage(&tags(&[("amenity", "school")])), Some(Usage::Education));
        assert_eq!(poi_usage(&tags(&[("amenity", "police")])), Some(Usage::Civic));
        assert_eq!(poi_usage(&tags(&[("amenity", "theatre")])), Some(Usage::Culture));
        assert_eq!(poi_usage(&tags(&[("office", "company")])), Some(Usage::Office));
        assert_eq!(poi_usage(&tags(&[("tourism", "hotel")])), Some(Usage::Commerce));
        assert_eq!(poi_usage(&tags(&[("amenity", "bench")])), None, "a bench says nothing");
        assert_eq!(poi_usage(&tags(&[("name", "x")])), None);
    }

    #[test]
    fn land_use_areas_have_a_use() {
        assert_eq!(area_usage(&tags(&[("landuse", "residential")])), Some(Usage::Housing));
        assert_eq!(area_usage(&tags(&[("landuse", "retail")])), Some(Usage::Commerce));
        assert_eq!(area_usage(&tags(&[("landuse", "industrial")])), Some(Usage::Industry));
        assert_eq!(area_usage(&tags(&[("amenity", "university")])), Some(Usage::Education));
        assert_eq!(area_usage(&tags(&[("landuse", "grass")])), None);
    }

    #[test]
    fn the_most_common_use_of_the_points_inside_a_footprint_wins() {
        let e = Evidence::for_test(
            vec![(Point::new(5.0, 5.0), Usage::Commerce), (Point::new(6.0, 6.0), Usage::Commerce), (Point::new(7.0, 7.0), Usage::Office), (Point::new(50.0, 50.0), Usage::Health)],
            vec![],
        );
        assert_eq!(e.by_points(&Polygon::new(square(0.0, 0.0, 10.0))), Some(Usage::Commerce));
        assert_eq!(e.by_points(&Polygon::new(square(20.0, 20.0, 10.0))), None, "no point inside");
    }

    #[test]
    fn a_tie_between_uses_is_decided_the_same_way_every_time() {
        let e = Evidence::for_test(vec![(Point::new(1.0, 1.0), Usage::Office), (Point::new(2.0, 2.0), Usage::Commerce)], vec![]);
        let first = e.by_points(&Polygon::new(square(0.0, 0.0, 10.0)));
        for _ in 0..20 {
            assert_eq!(e.by_points(&Polygon::new(square(0.0, 0.0, 10.0))), first);
        }
    }

    #[test]
    fn the_smallest_land_use_area_around_a_point_counts() {
        let e = Evidence::for_test(vec![], vec![(Usage::Housing, square(0.0, 0.0, 100.0)), (Usage::Commerce, square(40.0, 40.0, 20.0))]);
        assert_eq!(e.by_land_use(Point::new(50.0, 50.0)), Some(Usage::Commerce));
        assert_eq!(e.by_land_use(Point::new(10.0, 10.0)), Some(Usage::Housing));
        assert_eq!(e.by_land_use(Point::new(500.0, 500.0)), None);
    }
}
