//! Turns the world and the view into a draw list. Pure code: no window, no GPU, no colours.
//!
//! The list is in screen pixels and in paint order (first item is painted first). Things outside
//! the screen or smaller than a pixel are left out.

use crate::font;
use crate::geom::{Bounds, Point, Polygon};
use crate::select::{self, Selection, Shape};
use crate::theme::Role;
use crate::view::View;
use crate::world::{AreaLevel, Building, DistrictKind, Green, Lake, Rail, River, Road, RoadClass, Ward, World};

/// Lines thinner than this many pixels are not worth drawing at all.
const MIN_VISIBLE_WIDTH_PX: f32 = 0.5;
/// But once drawn, a line is at least this wide.
const MIN_DRAWN_WIDTH_PX: f32 = 1.0;
/// Selected things are outlined with a line this wide.
const OUTLINE_WIDTH_PX: f32 = 1.0;
/// Half the side of the square around a selected station.
const SPOT_RADIUS_PX: f32 = 8.0;
/// Roads narrower than this on the screen get no rim.
const MIN_EDGED_WIDTH_PX: f32 = 4.0;
/// The rim of a road on each side, in pixels.
const ROAD_EDGE_PX: f32 = 0.75;
/// The rails are drawn as one line, this wide in metres (a double track and its bed).
const RAIL_WIDTH_M: f32 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A filled, closed shape.
    Fill { points: Vec<Point>, role: Role },
    /// A line with round ends; closed lines connect the last point to the first.
    Line { points: Vec<Point>, role: Role, width_px: f32, closed: bool },
    /// Text in the built-in font; `pos` is the top left corner, `scale` the pixels per font pixel.
    Text { pos: Point, text: String, role: Role, scale: u32 },
}

impl Item {
    pub fn role(&self) -> Role {
        match self {
            Self::Fill { role, .. } | Self::Line { role, .. } | Self::Text { role, .. } => *role,
        }
    }
}

pub type DrawList = Vec<Item>;

/// The paint order: land (big patches first, so small ones lie on top), water, the edges of the
/// roads, the roads from small to big, rails, buildings.
pub fn draw_world(world: &World, view: &View) -> DrawList {
    let pass = Pass { view, visible: view.visible() };
    let mut list = DrawList::new();
    let mut greens: Vec<&Green> = world.greens.iter().collect();
    greens.sort_by(|a, b| b.outline.area().total_cmp(&a.outline.area()));
    list.extend(greens.into_iter().filter_map(|g| pass.green(g)));
    let kind_of = |ward: &Ward| world.district(ward.district).map(|d| d.kind);
    list.extend(world.wards.iter().filter_map(|w| pass.ward(w, kind_of(w)?)));
    list.extend(world.lakes.iter().filter_map(|l| pass.lake(l)));
    list.extend(world.rivers.iter().filter_map(|r| pass.river(r)));
    let mut roads: Vec<&Road> = world.roads.iter().collect();
    roads.sort_by_key(|r| r.class);
    list.extend(roads.iter().filter_map(|r| pass.road_edge(r)));
    list.extend(roads.iter().filter_map(|r| pass.road(r)));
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

    fn ward(&self, ward: &Ward, kind: DistrictKind) -> Option<Item> {
        self.fill(&ward.outline.points, Role::Ward(kind))
    }

    fn lake(&self, lake: &Lake) -> Option<Item> {
        self.fill(&lake.outline.points, Role::Water)
    }

    fn river(&self, river: &River) -> Option<Item> {
        self.line(&river.path, Role::Water, river.width_m, 0.0)
    }

    fn road(&self, road: &Road) -> Option<Item> {
        self.line(&road.path, Role::Road(road.class), road.width_m, 0.0)
    }

    /// The darker rim of a road, a pixel wider on each side. Only the big roads have one, and only
    /// where they are wide enough on the screen: on a narrow road it would cover the road.
    fn road_edge(&self, road: &Road) -> Option<Item> {
        if road.class < RoadClass::Avenue || road.width_m * self.view.scale < MIN_EDGED_WIDTH_PX {
            return None;
        }
        self.line(&road.path, Role::RoadEdge, road.width_m, 2.0 * ROAD_EDGE_PX)
    }

    fn rail(&self, rail: &Rail) -> Option<Item> {
        self.line(&rail.path, Role::Rail, RAIL_WIDTH_M, 0.0)
    }

    fn building(&self, building: &Building) -> Option<Item> {
        self.fill(&building.footprint.corners(), Role::Building(building.usage))
    }

    fn fill(&self, points: &[Point], role: Role) -> Option<Item> {
        let bounds = Bounds::enclosing(points);
        let size_px = bounds.width().max(bounds.height()) * self.view.scale;
        (size_px >= MIN_VISIBLE_WIDTH_PX && self.visible.overlaps(&bounds))
            .then(|| Item::Fill { points: self.to_screen(points), role })
    }

    /// A line `width_m` wide on the map, `extra_px` wider on the screen.
    fn line(&self, points: &[Point], role: Role, width_m: f32, extra_px: f32) -> Option<Item> {
        let width_px = width_m * self.view.scale;
        (width_px >= MIN_VISIBLE_WIDTH_PX && self.visible.overlaps(&Bounds::enclosing(points))).then(|| Item::Line {
            points: self.to_screen(points),
            role,
            width_px: width_px.max(MIN_DRAWN_WIDTH_PX) + extra_px,
            closed: false,
        })
    }

    fn to_screen(&self, points: &[Point]) -> Vec<Point> {
        points.iter().map(|&p| self.view.to_screen(p)).collect()
    }
}

