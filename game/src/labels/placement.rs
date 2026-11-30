//! Where the labels go on the screen: projection of each anchor, the text size and direction of
//! each kind of label, the exact plate behind the ink, and greedy removal of labels that would
//! overlap a more important one.

use glam::{DVec2, Vec2};
use mapcore::camera::CameraView;
use mapcore::earth::ecef;
use mapcore::projection;
use mapdata::{LonLat, RoadClass};
use mapmesh::{Label, LabelKind};

use crate::settings::NameMode;
use crate::text::atlas::Ink;
use crate::ui::canvas::Rect;

/// Labels this far outside the window are dropped (pixels).
const OFFSCREEN_MARGIN: f64 = 80.0;
/// Never place more labels than this, however many fit.
const MAX_LABELS: usize = 400;
/// Text size in pixels per em at interface scale 2 (an ordinary display).
const PLACE_PIXELS: [f32; 6] = [22.0, 18.0, 17.0, 15.0, 13.0, 12.0];
const WATER_PIXELS: f32 = 12.0;
const PARK_PIXELS: f32 = 12.0;
const MAIN_ROAD_PIXELS: f32 = 12.0;
const SIDE_ROAD_PIXELS: f32 = 10.0;
/// Gap between a place's marker and its text, and the free space kept around a label, in text
/// sizes.
const GAP: f32 = 0.45;
const PADDING: f32 = 0.3;
/// The plate reaches this far (in pixels) beyond the ink.
const PLATE_MARGIN: f32 = 1.0;
/// Clicks this far (in pixels) outside a plate still hit it.
const HIT_SLOP: f32 = 3.0;

/// How a label's text sits at its anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// A marker at the anchor and the text to its right (places).
    Marker,
    /// The text centred on the anchor (roads, rivers, lakes, parks).
    Centered,
}

/// The plate behind a text: the ink box grown by [`PLATE_MARGIN`], in the text's own frame
/// (origin at the pen, turned by `angle`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    pub origin: Vec2,
    pub angle: f32,
    pub ink: Ink,
}

impl Plate {
    fn rotate(&self, local: Vec2) -> Vec2 {
        let (sin, cos) = self.angle.sin_cos();
        Vec2::new(local.x * cos - local.y * sin, local.x * sin + local.y * cos)
    }

    /// The four corners on the screen, in order around the plate.
    #[must_use]
    pub fn corners(&self) -> [Vec2; 4] {
        let (l, t) = (self.ink.left - PLATE_MARGIN, self.ink.top - PLATE_MARGIN);
        let (r, b) = (
            self.ink.right + PLATE_MARGIN,
            self.ink.bottom + PLATE_MARGIN,
        );
        [
            Vec2::new(l, t),
            Vec2::new(r, t),
            Vec2::new(r, b),
            Vec2::new(l, b),
        ]
        .map(|corner| self.origin + self.rotate(corner))
    }

    /// Whether the screen point `point` is on the plate (give or take [`HIT_SLOP`]).
    #[must_use]
    pub fn contains(&self, point: Vec2) -> bool {
        let (sin, cos) = self.angle.sin_cos();
        let d = point - self.origin;
        let local = Vec2::new(d.x * cos + d.y * sin, -d.x * sin + d.y * cos);
        let slop = PLATE_MARGIN + HIT_SLOP;
        local.x >= self.ink.left - slop
            && local.x <= self.ink.right + slop
            && local.y >= self.ink.top - slop
            && local.y <= self.ink.bottom + slop
    }

    /// The smallest axis-aligned rectangle around the plate.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        let corners = self.corners();
        let min = corners.iter().fold(Vec2::MAX, |m, c| m.min(*c));
        let max = corners.iter().fold(Vec2::MIN, |m, c| m.max(*c));
        Rect {
            x: min.x,
            y: min.y,
            w: max.x - min.x,
            h: max.y - min.y,
        }
    }
}

/// A label with its place on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed<'a> {
    pub label: &'a Label,
    pub text: &'a str,
    /// Text size in pixels per em.
    pub px: u32,
    pub layout: Layout,
    /// The position of the thing in window pixels (origin top-left).
    pub anchor: Vec2,
    pub plate: Plate,
}

