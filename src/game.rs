//! The game state and what the player's input does to it. No window here: the window backend only
//! forwards mouse and keyboard events and paints what `draw` returns. That keeps all of this
//! testable.

use crate::draw::{self, DrawList};
use crate::geom::{Bounds, Point};
use crate::info;
use crate::select::{self, Selection};
use crate::ui;
use crate::view::View;
use crate::world::{AreaLevel, World};

/// How far the mouse may move between press and release and still be a click.
const CLICK_SLOP_PX: f32 = 4.0;
/// How far from a line or a point a click still hits it.
const PICK_TOLERANCE_PX: f32 = 4.0;
/// The map zooms by this factor per wheel notch.
const ZOOM_PER_NOTCH: f32 = 1.2;
const MAX_SEARCH_RESULTS: usize = 8;
/// A map fitted into a region fills this share of it.
const FIT_FILL: f32 = 0.95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Escape,
    Backspace,
    Up,
    Down,
    Left,
    Right,
}

/// A mouse button that is held down.
struct Drag {
    button: Button,
    shift: bool,
    start: Point,
    start_world: Point,
}

pub struct Game {
    world: World,
    view: View,
    selection: Selection,
    cursor: Point,
    drag: Option<Drag>,
    /// The text typed so far while the search box is open.
    search: Option<String>,
    fps: u32,
    show_fps: bool,
    /// Pick things of the smallest kind (streets, buildings) at every zoom, for editors.
    fine_picking: bool,
    show_labels: bool,
    dirty: bool,
}

impl Game {
    pub fn new(world: World, width_px: f32, height_px: f32) -> Self {
        let view = View::fit(world.bounds, width_px, height_px);
        Self {
            world,
            view,
            selection: Selection::default(),
            cursor: Point::default(),
            drag: None,
            search: None,
            fps: 0,
            show_fps: true,
            fine_picking: false,
            show_labels: true,
            dirty: true,
        }
    }

    /// The frame rate to show. It does not ask for a new picture (it shows with the next one).
    pub fn set_fps(&mut self, fps: u32) {
        self.fps = fps;
    }

    /// Whether the frame rate counter is drawn.
    pub fn set_show_fps(&mut self, show: bool) {
        self.show_fps = show;
        self.dirty = true;
    }

    /// Whether the names of areas are written on the map.
    pub fn set_show_labels(&mut self, show: bool) {
        self.show_labels = show;
        self.dirty = true;
    }

    /// Whether the smallest things can be picked at every zoom.
    pub fn set_fine_picking(&mut self, on: bool) {
        self.fine_picking = on;
    }

    /// Replaces the world (nothing is selected afterwards) and shows all of it in `region` of the screen.
    pub fn replace_world(&mut self, world: World, region: Bounds) {
        self.view.limits = world.bounds;
        self.world = world;
        self.selection.clear();
        self.fit_to(region);
    }

    /// Zooms and moves so that the whole map is seen in `region` of the screen.
    pub fn fit_to(&mut self, region: Bounds) {
        let bounds = self.world.bounds;
        let scale = (region.width() / bounds.width()).min(region.height() / bounds.height()) * FIT_FILL;
        let screen_middle = Point::new(self.view.width_px / 2.0, self.view.height_px / 2.0);
        self.view.scale = scale;
        // The middle of the map is to lie in the middle of the region.
        self.view.center = Point::new(
            bounds.center().x + (screen_middle.x - region.center().x) / scale,
            bounds.center().y + (screen_middle.y - region.center().y) / scale,
        );
        self.dirty = true;
    }

    pub fn show_fps(&self) -> bool {
        self.show_fps
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    /// True once after something changed that needs a new picture.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn resize(&mut self, width_px: f32, height_px: f32) {
        self.view.width_px = width_px;
        self.view.height_px = height_px;
        self.dirty = true;
    }

    /// Centres and zooms the map on `area`.
    pub fn show(&mut self, area: Bounds) {
        self.view.show(area);
        self.dirty = true;
    }

    pub fn cursor_moved(&mut self, position: Point) {
        let delta = Point::new(position.x - self.cursor.x, position.y - self.cursor.y);
        self.cursor = position;
        if let Some(drag) = &self.drag {
            if drag.button == Button::Middle || !drag.shift {
                self.view.pan(delta.x, delta.y);
            }
            self.dirty = true;
        }
    }

