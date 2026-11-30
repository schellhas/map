//! Turns the world and the view into a draw list. Pure code: no window, no GPU, no colours.
//!
//! The list is in screen pixels and in paint order (first item is painted first). Things outside
//! the screen or smaller than a pixel are left out.

use crate::geom::{Bounds, Point};
use crate::theme::Role;
use crate::view::View;
use crate::world::{Building, Green, Rail, River, Road, World};

/// Lines thinner than this many pixels are not worth drawing at all.
const MIN_VISIBLE_WIDTH_PX: f32 = 0.5;
/// But once drawn, a line is at least this wide.
const MIN_DRAWN_WIDTH_PX: f32 = 1.0;
/// The rails are drawn as one line, this wide in metres (a double track and its bed).
const RAIL_WIDTH_M: f32 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A filled, closed shape.
    Fill { points: Vec<Point>, role: Role },
    /// An open line with round ends.
    Line { points: Vec<Point>, role: Role, width_px: f32 },
}

impl Item {
    pub fn role(&self) -> Role {
        match self {
            Self::Fill { role, .. } | Self::Line { role, .. } => *role,
        }
    }
}

pub type DrawList = Vec<Item>;

/// The paint order: ground first, then nature, water, roads from small to big, rails, buildings.
pub fn draw_world(world: &World, view: &View) -> DrawList {
    let pass = Pass { view, visible: view.visible() };
    let mut list = DrawList::new();
    list.extend(world.greens.iter().filter_map(|g| pass.green(g)));
    list.extend(world.rivers.iter().filter_map(|r| pass.river(r)));
    let mut roads: Vec<&Road> = world.roads.iter().collect();
    roads.sort_by_key(|r| r.class);
    list.extend(roads.into_iter().filter_map(|r| pass.road(r)));
    list.extend(world.rails.iter().filter_map(|r| pass.rail(r)));
    list.extend(world.buildings.iter().filter_map(|b| pass.building(b)));
    list
}

/// One frame: the view and the world part that is on the screen.
struct Pass<'a> {
    view: &'a View,
    visible: Bounds,
}

impl Pass<'_> {
    fn green(&self, green: &Green) -> Option<Item> {
        self.fill(&green.outline.points, Role::Green(green.kind))
    }

    fn river(&self, river: &River) -> Option<Item> {
        self.line(&river.path, Role::River, river.width_m)
    }

    fn road(&self, road: &Road) -> Option<Item> {
        self.line(&road.path, Role::Road(road.class), road.width_m)
    }

    fn rail(&self, rail: &Rail) -> Option<Item> {
        self.line(&rail.path, Role::Rail, RAIL_WIDTH_M)
    }

    fn building(&self, building: &Building) -> Option<Item> {
        self.fill(&building.footprint.corners(), Role::Building(building.usage))
    }

    fn fill(&self, points: &[Point], role: Role) -> Option<Item> {
        let bounds = bounds_of(points);
        let size_px = bounds.width().max(bounds.height()) * self.view.scale;
        (size_px >= MIN_VISIBLE_WIDTH_PX && self.is_visible(&bounds))
            .then(|| Item::Fill { points: self.to_screen(points), role })
    }

    fn line(&self, points: &[Point], role: Role, width_m: f32) -> Option<Item> {
        let width_px = width_m * self.view.scale;
        (width_px >= MIN_VISIBLE_WIDTH_PX && self.is_visible(&bounds_of(points))).then(|| Item::Line {
            points: self.to_screen(points),
            role,
            width_px: width_px.max(MIN_DRAWN_WIDTH_PX),
        })
    }

    fn is_visible(&self, b: &Bounds) -> bool {
        let v = &self.visible;
        b.max.x >= v.min.x && b.min.x <= v.max.x && b.max.y >= v.min.y && b.min.y <= v.max.y
    }

    fn to_screen(&self, points: &[Point]) -> Vec<Point> {
        points.iter().map(|&p| self.view.to_screen(p)).collect()
    }
}

fn bounds_of(points: &[Point]) -> Bounds {
    let first = points.first().copied().unwrap_or_default();
    points.iter().fold(Bounds { min: first, max: first }, |b, p| Bounds {
        min: Point::new(b.min.x.min(p.x), b.min.y.min(p.y)),
        max: Point::new(b.max.x.max(p.x), b.max.y.max(p.y)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::generate;

    fn count(list: &DrawList, pred: impl Fn(Role) -> bool) -> usize {
        list.iter().filter(|i| pred(i.role())).count()
    }

    fn is_building(role: Role) -> bool {
        matches!(role, Role::Building(_))
    }

    fn whole_map(world: &World) -> View {
        View::fit(world.bounds, 1600.0, 1200.0)
    }

    #[test]
    fn the_whole_map_shows_every_kind_of_object() {
        let world = generate(1);
        let list = draw_world(&world, &whole_map(&world));
        assert_eq!(count(&list, is_building), world.buildings.len());
        assert_eq!(count(&list, |r| r == Role::River), 1);
        assert_eq!(count(&list, |r| r == Role::Rail), 1);
        assert_eq!(count(&list, |r| matches!(r, Role::Green(_))), world.greens.len());
    }

    #[test]
    fn items_outside_the_screen_are_left_out() {
        let world = generate(1);
        let mut view = whole_map(&world);
        view.scale = 2.0;
        view.center = world.cities[0].outline.points[0];
        let list = draw_world(&world, &view);
        assert!(count(&list, is_building) < world.buildings.len() / 4);
    }

    #[test]
    fn things_smaller_than_a_pixel_are_left_out() {
        let world = generate(1);
        let mut view = whole_map(&world);
        view.scale = 0.01;
        let list = draw_world(&world, &view);
        assert_eq!(count(&list, is_building), 0);
        assert!(count(&list, |r| matches!(r, Role::Road(_))) == 0);
    }

    #[test]
    fn small_roads_appear_only_when_zoomed_in() {
        use crate::world::RoadClass;
        let world = generate(1);
        let alleys = |view: &View| count(&draw_world(&world, view), |r| r == Role::Road(RoadClass::Alley));
        let mut far = whole_map(&world);
        far.scale = 0.1;
        let mut near = far;
        near.scale = 1.0;
        near.center = world.cities[0].outline.points[0];
        assert_eq!(alleys(&far), 0);
        assert!(alleys(&near) > 0);
    }

    #[test]
    fn paint_order_is_nature_then_roads_then_buildings() {
        let world = generate(1);
        let list = draw_world(&world, &whole_map(&world));
        let rank = |role: Role| match role {
            Role::Ground => 0,
            Role::Green(_) => 1,
            Role::River => 2,
            Role::Road(_) => 3,
            Role::Rail => 4,
            Role::Building(_) => 5,
        };
        assert!(list.windows(2).all(|w| rank(w[0].role()) <= rank(w[1].role())));
    }

    #[test]
    fn roads_are_painted_from_small_to_big() {
        let world = generate(1);
        let list = draw_world(&world, &whole_map(&world));
        let classes: Vec<_> = list
            .iter()
            .filter_map(|i| match i.role() {
                Role::Road(c) => Some(c),
                _ => None,
            })
            .collect();
        assert!(classes.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn drawn_lines_are_at_least_one_pixel_wide() {
        let world = generate(1);
        let list = draw_world(&world, &whole_map(&world));
        assert!(list.iter().all(|i| match i {
            Item::Line { width_px, .. } => *width_px >= MIN_DRAWN_WIDTH_PX,
            Item::Fill { .. } => true,
        }));
    }
}