/// The 1 px outline around (or along) every selected thing.
pub fn draw_selection(world: &World, view: &View, selection: &Selection) -> DrawList {
    selection
        .iter()
        .filter_map(|&object| select::shape(world, object))
        .map(|shape| match shape {
            Shape::Closed(points) => outline(view, &points, true),
            Shape::Open(points) => outline(view, &points, false),
            Shape::Spot(p) => {
                let c = view.to_screen(p);
                let r = SPOT_RADIUS_PX;
                let corners = [(-r, -r), (r, -r), (r, r), (-r, r)].map(|(dx, dy)| Point::new(c.x + dx, c.y + dy));
                Item::Line { points: corners.to_vec(), role: Role::Selection, width_px: OUTLINE_WIDTH_PX, closed: true }
            }
        })
        .collect()
}

fn outline(view: &View, points: &[Point], closed: bool) -> Item {
    Item::Line {
        points: points.iter().map(|&p| view.to_screen(p)).collect(),
        role: Role::Selection,
        width_px: OUTLINE_WIDTH_PX,
        closed,
    }
}

/// The names of the areas of the level that fits the zoom, each on a plate in the area's middle.
/// Big areas come first; a name that would cover an earlier one is left out.
pub fn draw_labels(world: &World, view: &View) -> DrawList {
    let (scale, mut areas): (u32, Vec<(&str, &Polygon)>) = match view.area_level() {
        AreaLevel::City => (3, world.cities.iter().map(|a| (a.name.as_str(), &a.outline)).collect()),
        AreaLevel::District => (2, world.districts.iter().map(|a| (a.name.as_str(), &a.outline)).collect()),
        AreaLevel::Ward => (2, world.wards.iter().map(|a| (a.name.as_str(), &a.outline)).collect()),
    };
    areas.sort_by(|a, b| b.1.area().total_cmp(&a.1.area()));
    let visible = view.visible();
    let mut taken: Vec<Bounds> = Vec::new();
    let mut list = DrawList::new();
    for (name, outline) in areas {
        let center = outline.centroid();
        if !visible.contains(center) {
            continue;
        }
        let plate = label(name, view.to_screen(center), scale);
        let Item::Fill { points, .. } = &plate[0] else { continue };
        let bounds = Bounds::enclosing(points);
        if taken.iter().any(|t| t.overlaps(&bounds)) {
            continue;
        }
        taken.push(bounds);
        list.extend(plate);
    }
    list
}