    pub fn button(&mut self, button: Button, pressed: bool, shift: bool) {
        if pressed {
            self.drag = Some(Drag { button, shift, start: self.cursor, start_world: self.view.to_world(self.cursor) });
        } else if let Some(drag) = self.drag.take().filter(|d| d.button == button) {
            self.finish_drag(&drag);
            self.dirty = true;
        }
    }

    pub fn wheel(&mut self, notches: f32) {
        self.view.zoom_at(self.cursor, ZOOM_PER_NOTCH.powf(notches));
        self.dirty = true;
    }

    /// Typed characters: they fill the search box, and `/` opens it.
    pub fn text(&mut self, text: &str) {
        let printable = text.chars().filter(|c| !c.is_control());
        match &mut self.search {
            Some(query) => query.extend(printable),
            None if text == "/" => self.search = Some(String::new()),
            None => return,
        }
        self.dirty = true;
    }

    pub fn key(&mut self, key: Key) {
        match (key, &mut self.search) {
            (Key::Backspace, Some(query)) => {
                query.pop();
            }
            (Key::Escape, Some(_)) => self.search = None,
            (Key::Escape, None) => self.selection.clear(),
            (Key::Enter, Some(_)) => self.finish_search(),
            _ => return,
        }
        self.dirty = true;
    }

    /// The picture of the whole screen.
    pub fn draw(&self) -> DrawList {
        let mut list = draw::draw_world(&self.world, &self.view);
        list.extend(draw::draw_selection(&self.world, &self.view, &self.selection));
        if self.show_labels {
            list.extend(draw::draw_labels(&self.world, &self.view));
        }
        if let Some(drag) = self.drag.as_ref().filter(|d| d.button == Button::Left && d.shift) {
            list.extend(ui::selection_box(drag.start, self.cursor));
        }
        if self.show_fps {
            list.extend(ui::fps_counter(self.fps, self.view.width_px));
        }
        list.extend(ui::panel(&self.panel_lines(), self.view.width_px, ui::FPS_HEIGHT_PX));
        list
    }

    fn finish_drag(&mut self, drag: &Drag) {
        if drag.button != Button::Left {
            return;
        }
        let level = if self.fine_picking { AreaLevel::Ward } else { self.view.area_level() };
        let moved = drag.start.distance(self.cursor) > CLICK_SLOP_PX;
        if moved && drag.shift {
            let area = Bounds::enclosing(&[drag.start_world, self.view.to_world(self.cursor)]);
            self.selection.add_all(select::pick_in(&self.world, area, level));
        } else if !moved {
            let tolerance_m = PICK_TOLERANCE_PX / self.view.scale;
            match (select::pick(&self.world, drag.start_world, tolerance_m, level), drag.shift) {
                (Some(object), true) => self.selection.toggle(object),
                (Some(object), false) => self.selection.set(object),
                (None, false) => self.selection.clear(),
                (None, true) => {}
            }
        }
    }

    /// Closes the search box; the first match is selected and shown.
    fn finish_search(&mut self) {
        let query = self.search.take().unwrap_or_default();
        if let Some(&found) = select::search(&self.world, &query).first() {
            self.selection.set(found);
            if let Some(shape) = select::shape(&self.world, found) {
                self.view.show(shape.bounds());
            }
        }
    }

    fn panel_lines(&self) -> Vec<String> {
        match &self.search {
            Some(query) => self.search_lines(query),
            None => info::describe(&self.world, &self.selection),
        }
    }

