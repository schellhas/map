//! The name hierarchy: one city, its districts (the towns) and their wards (the blocks), taken
//! from the administrative boundaries. Which attributes are read and which are guessed:
//! `docs/ATTRIBUTES.md`.
//!
//! The special wards of Tokyo (level 7) reach far beyond the piece, so their outlines are not whole
//! in it; the towns (level 9) are the districts and the blocks (chome, level 10) their wards.

use crate::context::Context;
use crate::extract::Relation;
use light::geom::{Bounds, Point, Polygon};
use light::world::{City, District, DistrictKind, Id, Usage, Ward, World};
use std::collections::HashMap;

const CITY_NAME: &str = "Tokyo";
const TOWN_LEVEL: &str = "9";
const BLOCK_LEVEL: &str = "10";

/// The largest outline of a boundary that lies on the map.
fn outline_of(ctx: &Context, relation: &Relation) -> Option<Polygon> {
    ctx.geometry.areas(relation).into_iter().map(Polygon::new).filter(|p| p.points.len() >= 3).max_by(|a, b| a.area().total_cmp(&b.area()))
}

fn boundaries<'a>(ctx: &Context<'a>, level: &str) -> Vec<(&'a Relation, Polygon)> {
    let mut found: Vec<_> = ctx
        .data()
        .relations
        .iter()
        .filter(|r| r.tags.is("boundary", "administrative") && r.tags.is("admin_level", level))
        .filter_map(|r| outline_of(ctx, r).map(|o| (r, o)))
        .collect();
    found.sort_by(|a, b| a.0.tags.name().cmp(&b.0.tags.name()));
    found
}

pub fn add(ctx: &mut Context) {
    let id = ctx.ids.issue();
    let outline = ctx.area().bounds().to_polygon();
    ctx.world.cities.push(City { id, name: CITY_NAME.to_string(), outline });
    let city = id;

    let towns = boundaries(ctx, TOWN_LEVEL);
    for (relation, outline) in &towns {
        let id = ctx.ids.issue();
        let name = relation.tags.name().unwrap_or("District").to_string();
        // The kind is decided once the buildings are known (see `classify_districts`).
        ctx.world.districts.push(District { id, name, kind: DistrictKind::Housing, city, outline: outline.clone() });
    }
    if ctx.world.districts.is_empty() {
        let id = ctx.ids.issue();
        let outline = ctx.area().bounds().to_polygon();
        ctx.world.districts.push(District { id, name: CITY_NAME.to_string(), kind: DistrictKind::Housing, city, outline });
    }

    let blocks = boundaries(ctx, BLOCK_LEVEL);
    // A town without blocks is one ward itself.
    let whole_towns = ctx.world.districts.clone().into_iter().filter(|d| !blocks.iter().any(|(_, b)| d.outline.contains(b.centroid())));
    let mut wards: Vec<(String, Polygon)> = blocks.iter().map(|(r, o)| (r.tags.name().unwrap_or("Ward").to_string(), o.clone())).collect();
    wards.extend(whole_towns.map(|d| (d.name, d.outline)));
    for (name, outline) in wards {
        let id = ctx.ids.issue();
        let district = district_of(&ctx.world, outline.centroid());
        ctx.world.wards.push(Ward { id, name, district, outline });
    }
}

/// The district a point belongs to: the one that contains it, else the nearest.
fn district_of(world: &World, p: Point) -> Id {
    let containing = world.districts.iter().find(|d| d.outline.contains(p));
    let nearest = || world.districts.iter().min_by(|a, b| a.outline.centroid().distance(p).total_cmp(&b.outline.centroid().distance(p)));
    containing.or_else(nearest).expect("there is at least one district").id
}

/// Finds the ward of a point. The smallest ward that contains it wins; outside all wards the
/// nearest one is taken, so that every building has a ward.
pub struct WardIndex {
    wards: Vec<(Id, Bounds, Polygon, Point)>,
}

impl WardIndex {
    pub fn new(world: &World) -> Self {
        Self { wards: world.wards.iter().map(|w| (w.id, Bounds::enclosing(&w.outline.points), w.outline.clone(), w.outline.centroid())).collect() }
    }