/// A name centred on `center` (in screen pixels) on a plate that is 1 px bigger than the ink.
pub fn label(text: &str, center: Point, scale: u32) -> [Item; 2] {
    let (w, h) = (font::text_width(text, scale) as f32, font::text_height(scale) as f32);
    let origin = Point::new((center.x - w / 2.0).round(), (center.y - h / 2.0).round());
    let plate = [(-1.0, -1.0), (w + 1.0, -1.0), (w + 1.0, h + 1.0), (-1.0, h + 1.0)]
        .map(|(dx, dy)| Point::new(origin.x + dx, origin.y + dy));
    [
        Item::Fill { points: plate.to_vec(), role: Role::LabelPlate },
        Item::Text { pos: origin, text: text.to_string(), role: Role::Label, scale },
    ]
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
        assert_eq!(count(&list, |r| r == Role::Water), world.lakes.len() + 1);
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
        view.scale = 0.002;
        let list = draw_world(&world, &view);
        assert_eq!(count(&list, is_building), 0);
        assert!(count(&list, |r| matches!(r, Role::Road(_))) == 0);
    }

    #[test]
    fn small_roads_appear_only_when_zoomed_in() {
        use crate::world::RoadClass;
        let world = generate(1);
        let streets = |view: &View| count(&draw_world(&world, view), |r| r == Role::Road(RoadClass::Street));
        let mut far = whole_map(&world);
        far.scale = 0.05;
        let mut near = far;
        near.scale = 1.0;
        near.center = world.cities[0].outline.points[0];
        assert_eq!(streets(&far), 0);
        assert!(streets(&near) > 0);
    }

    #[test]
    fn paint_order_is_nature_then_roads_then_buildings() {
        let world = generate(1);
        let list = draw_world(&world, &whole_map(&world));
        let rank = |role: Role| match role {
            Role::Ground => 0,
            Role::Green(_) => 1,
            Role::Ward(_) => 2,
            Role::Water => 3,
            Role::RoadEdge => 4,
            Role::Road(_) => 5,
            Role::Rail => 6,
            Role::Building(_) => 7,
            _ => unreachable!("the map has no UI roles"),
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
            Item::Fill { .. } | Item::Text { .. } => true,
        }));
    }

    #[test]
    fn labels_follow_the_zoom_level() {
        let world = generate(1);
        let names = |scale: f32| -> Vec<String> {
            let mut view = whole_map(&world);
            view.scale = scale;
            draw_labels(&world, &view)
                .into_iter()
                .filter_map(|i| match i {
                    Item::Text { text, .. } => Some(text),
                    _ => None,
                })
                .collect()
        };
        let cities = names(0.1);
        assert_eq!(cities.len(), 2);
        assert!(cities.contains(&world.cities[0].name));
        let wards = names(0.6);
        assert!(!wards.is_empty() && wards.iter().all(|n| world.wards.iter().any(|w| &w.name == n)));
    }

    #[test]
    fn labels_never_cover_each_other() {
        let world = generate(1);
        let mut view = whole_map(&world);
        view.scale = 0.6;
        view.center = world.cities[0].outline.centroid();
        let plates: Vec<Bounds> = draw_labels(&world, &view)
            .into_iter()
            .filter_map(|i| match i {
                Item::Fill { points, role: Role::LabelPlate } => Some(Bounds::enclosing(&points)),
                _ => None,
            })
            .collect();
        assert!(plates.len() > 3);
        for (i, a) in plates.iter().enumerate() {
            assert!(plates[i + 1..].iter().all(|b| !a.overlaps(b)));
        }
    }

    #[test]
    fn the_plate_is_one_pixel_bigger_than_the_ink() {
        let [plate, text] = label("AB", Point::new(100.0, 100.0), 2);
        let (Item::Fill { points, .. }, Item::Text { pos, .. }) = (plate, text) else { panic!("wrong items") };
        assert_eq!(points[0], Point::new(pos.x - 1.0, pos.y - 1.0));
        assert_eq!(points[2], Point::new(pos.x + font::text_width("AB", 2) as f32 + 1.0, pos.y + font::text_height(2) as f32 + 1.0));
    }

    #[test]
    fn a_selection_is_drawn_as_a_one_pixel_red_outline() {
        let world = generate(1);
        let mut selection = Selection::default();
        selection.add_all([select::Object::Building(world.buildings[0].id), select::Object::Road(world.roads[0].id), select::Object::Station(world.stations[0].id)]);
        let list = draw_selection(&world, &whole_map(&world), &selection);
        assert_eq!(list.len(), 3);
        assert!(list.iter().all(|i| matches!(i, Item::Line { role: Role::Selection, width_px, .. } if *width_px == 1.0)));
        assert!(matches!(&list[0], Item::Line { closed: true, .. }));
        assert!(matches!(&list[1], Item::Line { closed: false, .. }));
    }
}