    fn search_lines(&self, query: &str) -> Vec<String> {
        let found = select::search(&self.world, query);
        let mut lines = vec![format!("Search: {query}_")];
        if query.trim().is_empty() {
            lines.push("Type a name, Enter to go".to_string());
        } else if found.is_empty() {
            lines.push("Nothing found".to_string());
        }
        lines.extend(found.iter().take(MAX_SEARCH_RESULTS).map(|&o| info::title(&self.world, o)));
        if found.len() > MAX_SEARCH_RESULTS {
            lines.push(format!("... and {} more", found.len() - MAX_SEARCH_RESULTS));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Item;
    use crate::generate::generate;
    use crate::select::Object;

    fn game() -> Game {
        Game::new(generate(3), 1280.0, 800.0)
    }

    /// A game zoomed so close that buildings are big enough to click.
    fn close_up() -> Game {
        let mut g = game();
        let first = g.world.wards[0].outline.points.clone();
        g.show(Bounds::enclosing(&first));
        g
    }

    fn click_at(g: &mut Game, world_pos: Point, shift: bool) {
        let screen = g.view.to_screen(world_pos);
        g.cursor_moved(screen);
        g.button(Button::Left, true, shift);
        g.button(Button::Left, false, shift);
    }

    fn drag(g: &mut Game, from: Point, to: Point, shift: bool) {
        g.cursor_moved(from);
        g.button(Button::Left, true, shift);
        g.cursor_moved(to);
        g.button(Button::Left, false, shift);
    }

    #[test]
    fn the_names_on_the_map_can_be_switched_off() {
        let mut g = game();
        g.show(Bounds::enclosing(&g.world.wards[0].outline.points));
        let labels = |g: &Game| g.draw().iter().filter(|i| i.role() == crate::theme::Role::Label).count();
        assert!(labels(&g) > 0);
        g.set_show_labels(false);
        assert_eq!(labels(&g), 0);
    }

    #[test]
    fn a_world_can_be_replaced_and_is_fitted_into_a_part_of_the_screen() {
        let mut g = game();
        let region = Bounds::new(400.0, 0.0, 880.0, 800.0);
        let other = crate::generate::generate(9);
        g.replace_world(other.clone(), region);
        assert_eq!(g.world(), &other);
        assert!(g.selection().is_empty());
        let (a, b) = (g.view().to_screen(other.bounds.min), g.view().to_screen(other.bounds.max));
        assert!(a.x >= region.min.x - 1.0 && b.x <= region.max.x + 1.0 && a.y >= -1.0 && b.y <= 801.0);
        assert!(((a.x + b.x) / 2.0 - region.center().x).abs() < 1.0, "centred in the region");
    }

    #[test]
    fn the_frame_rate_counter_can_be_switched_off() {
        let mut g = game();
        g.set_fps(60);
        let has_fps = |g: &Game| g.draw().iter().any(|i| matches!(i, Item::Text { text, .. } if text.starts_with("fps:")));
        assert!(has_fps(&g));
        g.set_show_fps(false);
        assert!(!has_fps(&g));
        assert!(g.take_dirty());
    }

    #[test]
    fn a_click_on_a_building_selects_it() {
        let mut g = close_up();
        let b = g.world.buildings[0].clone();
        click_at(&mut g, b.footprint.center, false);
        assert_eq!(g.selection.iter().copied().collect::<Vec<_>>(), vec![Object::Building(b.id)]);
    }

    #[test]
    fn shift_click_adds_and_removes() {
        let mut g = close_up();
        let (a, b) = (g.world.buildings[0].clone(), g.world.buildings[1].clone());
        click_at(&mut g, a.footprint.center, false);
        click_at(&mut g, b.footprint.center, true);
        assert_eq!(g.selection.len(), 2);
        click_at(&mut g, a.footprint.center, true);
        assert_eq!(g.selection.iter().copied().collect::<Vec<_>>(), vec![Object::Building(b.id)]);
    }

    #[test]
    fn a_click_on_empty_ground_clears_but_shift_click_keeps() {
        let mut g = close_up();
        let b = g.world.buildings[0].clone();
        click_at(&mut g, b.footprint.center, false);
        // Beyond the edge of the map there is nothing to pick.
        let nowhere = Point::new(-60.0, -60.0);
        g.show(Bounds::new(-200.0, -200.0, 400.0, 300.0));
        click_at(&mut g, nowhere, true);
        assert_eq!(g.selection.len(), 1);
        click_at(&mut g, nowhere, false);
        assert!(g.selection.is_empty());
    }

    #[test]
    fn dragging_pans_the_map_and_selects_nothing() {
        let mut g = close_up();
        let before = g.view.center;
        let scale = g.view.scale;
        drag(&mut g, Point::new(300.0, 300.0), Point::new(400.0, 250.0), false);
        assert!((g.view.center.x - (before.x - 100.0 / scale)).abs() < 0.01);
        assert!((g.view.center.y - (before.y + 50.0 / scale)).abs() < 0.01);
        assert!(g.selection.is_empty());
    }

    #[test]
    fn the_middle_button_pans_too() {
        let mut g = close_up();
        let before = g.view.center;
        g.cursor_moved(Point::new(100.0, 100.0));
        g.button(Button::Middle, true, false);
        g.cursor_moved(Point::new(120.0, 100.0));
        g.button(Button::Middle, false, false);
        assert!(g.view.center.x < before.x);
    }

    #[test]
    fn shift_drag_selects_everything_inside_the_box() {
        let mut g = close_up();
        let ward = g.world.wards[0].clone();
        let area = Bounds::enclosing(&ward.outline.points);
        let (from, to) = (g.view.to_screen(area.min), g.view.to_screen(area.max));
        let centre = g.view.center;
        drag(&mut g, Point::new(from.x - 1.0, from.y - 1.0), Point::new(to.x + 1.0, to.y + 1.0), true);
        assert_eq!(g.view.center, centre, "a shift drag must not pan");
        let selected = |id| g.selection.iter().any(|o| *o == Object::Building(id));
        let inside: Vec<_> = g.world.buildings.iter().filter(|b| area.encloses(&Bounds::enclosing(&b.footprint.corners()))).collect();
        assert!(!inside.is_empty());
        assert!(inside.iter().all(|b| selected(b.id)));
        assert!(g.selection.iter().any(|o| *o == Object::Ward(ward.id)));
    }

    #[test]
    fn the_wheel_zooms_towards_the_cursor() {
        let mut g = game();
        let cursor = Point::new(900.0, 200.0);
        g.cursor_moved(cursor);
        let under = g.view.to_world(cursor);
        let scale = g.view.scale;
        g.wheel(2.0);
        assert!(g.view.scale > scale);
        assert!(g.view.to_world(cursor).distance(under) < 0.01);
        g.wheel(-2.0);
        assert!((g.view.scale - scale).abs() < 1e-4);
    }

    #[test]
    fn escape_clears_the_selection() {
        let mut g = close_up();
        let b = g.world.buildings[0].clone();
        click_at(&mut g, b.footprint.center, false);
        g.key(Key::Escape);
        assert!(g.selection.is_empty());
    }

    #[test]
    fn search_finds_a_city_selects_it_and_flies_there() {
        let mut g = game();
        let city = g.world.cities[0].clone();
        g.text("/");
        assert!(g.is_searching());
        g.text(&city.name.to_lowercase());
        assert!(g.draw().iter().any(|i| matches!(i, Item::Text { text, .. } if text.starts_with("Search: "))));
        g.key(Key::Enter);
        assert!(!g.is_searching());
        assert_eq!(g.selection.iter().copied().collect::<Vec<_>>(), vec![Object::City(city.id)]);
        assert!(g.view.visible().contains(Bounds::enclosing(&city.outline.points).center()));
        assert!(g.view.scale > 0.25);
    }

    #[test]
    fn search_can_be_edited_and_cancelled() {
        let mut g = game();
        g.text("/");
        g.text("ab");
        g.key(Key::Backspace);
        assert_eq!(g.search.as_deref(), Some("a"));
        g.key(Key::Escape);
        assert!(!g.is_searching());
        assert!(g.selection.is_empty());
    }

    #[test]
    fn typing_without_the_search_box_does_nothing() {
        let mut g = game();
        g.take_dirty();
        g.text("a");
        g.key(Key::Backspace);
        g.key(Key::Enter);
        assert!(!g.is_searching() && !g.take_dirty());
    }

    #[test]
    fn a_search_without_result_changes_nothing() {
        let mut g = game();
        g.text("/");
        g.text("zzzz");
        assert!(g.draw().iter().any(|i| matches!(i, Item::Text { text, .. } if text == "Nothing found")));
        g.key(Key::Enter);
        assert!(g.selection.is_empty() && !g.is_searching());
    }

    #[test]
    fn the_panel_shows_the_selection() {
        let mut g = close_up();
        let b = g.world.buildings[0].clone();
        assert!(!g.draw().iter().any(|i| matches!(i, Item::Text { role: crate::theme::Role::PanelText, .. })));
        click_at(&mut g, b.footprint.center, false);
        assert!(g.draw().iter().any(|i| matches!(i, Item::Text { text, .. } if text.starts_with("Building: "))));
    }

    #[test]
    fn the_selection_box_is_drawn_while_dragging() {
        let mut g = close_up();
        g.cursor_moved(Point::new(100.0, 100.0));
        g.button(Button::Left, true, true);
        g.cursor_moved(Point::new(200.0, 180.0));
        let has_box = |g: &Game| g.draw().iter().any(|i| matches!(i, Item::Fill { role: crate::theme::Role::SelectionBox, .. }));
        assert!(has_box(&g));
        g.button(Button::Left, false, true);
        assert!(!has_box(&g));
    }

    #[test]
    fn only_changes_ask_for_a_new_picture() {
        let mut g = game();
        assert!(g.take_dirty());
        assert!(!g.take_dirty());
        g.cursor_moved(Point::new(10.0, 10.0));
        assert!(!g.take_dirty(), "moving the mouse alone changes nothing");
        g.wheel(1.0);
        assert!(g.take_dirty());
        g.resize(800.0, 600.0);
        assert!(g.take_dirty());
    }
}