/// Window position in pixels of the ground point `p`, however far off the window it is; `None`
/// if it is behind the horizon or the camera.
fn project_unclipped(view: &CameraView, p: LonLat) -> Option<DVec2> {
    let (lat, lon) = (p.lat.to_radians(), p.lon.to_radians());
    let size = view.viewport;
    if view.map_mode {
        let offset = projection::forward(lat, lon) - view.map_center;
        return Some(DVec2::new(
            size.x * 0.5 + offset.x / view.meters_per_pixel,
            size.y * 0.5 - offset.y / view.meters_per_pixel,
        ));
    }
    let point = ecef(lat, lon, 0.0);
    let to_camera = -view.earth_center - point;
    if point.dot(to_camera) <= 0.0 {
        return None; // the far side of the planet
    }
    let relative = point + view.earth_center;
    let depth = relative.dot(view.forward);
    if depth <= view.near {
        return None;
    }
    let x = relative.dot(view.right) / (depth * view.tan_half_fov * view.aspect);
    let y = relative.dot(view.up) / (depth * view.tan_half_fov);
    Some(DVec2::new(
        f64::midpoint(x, 1.0) * size.x,
        f64::midpoint(-y, 1.0) * size.y,
    ))
}

/// Window position in pixels of the ground point `p`; `None` if it is behind the horizon, behind
/// the camera or far outside the window.
#[must_use]
pub fn project(view: &CameraView, p: LonLat) -> Option<Vec2> {
    let screen = project_unclipped(view, p)?;
    let size = view.viewport;
    let inside = screen.x > -OFFSCREEN_MARGIN
        && screen.y > -OFFSCREEN_MARGIN
        && screen.x < size.x + OFFSCREEN_MARGIN
        && screen.y < size.y + OFFSCREEN_MARGIN;
    inside.then(|| screen.as_vec2())
}

/// Text size of a kind of label; `scale` is the interface scale (2 on an ordinary display).
#[must_use]
pub fn text_pixels(kind: LabelKind, scale: f32) -> u32 {
    let base = match kind {
        LabelKind::Place(class) => PLACE_PIXELS[class as usize],
        LabelKind::River | LabelKind::Lake => WATER_PIXELS,
        LabelKind::Park => PARK_PIXELS,
        LabelKind::Road(class) if class <= RoadClass::Tertiary => MAIN_ROAD_PIXELS,
        LabelKind::Road(_) | LabelKind::Boundary => SIDE_ROAD_PIXELS,
    };
    (base * scale / 2.0).round().max(1.0) as u32
}

/// The name to show in `mode`; `None` when names are off.
#[must_use]
pub fn display_name(label: &Label, mode: NameMode) -> Option<&str> {
    match mode {
        NameMode::Off => None,
        NameMode::Local => Some(&label.names.local),
        NameMode::English => Some(label.names.english.as_deref().unwrap_or(&label.names.local)),
    }
}

/// Direction of the text of a line label on the screen, in radians, kept readable (never
/// upside down); 0 for labels that are not along a line.
fn text_angle(view: &CameraView, label: &Label, anchor: Vec2) -> f32 {
    let along = matches!(label.kind, LabelKind::Road(_) | LabelKind::River)
        .then(|| label.along.and_then(|p| project_unclipped(view, p)))
        .flatten();
    let Some(next) = along else { return 0.0 };
    let direction = next.as_vec2() - anchor;
    if direction.length_squared() < 1e-6 {
        return 0.0;
    }
    // Turn by half a circle where needed so that text reads left to right, or bottom to top
    // when it is vertical: the angle ends up in [-90, 90) degrees.
    let mut angle = direction.y.atan2(direction.x);
    while angle >= std::f32::consts::FRAC_PI_2 {
        angle -= std::f32::consts::PI;
    }
    while angle < -std::f32::consts::FRAC_PI_2 {
        angle += std::f32::consts::PI;
    }
    angle
}

fn layout_of(kind: LabelKind) -> Layout {
    match kind {
        LabelKind::Place(_) => Layout::Marker,
        _ => Layout::Centered,
    }
}

/// The marker radius of a place label with text of `px` pixels per em.
#[must_use]
pub fn marker_radius(px: u32) -> f32 {
    (px as f32 * 0.12).max(1.5)
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The screen area a placed label takes, with some free space around it.
fn footprint(anchor: Vec2, layout: Layout, plate: &Plate, px: u32) -> Rect {
    let mut area = plate.bounds();
    if layout == Layout::Marker {
        let radius = marker_radius(px);
        let (x0, y0) = (area.x.min(anchor.x - radius), area.y.min(anchor.y - radius));
        let (x1, y1) = (
            (area.x + area.w).max(anchor.x + radius),
            (area.y + area.h).max(anchor.y + radius),
        );
        area = Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        };
    }
    let pad = PADDING * px as f32;
    Rect {
        x: area.x - pad,
        y: area.y - pad,
        w: area.w + 2.0 * pad,
        h: area.h + 2.0 * pad,
    }
}