    pub fn find(&self, p: Point) -> Option<Id> {
        let inside = self.wards.iter().filter(|(_, bounds, outline, _)| bounds.contains(p) && outline.contains(p)).min_by(|a, b| a.2.area().total_cmp(&b.2.area()));
        inside.or_else(|| self.wards.iter().min_by(|a, b| a.3.distance(p).total_cmp(&b.3.distance(p)))).map(|w| w.0)
    }
}

/// Decides what every district is for from the buildings in it, measured in floor area.
pub fn classify_districts(world: &mut World) {
    let district_of_ward: HashMap<Id, Id> = world.wards.iter().map(|w| (w.id, w.district)).collect();
    let mut floor_area: HashMap<Id, HashMap<Usage, f32>> = HashMap::new();
    for b in &world.buildings {
        if let Some(&district) = district_of_ward.get(&b.ward) {
            *floor_area.entry(district).or_default().entry(b.usage).or_default() += b.footprint.area() * f32::from(b.floors);
        }
    }
    for district in &mut world.districts {
        if let Some(areas) = floor_area.get(&district.id) {
            district.kind = kind_from(areas);
        }
    }
}

fn kind_from(areas: &HashMap<Usage, f32>) -> DistrictKind {
    let total: f32 = areas.values().sum();
    let share = |usages: &[Usage]| usages.iter().map(|u| areas.get(u).copied().unwrap_or(0.0)).sum::<f32>() / total.max(1.0);
    if share(&[Usage::Office]) >= 0.4 {
        DistrictKind::Centre
    } else if share(&[Usage::Office, Usage::Commerce]) >= 0.5 {
        DistrictKind::Commerce
    } else if share(&[Usage::Industry]) >= 0.25 {
        DistrictKind::Industry
    } else if share(&[Usage::Civic, Usage::Culture, Usage::Education]) >= 0.2 {
        DistrictKind::Government
    } else {
        DistrictKind::Housing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let square = |x: f32| Bounds::new(x, 0.0, 10.0, 10.0).to_polygon();
        let mut w = World::default();
        w.districts.push(District { id: Id(1), name: "D".into(), kind: DistrictKind::Housing, city: Id(0), outline: Bounds::new(0.0, 0.0, 100.0, 10.0).to_polygon() });
        w.wards.push(Ward { id: Id(2), name: "Big".into(), district: Id(1), outline: Bounds::new(0.0, 0.0, 30.0, 10.0).to_polygon() });
        w.wards.push(Ward { id: Id(3), name: "Small".into(), district: Id(1), outline: square(0.0) });
        w
    }

    #[test]
    fn the_smallest_ward_around_a_point_wins() {
        let index = WardIndex::new(&world());
        assert_eq!(index.find(Point::new(5.0, 5.0)), Some(Id(3)));
        assert_eq!(index.find(Point::new(20.0, 5.0)), Some(Id(2)));
    }

    #[test]
    fn a_point_outside_every_ward_gets_the_nearest() {
        let index = WardIndex::new(&world());
        assert_eq!(index.find(Point::new(60.0, 5.0)), Some(Id(2)));
    }

    #[test]
    fn districts_are_named_by_what_stands_in_them() {
        let areas = |pairs: &[(Usage, f32)]| pairs.iter().copied().collect::<HashMap<_, _>>();
        assert_eq!(kind_from(&areas(&[(Usage::Office, 60.0), (Usage::Housing, 40.0)])), DistrictKind::Centre);
        assert_eq!(kind_from(&areas(&[(Usage::Office, 20.0), (Usage::Commerce, 40.0), (Usage::Housing, 40.0)])), DistrictKind::Commerce);
        assert_eq!(kind_from(&areas(&[(Usage::Industry, 30.0), (Usage::Housing, 70.0)])), DistrictKind::Industry);
        assert_eq!(kind_from(&areas(&[(Usage::Civic, 30.0), (Usage::Housing, 70.0)])), DistrictKind::Government);
        assert_eq!(kind_from(&areas(&[(Usage::Housing, 90.0), (Usage::Commerce, 10.0)])), DistrictKind::Housing);
        assert_eq!(kind_from(&HashMap::new()), DistrictKind::Housing);
    }
}
