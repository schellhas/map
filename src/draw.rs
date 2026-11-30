//! Turns the world and the view into a draw list. Pure code: no window, no GPU, no colours.
//!
//! The list is in screen pixels and in paint order (first item is painted first). Things outside
//! the screen or smaller than a pixel are left out.

use crate::font;
use crate::geom::{dashes, distance_along_path, offset_path, path_length, sub_path, Bounds, Point, Polygon};
use crate::select::{self, Selection, Shape};
use crate::theme::Role;
use crate::view::View;
use crate::world::{AreaLevel, Building, DistrictKind, Green, Junction, Lake, Rail, River, Road, RoadClass, Ward, World, LANE_WIDTH_M};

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
/// Lane lines and tracks are drawn only when their spacing on the screen is at least this wide.
const MIN_DETAIL_SPACING_PX: f32 = 3.0;
/// A rail (a track) is this wide in metres.
const TRACK_WIDTH_M: f32 = 1.4;
/// Lane lines are this wide on the screen.
const LANE_LINE_PX: f32 = 1.0;
/// Dashed lane lines: this much drawn, this much left out, in metres.
const DASH_M: f32 = 3.0;
const GAP_M: f32 = 6.0;
/// A solid line is a dash without a gap.
const SOLID: (f32, f32) = (1.0, 0.0);
/// Markings stop this far from the edge of a road that crosses.
/// The bands outside the map reach this far past the screen.
const OUTSIDE_PAD_PX: f32 = 50.0;
const JUNCTION_MARGIN_M: f32 = 1.5;
/// A junction surface is drawn as a polygon with this many corners.
const JUNCTION_CORNERS: usize = 16;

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
    let pass = Pass { world, view, visible: view.visible() };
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
    // Each class is followed by its junction discs, so that bigger roads lie over them.
    for class in [RoadClass::Alley, RoadClass::Street, RoadClass::Avenue, RoadClass::Highway] {
        list.extend(roads.iter().filter(|r| r.class == class).filter_map(|r| pass.road(r)));
        list.extend(world.junctions.iter().filter_map(|j| pass.junction(j, class)));
    }
    list.extend(roads.iter().flat_map(|r| pass.road_markings(r)));
    list.extend(world.rails.iter().filter_map(|r| pass.rail(r)));
    list.extend(world.rails.iter().flat_map(|r| pass.rail_tracks(r)));
    list.extend(world.buildings.iter().filter_map(|b| pass.building(b)));
    list.extend(pass.outside());
    list
}

/// One frame: the view and the world part that is on the screen.
struct Pass<'a> {
    world: &'a World,
    view: &'a View,
    visible: Bounds,
}