/// The labels that are visible and fit, most important first. `measure(text, px)` gives the ink
/// box of a text; more important kinds of label win over less important ones, shorter names over
/// longer ones.
pub fn place<'a>(
    labels: impl IntoIterator<Item = &'a Label>,
    view: &CameraView,
    mode: NameMode,
    scale: f32,
    mut measure: impl FnMut(&str, u32) -> Option<Ink>,
) -> Vec<Placed<'a>> {
    let mut candidates: Vec<(&Label, &str, Vec2)> = labels
        .into_iter()
        .filter(|label| label.kind != LabelKind::Boundary)
        .filter_map(|label| {
            let text = display_name(label, mode)?;
            Some((label, text, project(view, label.anchor?)?))
        })
        .collect();
    candidates.sort_by(|a, b| {
        a.0.kind
            .rank()
            .cmp(&b.0.kind.rank())
            .then(a.1.chars().count().cmp(&b.1.chars().count()))
            .then(a.1.cmp(b.1))
            .then_with(|| {
                let (pa, pb) = (a.0.anchor, b.0.anchor);
                pa.map(|p| p.lon.to_bits())
                    .cmp(&pb.map(|p| p.lon.to_bits()))
            })
    });

    let mut taken: Vec<Rect> = Vec::new();
    let mut placed = Vec::new();
    for (label, text, anchor) in candidates {
        let px = text_pixels(label.kind, scale);
        let Some(ink) = measure(text, px) else {
            continue;
        };
        let layout = layout_of(label.kind);
        let angle = text_angle(view, label, anchor);
        let local_pen = match layout {
            Layout::Marker => Vec2::new(GAP * px as f32 - ink.left, -ink.centre().y),
            Layout::Centered => -ink.centre(),
        };
        let mut plate = Plate {
            origin: Vec2::ZERO,
            angle,
            ink,
        };
        plate.origin = anchor + plate.rotate(local_pen);
        let area = footprint(anchor, layout, &plate, px);
        if taken.iter().any(|other| overlaps(&area, other)) {
            continue;
        }
        taken.push(area);
        placed.push(Placed {
            label,
            text,
            px,
            layout,
            anchor,
            plate,
        });
        if placed.len() == MAX_LABELS {
            break;
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use glam::DVec2;
    use mapcore::camera::Camera;
    use mapcore::earth::RADIUS_M;
    use mapdata::{Names, PlaceClass};

    use super::*;

    const VIEWPORT: DVec2 = DVec2::new(1280.0, 720.0);

    fn label(name: &str, kind: LabelKind, lon: f64, lat: f64) -> Label {
        Label {
            kind,
            names: Names {
                local: name.to_owned(),
                english: Some(format!("{name}-en")),
            },
            anchor: Some(LonLat { lon, lat }),
            along: None,
            outline: Vec::new(),
        }
    }

    fn place_label(name: &str, class: PlaceClass, lon: f64, lat: f64) -> Label {
        label(name, LabelKind::Place(class), lon, lat)
    }

    fn view(map: bool, altitude: f64) -> CameraView {
        let mut camera = Camera::default();
        camera.look_at(35.68_f64.to_radians(), 139.76_f64.to_radians(), altitude);
        camera.set_map_mode(map);
        camera.view(VIEWPORT)
    }

    /// Every character is 0.6 em wide and 0.7 em tall, sitting on the baseline.
    fn measure(text: &str, px: u32) -> Option<Ink> {
        let size = px as f32;
        (!text.is_empty()).then(|| Ink {
            left: 0.0,
            top: -0.7 * size,
            right: text.chars().count() as f32 * 0.6 * size,
            bottom: 0.0,
        })
    }

    #[test]
    fn the_point_below_the_camera_is_at_the_screen_centre_in_both_views() {
        for map in [false, true] {
            let at = project(
                &view(map, 5_000.0),
                LonLat {
                    lon: 139.76,
                    lat: 35.68,
                },
            )
            .unwrap();
            assert!(
                (at.x - 640.0).abs() < 1.0 && (at.y - 360.0).abs() < 1.0,
                "{map}: {at:?}"
            );
        }
    }

    #[test]
    fn north_is_up_and_east_is_right() {
        for map in [false, true] {
            let v = view(map, 20_000.0);
            let centre = project(
                &v,
                LonLat {
                    lon: 139.76,
                    lat: 35.68,
                },
            )
            .unwrap();
            let north = project(
                &v,
                LonLat {
                    lon: 139.76,
                    lat: 35.70,
                },
            )
            .unwrap();
            let east = project(
                &v,
                LonLat {
                    lon: 139.78,
                    lat: 35.68,
                },
            )
            .unwrap();
            assert!(north.y < centre.y, "{map}");
            assert!(east.x > centre.x, "{map}");
        }
    }

    #[test]
    fn the_far_side_of_the_globe_and_far_away_places_are_not_projected() {
        let globe = view(false, 20_000.0);
        assert_eq!(
            project(
                &globe,
                LonLat {
                    lon: -40.0,
                    lat: -35.0
                }
            ),
            None
        );
        let map = view(true, 5_000.0);
        assert_eq!(
            project(
                &map,
                LonLat {
                    lon: 100.0,
                    lat: 10.0
                }
            ),
            None
        );
    }

    #[test]
    fn the_scale_matches_the_scale_bar_on_the_map() {
        let v = view(true, 3_000.0);
        let dlon = (1000.0 / (RADIUS_M * 35.68_f64.to_radians().cos())).to_degrees();
        let a = project(
            &v,
            LonLat {
                lon: 139.76,
                lat: 35.68,
            },
        )
        .unwrap();
        let b = project(
            &v,
            LonLat {
                lon: 139.76 + dlon,
                lat: 35.68,
            },
        )
        .unwrap();
        let expected = 1000.0 / 35.68_f64.to_radians().cos() / v.meters_per_pixel;
        assert!(
            (f64::from(b.x - a.x) - expected).abs() < 0.5,
            "{} vs {expected}",
            b.x - a.x
        );
    }

    #[test]
    fn names_follow_the_mode() {
        let l = place_label("東京", PlaceClass::City, 0.0, 0.0);
        assert_eq!(display_name(&l, NameMode::Off), None);
        assert_eq!(display_name(&l, NameMode::Local), Some("東京"));
        assert_eq!(display_name(&l, NameMode::English), Some("東京-en"));
        let mut without = l;
        without.names.english = None;
        assert_eq!(display_name(&without, NameMode::English), Some("東京"));
    }

    #[test]
    fn bigger_things_get_bigger_text() {
        let size = |kind| text_pixels(kind, 2.0);
        assert!(
            size(LabelKind::Place(PlaceClass::Country)) > size(LabelKind::Place(PlaceClass::City))
        );
        assert!(
            size(LabelKind::Place(PlaceClass::City)) > size(LabelKind::Place(PlaceClass::Locality))
        );
        assert!(
            size(LabelKind::Road(RoadClass::Motorway))
                > size(LabelKind::Road(RoadClass::Residential))
        );
        assert_eq!(
            text_pixels(LabelKind::Place(PlaceClass::City), 4.0),
            2 * size(LabelKind::Place(PlaceClass::City))
        );
    }

    #[test]
    fn the_plate_is_the_ink_plus_exactly_one_pixel() {
        let plate = Plate {
            origin: Vec2::new(100.0, 200.0),
            angle: 0.0,
            ink: Ink {
                left: 2.0,
                top: -10.0,
                right: 52.0,
                bottom: 4.0,
            },
        };
        let [a, b, c, d] = plate.corners();
        assert_eq!(a, Vec2::new(101.0, 189.0));
        assert_eq!(b, Vec2::new(153.0, 189.0));
        assert_eq!(c, Vec2::new(153.0, 205.0));
        assert_eq!(d, Vec2::new(101.0, 205.0));
        let bounds = plate.bounds();
        assert_eq!(
            (bounds.x, bounds.y, bounds.w, bounds.h),
            (101.0, 189.0, 52.0, 16.0)
        );
    }

    #[test]
    fn a_turned_plate_keeps_its_shape_and_is_hit_where_it_is() {
        let plate = Plate {
            origin: Vec2::new(300.0, 300.0),
            angle: std::f32::consts::FRAC_PI_2,
            ink: Ink {
                left: 0.0,
                top: -5.0,
                right: 40.0,
                bottom: 5.0,
            },
        };
        let [a, b, c, _] = plate.corners();
        assert!(
            ((b - a).length() - 42.0).abs() < 1e-4,
            "length along the text"
        );
        assert!(((c - b).length() - 12.0).abs() < 1e-4, "height of the text");
        // the text runs downwards on the screen
        assert!(plate.contains(Vec2::new(300.0, 320.0)));
        assert!(!plate.contains(Vec2::new(320.0, 300.0)));
        assert!(!plate.contains(Vec2::new(300.0, 400.0)));
    }

    #[test]
    fn lines_are_turned_along_the_road_and_never_upside_down() {
        let v = view(true, 3_000.0);
        let mut road = label("Road", LabelKind::Road(RoadClass::Primary), 139.76, 35.68);
        let anchor = project(&v, road.anchor.unwrap()).unwrap();
        for (along, expected) in [
            ((139.77, 35.68), 0.0),                          // east
            ((139.76, 35.69), -std::f32::consts::FRAC_PI_2), // north: up the screen
            ((139.75, 35.68), 0.0),                          // west reads left to right too
            ((139.76, 35.67), -std::f32::consts::FRAC_PI_2), // south, flipped to stay upright
        ] {
            road.along = Some(LonLat {
                lon: along.0,
                lat: along.1,
            });
            let angle = text_angle(&v, &road, anchor);
            assert!((angle - expected).abs() < 0.05, "{along:?}: {angle}");
            assert!(angle.abs() <= std::f32::consts::FRAC_PI_2 + 1e-6);
        }
        road.kind = LabelKind::Park;
        assert!(
            text_angle(&v, &road, anchor).abs() < f32::EPSILON,
            "parks are horizontal"
        );
    }

    #[test]
    fn the_more_important_of_two_overlapping_labels_wins() {
        let v = view(true, 5_000.0);
        let village = place_label("Village", PlaceClass::Village, 139.760, 35.680);
        let city = place_label("City", PlaceClass::City, 139.7601, 35.6801);
        let placed = place([&village, &city], &v, NameMode::Local, 2.0, measure);
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].text, "City");
    }

    #[test]
    fn a_place_wins_over_a_road_at_the_same_spot() {
        let v = view(true, 5_000.0);
        let road = label("Road", LabelKind::Road(RoadClass::Motorway), 139.76, 35.68);
        let town = place_label("Town", PlaceClass::Town, 139.76, 35.68);
        let placed = place([&road, &town], &v, NameMode::Local, 2.0, measure);
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].label.kind, LabelKind::Place(PlaceClass::Town));
    }

    #[test]
    fn distant_labels_both_fit_and_boundaries_are_never_placed() {
        let v = view(true, 5_000.0);
        let a = place_label("A", PlaceClass::Town, 139.75, 35.68);
        let b = place_label("B", PlaceClass::Town, 139.77, 35.68);
        let mut boundary = label("Ward", LabelKind::Boundary, 139.76, 35.69);
        boundary.anchor = None;
        assert_eq!(
            place([&a, &b, &boundary], &v, NameMode::Local, 2.0, measure).len(),
            2
        );
    }

    #[test]
    fn places_keep_their_text_right_of_the_marker_and_other_labels_are_centred() {
        let v = view(true, 5_000.0);
        let town = place_label("Town", PlaceClass::Town, 139.76, 35.68);
        let placed = &place([&town], &v, NameMode::Local, 2.0, measure)[0];
        assert_eq!(placed.layout, Layout::Marker);
        let corners = placed.plate.corners();
        assert!(
            corners[0].x > placed.anchor.x,
            "the plate starts right of the marker"
        );
        let lake = label("Lake", LabelKind::Lake, 139.76, 35.68);
        let placed = &place([&lake], &v, NameMode::Local, 2.0, measure)[0];
        let centre = placed.plate.bounds();
        assert!(
            (centre.x + centre.w / 2.0 - placed.anchor.x).abs() < 1.0,
            "centred on the anchor"
        );
        assert!((centre.y + centre.h / 2.0 - placed.anchor.y).abs() < 1.0);
    }

    #[test]
    fn names_off_places_nothing_and_the_result_is_deterministic() {
        let v = view(true, 5_000.0);
        let labels: Vec<Label> = (0..20)
            .map(|i| {
                place_label(
                    &format!("P{i}"),
                    PlaceClass::Village,
                    139.74 + f64::from(i) * 0.002,
                    35.68,
                )
            })
            .collect();
        assert_eq!(place(&labels, &v, NameMode::Off, 2.0, measure), []);
        let first = place(&labels, &v, NameMode::Local, 2.0, measure);
        let second = place(labels.iter().rev(), &v, NameMode::Local, 2.0, measure);
        assert_eq!(first, second, "the input order does not matter");
    }

    #[test]
    fn the_marker_radius_has_a_minimum() {
        assert!(marker_radius(1) >= 1.5);
        assert!(marker_radius(40) > marker_radius(20));
    }
}