impl Pass<'_> {
    /// Covers everything beyond the edge of the map, so that round road ends and buildings that
    /// reach over it are cut off cleanly.
    fn outside(&self) -> Vec<Item> {
        let (w, h) = (self.view.width_px, self.view.height_px);
        let map = self.world.bounds;
        let (min, max) = (self.view.to_screen(map.min), self.view.to_screen(map.max));
        // Bands that reach beyond the screen on every side: top, bottom, left, right.
        let (far_x, far_y) = (w + OUTSIDE_PAD_PX, h + OUTSIDE_PAD_PX);
        [(-OUTSIDE_PAD_PX, -OUTSIDE_PAD_PX, far_x, min.y), (-OUTSIDE_PAD_PX, max.y, far_x, far_y), (-OUTSIDE_PAD_PX, min.y, min.x, max.y), (max.x, min.y, far_x, max.y)]
            .into_iter()
            .filter(|&(x0, y0, x1, y1)| x1 > x0 && y1 > y0 && x1 > 0.0 && y1 > 0.0 && x0 < w && y0 < h)
            .map(|(x0, y0, x1, y1)| Item::Fill { points: vec![Point::new(x0, y0), Point::new(x1, y0), Point::new(x1, y1), Point::new(x0, y1)], role: Role::Ground })
            .collect()
    }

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

    /// The surface where roads meet, drawn together with the class of its widest road: a disc in
    /// that road's colour, so that their ends and the seams between roads of different width are
    /// covered.
    fn junction(&self, junction: &Junction, class: RoadClass) -> Option<Item> {
        let widest = junction.roads.iter().filter_map(|&id| self.world.road(id)).max_by(|a, b| a.width_m.total_cmp(&b.width_m))?;
        if widest.class != class {
            return None;
        }
        let radius = widest.width_m / 2.0;
        let corners: Vec<Point> = (0..JUNCTION_CORNERS)
            .map(|i| {
                let angle = std::f32::consts::TAU * i as f32 / JUNCTION_CORNERS as f32;
                Point::new(junction.position.x + radius * angle.cos(), junction.position.y + radius * angle.sin())
            })
            .collect();
        self.fill(&corners, Role::Road(widest.class))
    }

    /// The darker rim of a road, a pixel wider on each side. Only the big roads have one, and only
    /// where they are wide enough on the screen: on a narrow road it would cover the road.
    fn road_edge(&self, road: &Road) -> Option<Item> {
        if road.class < RoadClass::Avenue || road.width_m * self.view.scale < MIN_EDGED_WIDTH_PX {
            return None;
        }
        self.line(&road.path, Role::RoadEdge, road.width_m, 2.0 * ROAD_EDGE_PX)
    }

    /// The gravel bed, as wide as all tracks together.
    fn rail(&self, rail: &Rail) -> Option<Item> {
        self.line(&rail.path, Role::Rail, rail.bed_width_m(), 0.0)
    }

    /// One line per track, once they are far enough apart to tell them apart.
    fn rail_tracks(&self, rail: &Rail) -> Vec<Item> {
        if crate::world::TRACK_SPACING_M * self.view.scale < MIN_DETAIL_SPACING_PX && rail.tracks > 1 {
            return Vec::new();
        }
        let offsets = if rail.tracks == 1 { vec![0.0] } else { rail.track_offsets_m() };
        offsets.into_iter().filter_map(|d| self.line_at(&rail.path, d, Role::RailTrack, TRACK_WIDTH_M * self.view.scale)).collect()
    }

    /// Lane markings of a road once its lanes are wide enough on the screen: a thick solid divider
    /// and solid edge lines on a motorway, a solid centre line on an avenue, a dashed one on a
    /// street, and dashed lines between the lanes of one direction. Markings stop where other
    /// roads cross (see `junction_gaps`).
    fn road_markings(&self, road: &Road) -> Vec<Item> {
        let wide_enough = LANE_WIDTH_M * self.view.scale >= MIN_DETAIL_SPACING_PX;
        if !wide_enough || road.lanes < 2 || !self.visible.overlaps(&Bounds::enclosing(&road.path)) {
            return Vec::new();
        }
        let gaps = self.junction_gaps(road);
        let length = path_length(&road.path);
        let (median, per_direction) = (road.class.median_m(), i32::from(road.lanes / 2));
        let mut items = Vec::new();
        let mut mark = |offset: f32, role: Role, width_px: f32, dash: f32, gap: f32| {
            items.extend(self.marking(&road.path, length, offset, role, width_px, (dash, gap), &gaps));
        };
        if median > 0.0 {
            mark(0.0, Role::RoadDivider, median * self.view.scale, SOLID.0, SOLID.1);
            let edge = median / 2.0 + per_direction as f32 * LANE_WIDTH_M;
            mark(-edge, Role::RoadMarking, LANE_LINE_PX, SOLID.0, SOLID.1);
            mark(edge, Role::RoadMarking, LANE_LINE_PX, SOLID.0, SOLID.1);
        } else if road.class >= RoadClass::Avenue {
            mark(0.0, Role::RoadMarking, LANE_LINE_PX, SOLID.0, SOLID.1);
        } else {
            mark(0.0, Role::RoadMarking, LANE_LINE_PX, DASH_M, GAP_M);
        }
        for side in [-1.0, 1.0] {
            for k in 1..per_direction {
                mark(side * (median / 2.0 + k as f32 * LANE_WIDTH_M), Role::RoadMarking, LANE_LINE_PX, DASH_M, GAP_M);
            }
        }
        items
    }

    /// The stretches (in metres along the road) where its markings must stop: around every
    /// junction with a road at least as wide. A wider road runs on through a junction with a
    /// narrower one; the narrower one stops at the edge of the wider.
    fn junction_gaps(&self, road: &Road) -> Vec<(f32, f32)> {
        self.world
            .junctions
            .iter()
            .filter(|j| j.roads.contains(&road.id))
            .filter_map(|j| {
                let widest_other = j.roads.iter().filter(|&&id| id != road.id).filter_map(|&id| self.world.road(id)).map(|r| r.width_m).fold(0.0, f32::max);
                if road.width_m > widest_other + 0.5 {
                    return None;
                }
                let reach = widest_other / 2.0 + JUNCTION_MARGIN_M;
                let at = distance_along_path(&road.path, j.position);
                Some((at - reach, at + reach))
            })
            .collect()
    }

    /// One marking line beside `path` as dashes (`dash` metres drawn, `gap` left out; a gap of 0
    /// is a solid line), without the stretches in `gaps`, and only the pieces on the screen.
    #[allow(clippy::too_many_arguments)]
    fn marking(&self, path: &[Point], length: f32, offset_m: f32, role: Role, width_px: f32, (dash, gap): (f32, f32), gaps: &[(f32, f32)]) -> Vec<Item> {
        let beside = if offset_m == 0.0 { path.to_vec() } else { offset_path(path, offset_m) };
        dashes(length, dash, gap, gaps)
            .into_iter()
            .filter_map(|(from, to)| {
                let piece = sub_path(&beside, from, to);
                (piece.len() >= 2 && self.visible.overlaps(&Bounds::enclosing(&piece))).then(|| Item::Line {
                    points: self.to_screen(&piece),
                    role,
                    width_px: width_px.max(MIN_DRAWN_WIDTH_PX),
                    closed: false,
                })
            })
            .collect()
    }

    /// A line `offset_m` beside `path`, `width_px` wide on the screen.
    fn line_at(&self, path: &[Point], offset_m: f32, role: Role, width_px: f32) -> Option<Item> {
        if !self.visible.overlaps(&Bounds::enclosing(path)) {
            return None;
        }
        let beside = if offset_m == 0.0 { path.to_vec() } else { offset_path(path, offset_m) };
        Some(Item::Line { points: self.to_screen(&beside), role, width_px: width_px.max(MIN_DRAWN_WIDTH_PX), closed: false })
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
    use crate::world::RoadClass;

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
            Role::RoadMarking | Role::RoadDivider => 6,
            Role::Rail => 7,
            Role::RailTrack => 8,
            Role::Building(_) => 9,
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
            .filter_map(|i| match i {
                Item::Line { role: Role::Road(c), .. } => Some(*c),
                _ => None,
            })
            .collect();
        assert!(classes.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn everything_beyond_the_edge_of_the_map_is_covered_last() {
        let world = tiny_world(&[(RoadClass::Street, [(0.0, 50.0), (200.0, 50.0)])], None);
        let view = View { center: Point::new(100.0, 50.0), scale: 2.0, width_px: 800.0, height_px: 600.0, limits: world.bounds };
        let list = draw_world(&world, &view);
        let covers: Vec<&Item> = list.iter().rev().take_while(|i| matches!(i, Item::Fill { role: Role::Ground, .. })).collect();
        assert!(!covers.is_empty());
        let map_on_screen = (view.to_screen(world.bounds.min), view.to_screen(world.bounds.max));
        for item in covers {
            let Item::Fill { points, .. } = item else { unreachable!() };
            let b = Bounds::enclosing(points);
            let inside_x = b.min.x < map_on_screen.1.x - 0.01 && b.max.x > map_on_screen.0.x + 0.01;
            let inside_y = b.min.y < map_on_screen.1.y - 0.01 && b.max.y > map_on_screen.0.y + 0.01;
            assert!(!(inside_x && inside_y), "a cover lies on the map: {b:?}");
        }
    }

    #[test]
    fn a_junction_is_a_disc_as_wide_as_its_widest_road_painted_over_the_roads() {
        let world = tiny_world(&[(RoadClass::Street, [(0.0, 0.0), (100.0, 0.0)]), (RoadClass::Avenue, [(50.0, -50.0), (50.0, 50.0)])], Some((50.0, 0.0)));
        let view = View { center: Point::new(50.0, 0.0), scale: 2.0, width_px: 400.0, height_px: 400.0, limits: world.bounds };
        let list = draw_world(&world, &view);
        let disc = list.iter().position(|i| matches!(i, Item::Fill { role: Role::Road(RoadClass::Avenue), .. })).expect("a disc");
        let last_road_line = list.iter().rposition(|i| matches!(i, Item::Line { role: Role::Road(_), .. })).expect("road lines");
        assert!(disc > last_road_line, "the disc lies over the roads of its class");
        let Item::Fill { points, .. } = &list[disc] else { unreachable!() };
        let radius_px = RoadClass::Avenue.width_m() / 2.0 * view.scale;
        assert!(points.iter().all(|p| (p.distance(Point::new(200.0, 200.0)) - radius_px).abs() < 0.01));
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

    fn close(world: &World, center: Point) -> DrawList {
        let mut view = whole_map(world);
        view.scale = 2.0;
        view.center = center;
        draw_world(world, &view)
    }

    #[test]
    fn a_double_track_rail_shows_two_tracks_when_close() {
        let world = generate(1);
        let rail = &world.rails[0];
        assert_eq!(rail.tracks, 2);
        let list = close(&world, rail.path[rail.path.len() / 2]);
        assert_eq!(count(&list, |r| r == Role::RailTrack), 2);
        // Far away the tracks merge into the bed.
        assert_eq!(count(&draw_world(&world, &whole_map(&world)), |r| r == Role::RailTrack), 0);
    }

    fn marking_lines(list: &DrawList) -> Vec<(&Vec<Point>, f32)> {
        list.iter()
            .filter_map(|i| match i {
                Item::Line { points, role: Role::RoadMarking, width_px, .. } => Some((points, *width_px)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_motorway_shows_its_lanes_and_a_thick_divider_when_close() {
        let world = generate(1);
        let motorway = world.roads.iter().find(|r| r.class == RoadClass::Highway).unwrap();
        assert_eq!(motorway.lanes, 8);
        let list = close(&world, motorway.path[motorway.path.len() / 3]);
        let dividers: Vec<&Item> = list.iter().filter(|i| i.role() == Role::RoadDivider).collect();
        assert!(!dividers.is_empty());
        assert!(dividers.iter().all(|i| matches!(i, Item::Line { width_px, .. } if *width_px >= 6.0)), "the divider is thick");
        assert!(marking_lines(&list).len() >= 6, "lane lines and edge lines");
        // Far away there is no such detail.
        assert_eq!(count(&draw_world(&world, &whole_map(&world)), |r| r == Role::RoadDivider), 0);
    }

    /// A tiny world with straight roads, to look at exactly what is drawn.
    fn tiny_world(roads: &[(RoadClass, [(f32, f32); 2])], junction_at: Option<(f32, f32)>) -> World {
        use crate::world::{Id, Junction, Surface};
        let mut world = World::new(Bounds::new(0.0, 0.0, 100.0, 100.0));
        for (i, (class, ends)) in roads.iter().enumerate() {
            world.roads.push(Road {
                id: Id(i as u32 + 1),
                name: format!("road {i}"),
                class: *class,
                lanes: class.lanes(),
                width_m: class.width_m(),
                speed_limit_kmh: 50,
                one_way: false,
                surface: Surface::Asphalt,
                sidewalks: false,
                bike_lanes: false,
                parking: false,
                condition: 1.0,
                path: ends.iter().map(|&(x, y)| Point::new(x, y)).collect(),
            });
        }
        if let Some((x, y)) = junction_at {
            let widest = roads.iter().map(|(c, _)| c.width_m()).fold(0.0, f32::max);
            world.junctions.push(Junction { id: Id(100), position: Point::new(x, y), roads: (1..=roads.len() as u32).map(Id).collect(), radius_m: widest / 2.0 + 2.0 });
        }
        world
    }

    /// The marking pieces of road `index` (0-based) of a tiny world, in world coordinates.
    fn pieces_of(world: &World, scale: f32) -> Vec<Vec<Point>> {
        let mut view = View::fit(world.bounds, 800.0, 800.0);
        view.scale = scale;
        view.center = Point::new(50.0, 50.0);
        draw_world(world, &view)
            .into_iter()
            .filter_map(|i| match i {
                Item::Line { points, role: Role::RoadMarking, .. } => Some(points.iter().map(|&p| view.to_world(p)).collect()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_centre_line_of_a_street_is_dashed_with_the_right_gaps() {
        let world = tiny_world(&[(RoadClass::Street, [(0.0, 50.0), (100.0, 50.0)])], None);
        let mut pieces = pieces_of(&world, 8.0);
        pieces.sort_by(|a, b| a[0].x.total_cmp(&b[0].x));
        assert!(pieces.len() >= 10, "{} pieces", pieces.len());
        for piece in &pieces {
            assert!((path_length(piece) - DASH_M).abs() < 0.05 || piece[0].x < 0.5 || piece[piece.len() - 1].x > 99.5, "a dash is {} m", path_length(piece));
            assert!(piece.iter().all(|p| (p.y - 50.0).abs() < 0.01), "on the centre line");
        }
        for pair in pieces.windows(2) {
            let gap = pair[1][0].x - pair[0][pair[0].len() - 1].x;
            assert!((gap - GAP_M).abs() < 0.05, "gap {gap}");
        }
    }

    #[test]
    fn an_avenue_has_a_solid_centre_line() {
        let world = tiny_world(&[(RoadClass::Avenue, [(0.0, 50.0), (100.0, 50.0)])], None);
        let centre: Vec<_> = pieces_of(&world, 8.0).into_iter().filter(|p| p.iter().all(|q| (q.y - 50.0).abs() < 0.01)).collect();
        assert_eq!(centre.len(), 1, "one unbroken line");
        assert!(path_length(&centre[0]) > 99.0);
    }

    #[test]
    fn the_narrower_road_stops_at_the_edge_of_the_wider_one_which_runs_on() {
        // A street running east to west, crossing an avenue running north to south.
        let world = tiny_world(&[(RoadClass::Street, [(0.0, 50.0), (100.0, 50.0)]), (RoadClass::Avenue, [(50.0, 0.0), (50.0, 100.0)])], Some((50.0, 50.0)));
        let pieces = pieces_of(&world, 8.0);
        let half_avenue = RoadClass::Avenue.width_m() / 2.0;
        let street: Vec<_> = pieces.iter().filter(|p| p.iter().all(|q| (q.y - 50.0).abs() < 0.01)).collect();
        assert!(!street.is_empty());
        assert!(street.iter().flat_map(|p| p.iter()).all(|q| (q.x - 50.0).abs() >= half_avenue + JUNCTION_MARGIN_M - 0.05), "the street's dashes reach into the avenue");
        let avenue_centre: Vec<_> = pieces.iter().filter(|p| p.iter().all(|q| (q.x - 50.0).abs() < 0.01)).collect();
        assert_eq!(avenue_centre.len(), 1, "the avenue's centre line runs through the junction unbroken");
        assert!(path_length(avenue_centre[0]) > 99.0);
    }

    #[test]
    fn two_equal_roads_both_stop_at_their_crossing() {
        let world = tiny_world(&[(RoadClass::Street, [(0.0, 50.0), (100.0, 50.0)]), (RoadClass::Street, [(50.0, 0.0), (50.0, 100.0)])], Some((50.0, 50.0)));
        let reach = RoadClass::Street.width_m() / 2.0 + JUNCTION_MARGIN_M - 0.05;
        for piece in pieces_of(&world, 8.0) {
            assert!(piece.iter().all(|p| p.distance(Point::new(50.0, 50.0)) >= reach), "{piece:?} runs into the crossing");
        }
    }

    #[test]
    fn without_a_junction_roads_are_marked_all_the_way() {
        let world = tiny_world(&[(RoadClass::Avenue, [(0.0, 50.0), (100.0, 50.0)]), (RoadClass::Avenue, [(50.0, 0.0), (50.0, 100.0)])], None);
        let crossing = pieces_of(&world, 8.0).into_iter().filter(|p| crate::geom::distance_to_path(p, Point::new(50.0, 50.0)) < 1.0).count();
        assert!(crossing >= 2, "unknown crossings keep both lines");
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
        assert_eq!(cities.len(), 1);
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
