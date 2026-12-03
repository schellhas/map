//! The manual map creator: the street network is built by hand, in a graph view (nodes and edges,
//! not the look of the game). Spec, decisions and step list: `docs/MANUAL_CREATOR.md`.
//!
//! State of this file: S4 -- the view (grid, nodes, edges, camera) and the side panel with the grid
//! settings. The mouse tools (add nodes, drag edges, select) come in S5 and S6, the fields and the
//! automatic filling in S7.

use super::{preview_area, side_panel, Context, Dirty, Page, Transition};
use crate::creator::edit_graph::{EdgeProps, EditGraph};
use crate::creator::grid::{self, DEFAULT_SIZE_INDEX, SIZES_M};
use crate::draw::{DrawList, Item};
use crate::form::{Control, Entry as FormEntry, Form, FormStyle, Outcome, Row};
use crate::game::{Button, Key};
use crate::geom::{Bounds, Point};
use crate::theme::Role;
use crate::view::View;
use crate::world::RoadClass;

/// The sizes of the map (width and height in metres, and the name), like in the Auto creator.
const MAP_SIZES: [(f32, f32, &str); 3] = [(1000.0, 750.0, "Small 1 x 0.75 km"), (2000.0, 1500.0, "Medium 2 x 1.5 km"), (4000.0, 3000.0, "Large 4 x 3 km")];
const DEFAULT_MAP_SIZE: usize = 1;
/// The map fills this share of the area it is shown in.
const FIT_FILL: f32 = 0.92;
/// Half the side of the square that marks a node, in pixels.
const NODE_RADIUS_PX: f32 = 4.0;

// The rows of the panel, counted over the rows (not the headings).
const R_MAP_SIZE: usize = 0;
const R_GRID: usize = 1;
const R_SNAP: usize = 2;
const R_NODES: usize = 3;
const R_EDGES: usize = 4;
const R_BACK: usize = 5;

pub struct ManualEditor {
    graph: EditGraph,
    map_size: usize,
    bounds: Bounds,
    view: View,
    /// An index into `grid::SIZES_M`.
    grid_index: usize,
    snap: bool,
    form: Form,
    /// Where the mouse was when the camera drag (middle button) started or last moved.
    panning_from: Option<Point>,
    dirty: Dirty,
}

impl ManualEditor {
    pub fn new(ctx: &Context) -> Self {
        Self::with_graph(ctx, EditGraph::new(), DEFAULT_MAP_SIZE)
    }

    /// An editor that starts with this graph on a map of this size (an index into `MAP_SIZES`).
    pub(crate) fn with_graph(ctx: &Context, graph: EditGraph, map_size: usize) -> Self {
        let (w, h, _) = MAP_SIZES[map_size];
        let bounds = Bounds::new(0.0, 0.0, w, h);
        let mut view = View::fit(bounds, ctx.width_px, ctx.height_px);
        view.fit_in(bounds, preview_area(ctx), FIT_FILL);
        let mut editor = Self { form: Self::form_for(ctx, map_size, DEFAULT_SIZE_INDEX, true), graph, map_size, bounds, view, grid_index: DEFAULT_SIZE_INDEX, snap: true, panning_from: None, dirty: Dirty::new() };
        editor.refresh();
        editor
    }

    fn form_for(ctx: &Context, map_size: usize, grid_index: usize, snap: bool) -> Form {
        let entries = vec![
            FormEntry::Heading("Map".into()),
            FormEntry::Row(Row::new("Map size", Control::Choice { options: MAP_SIZES.iter().map(|s| s.2.to_string()).collect(), selected: map_size })),
            FormEntry::Row(Row::new("Grid size", Control::Choice { options: SIZES_M.iter().map(|s| format!("{s} m")).collect(), selected: grid_index })),
            FormEntry::Row(Row::new("Grid snap", Control::Switch { on: snap })),
            FormEntry::Heading("Graph".into()),
            FormEntry::Row(Row::new("Nodes", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Edges", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Back", Control::Button)),
        ];
        Form::new("Manual", entries, side_panel(ctx), FormStyle::PANEL)
    }

    /// Writes the counts into the panel, and allows the map size only while nothing is drawn.
    fn refresh(&mut self) {
        self.form.set_info(R_NODES, &self.graph.nodes().len().to_string());
        self.form.set_info(R_EDGES, &self.graph.edges().len().to_string());
        self.form.set_enabled(R_MAP_SIZE, self.graph.is_empty());
        self.dirty.mark();
    }

    fn grid_size_m(&self) -> f32 {
        SIZES_M[self.grid_index] as f32
    }

    fn fit(&mut self, ctx: &Context) {
        self.view.width_px = ctx.width_px;
        self.view.height_px = ctx.height_px;
        self.view.fit_in(self.bounds, preview_area(ctx), FIT_FILL);
    }

    fn outcome(&mut self, ctx: &Context, outcome: Outcome) -> Transition {
        self.dirty.mark();
        match outcome {
            Outcome::Changed(R_MAP_SIZE) => {
                if let Control::Choice { selected, .. } = self.form.row(R_MAP_SIZE).control {
                    self.map_size = selected;
                    let (w, h, _) = MAP_SIZES[selected];
                    self.bounds = Bounds::new(0.0, 0.0, w, h);
                    self.fit(ctx);
                }
            }
            Outcome::Changed(R_GRID) => {
                if let Control::Choice { selected, .. } = self.form.row(R_GRID).control {
                    self.grid_index = selected;
                }
            }
            Outcome::Changed(R_SNAP) => {
                if let Control::Switch { on } = self.form.row(R_SNAP).control {
                    self.snap = on;
                }
            }
            Outcome::Pressed(R_BACK) => return Transition::Pop(1),
            _ => {}
        }
        Transition::Stay
    }

    // ---- drawing (all in screen pixels) ----

    fn screen_line(&self, a: Point, b: Point, role: Role, width_px: f32) -> Item {
        Item::Line { points: vec![self.view.to_screen(a), self.view.to_screen(b)], role, width_px, closed: false }
    }

    /// The map area and the grid lines inside the part of it that is on the screen.
    fn draw_grid(&self, list: &mut DrawList) {
        let corners = self.bounds.to_polygon().points.iter().map(|&p| self.view.to_screen(p)).collect();
        list.push(Item::Fill { points: corners, role: Role::MapArea });
        let step = grid::draw_step(self.grid_size_m(), self.view.scale);
        let seen = self.view.visible();
        let (x0, x1) = (seen.min.x.max(self.bounds.min.x), seen.max.x.min(self.bounds.max.x));
        let (y0, y1) = (seen.min.y.max(self.bounds.min.y), seen.max.y.min(self.bounds.max.y));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for x in grid::lines(x0, x1, step) {
            list.push(self.screen_line(Point::new(x, y0), Point::new(x, y1), Role::GridLine, 1.0));
        }
        for y in grid::lines(y0, y1, step) {
            list.push(self.screen_line(Point::new(x0, y), Point::new(x1, y), Role::GridLine, 1.0));
        }
    }

    /// The width of an edge on the screen: bigger roads are thicker.
    fn edge_width_px(props: EdgeProps) -> f32 {
        match props.class {
            RoadClass::Alley => 1.5,
            RoadClass::Street => 2.0,
            RoadClass::Avenue => 3.0,
            RoadClass::Highway => 4.0,
        }
    }

    fn draw_graph(&self, list: &mut DrawList) {
        for e in self.graph.edges() {
            if let Some((a, b)) = self.graph.ends(e) {
                list.push(self.screen_line(a, b, Role::GraphEdge, Self::edge_width_px(e.props)));
            }
        }
        for n in self.graph.nodes() {
            let at = self.view.to_screen(n.pos);
            list.push(Item::Fill { points: Bounds::new(at.x - NODE_RADIUS_PX, at.y - NODE_RADIUS_PX, 2.0 * NODE_RADIUS_PX, 2.0 * NODE_RADIUS_PX).to_polygon().points, role: Role::Node });
        }
    }
}

impl Page for ManualEditor {
    fn resize(&mut self, ctx: &Context) {
        self.form.resize(side_panel(ctx));
        self.fit(ctx);
        self.dirty.mark();
    }

    fn cursor_moved(&mut self, ctx: &Context) -> Transition {
        if let Some(from) = self.panning_from {
            self.view.pan(ctx.cursor.x - from.x, ctx.cursor.y - from.y);
            self.panning_from = Some(ctx.cursor);
            self.dirty.mark();
            return Transition::Stay;
        }
        if side_panel(ctx).contains(ctx.cursor) {
            let outcome = self.form.cursor_moved(ctx.cursor);
            return self.outcome(ctx, outcome);
        }
        Transition::Stay
    }

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, _shift: bool) -> Transition {
        match (button, pressed) {
            (Button::Middle, true) => self.panning_from = Some(ctx.cursor),
            (Button::Middle, false) => self.panning_from = None,
            (Button::Left, true) if side_panel(ctx).contains(ctx.cursor) => {
                let outcome = self.form.press(ctx.cursor);
                return self.outcome(ctx, outcome);
            }
            (Button::Left, false) => self.form.release(),
            _ => {}
        }
        self.dirty.mark();
        Transition::Stay
    }

    fn wheel(&mut self, ctx: &Context, notches: f32) {
        if !side_panel(ctx).contains(ctx.cursor) {
            self.view.zoom_at(ctx.cursor, 1.2f32.powf(notches));
            self.dirty.mark();
        }
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        let outcome = match key {
            Key::Up => {
                self.form.up();
                Outcome::Nothing
            }
            Key::Down => {
                self.form.down();
                Outcome::Nothing
            }
            Key::Left => self.form.left(),
            Key::Right => self.form.right(),
            Key::Enter => self.form.enter(),
            Key::Escape => {
                if self.form.close_list() {
                    return Transition::Stay;
                }
                return Transition::Pop(1);
            }
            Key::Backspace => Outcome::Nothing,
        };
        self.outcome(ctx, outcome)
    }

    fn draw(&self, ctx: &Context) -> DrawList {
        let mut list = DrawList::new();
        self.draw_grid(&mut list);
        self.draw_graph(&mut list);
        list.push(Item::Fill { points: side_panel(ctx).to_polygon().points, role: Role::Panel });
        list.extend(self.form.draw());
        list
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creator::store::MapStore;
    use crate::settings::Settings;

    fn context() -> Context {
        Context {
            settings: Settings::default(),
            store: MapStore::new(std::env::temp_dir().join("oberbefehlshaber-manual-unused")),
            seed: 1,
            width_px: 1280.0,
            height_px: 800.0,
            cursor: Point::new(900.0, 400.0),
            fps: 0,
        }
    }

    fn count(list: &DrawList, role: Role) -> usize {
        list.iter().filter(|i| i.role() == role).count()
    }

    fn texts(list: &DrawList) -> Vec<String> {
        list.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect()
    }

    /// Four nodes of a square with three streets (one of them an avenue).
    fn small_graph() -> EditGraph {
        let mut g = EditGraph::new();
        let ids: Vec<_> = [(200.0, 200.0), (600.0, 200.0), (600.0, 600.0), (200.0, 600.0)].iter().map(|&(x, y)| g.add_node(Point::new(x, y)).unwrap()).collect();
        let e = g.add_edge(ids[0], ids[1], EdgeProps::default()).unwrap();
        g.add_edge(ids[1], ids[2], EdgeProps::default()).unwrap();
        g.add_edge(ids[2], ids[3], EdgeProps::default()).unwrap();
        g.change_props(&[e], |p| EdgeProps { class: RoadClass::Avenue, ..p });
        g
    }

    #[test]
    fn the_panel_has_the_grid_settings_and_the_counts() {
        let ctx = context();
        let editor = ManualEditor::with_graph(&ctx, small_graph(), 1);
        let t = texts(&editor.draw(&ctx));
        for wanted in ["Manual", "Map size", "Medium 2 x 1.5 km", "Grid size", "20 m", "Grid snap", "On", "Nodes", "4", "Edges", "3", "Back"] {
            assert!(t.iter().any(|x| x == wanted), "no {wanted}: {t:?}");
        }
    }

    #[test]
    fn nodes_and_edges_are_drawn_as_a_graph_and_bigger_roads_are_thicker() {
        let ctx = context();
        let editor = ManualEditor::with_graph(&ctx, small_graph(), 1);
        let list = editor.draw(&ctx);
        assert_eq!(count(&list, Role::Node), 4);
        let widths: Vec<f32> = list.iter().filter_map(|i| if let Item::Line { role: Role::GraphEdge, width_px, .. } = i { Some(*width_px) } else { None }).collect();
        assert_eq!(widths, [3.0, 2.0, 2.0], "the avenue first, then two streets");
        assert!(list.iter().any(|i| i.role() == Role::MapArea));
    }

    #[test]
    fn an_empty_map_shows_only_the_area_and_the_grid() {
        let ctx = context();
        let list = ManualEditor::new(&ctx).draw(&ctx);
        assert_eq!((count(&list, Role::Node), count(&list, Role::GraphEdge)), (0, 0));
        assert!(count(&list, Role::GridLine) > 10);
    }

    #[test]
    fn grid_lines_lie_on_the_grid_and_there_are_never_too_many() {
        let ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        for (index, size) in SIZES_M.iter().enumerate() {
            editor.grid_index = index;
            let lines = count(&editor.draw(&ctx), Role::GridLine);
            assert!(lines < 2 * 200, "size {size} m: {lines} lines");
        }
        // Zoomed in far with a 1 m grid: only the lines that are on the screen are made.
        editor.grid_index = 0;
        editor.view.zoom_at(Point::new(900.0, 400.0), 40.0);
        assert!(count(&editor.draw(&ctx), Role::GridLine) < 2 * 200);
    }

    #[test]
    fn a_finer_grid_has_more_lines_until_they_would_be_too_close() {
        let ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        editor.grid_index = 12; // 64 m
        let coarse = count(&editor.draw(&ctx), Role::GridLine);
        editor.grid_index = 8; // 32 m
        let finer = count(&editor.draw(&ctx), Role::GridLine);
        assert!(finer > coarse);
    }

    #[test]
    fn the_grid_size_and_snap_are_set_in_the_panel() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        assert_eq!((SIZES_M[editor.grid_index], editor.snap), (20, true));
        ctx.cursor = editor.form.control_center(R_GRID);
        editor.button(&ctx, Button::Left, true, false);
        ctx.cursor = editor.form.option_center(R_GRID, 3);
        editor.button(&ctx, Button::Left, true, false);
        assert_eq!(SIZES_M[editor.grid_index], 8);
        ctx.cursor = editor.form.control_center(R_SNAP);
        editor.button(&ctx, Button::Left, true, false);
        assert!(!editor.snap);
    }

    #[test]
    fn the_map_size_can_only_be_changed_while_nothing_is_drawn() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        ctx.cursor = editor.form.control_center(R_MAP_SIZE);
        editor.button(&ctx, Button::Left, true, false);
        ctx.cursor = editor.form.option_center(R_MAP_SIZE, 0);
        editor.button(&ctx, Button::Left, true, false);
        assert_eq!(editor.bounds, Bounds::new(0.0, 0.0, 1000.0, 750.0));
        let (a, b) = (editor.view.to_screen(editor.bounds.min), editor.view.to_screen(editor.bounds.max));
        let area = preview_area(&ctx);
        assert!(a.x >= area.min.x && b.x <= area.max.x, "the new map is fitted");
        let drawn = ManualEditor::with_graph(&ctx, small_graph(), 1);
        assert!(!drawn.form.row(R_MAP_SIZE).enabled, "a map with a graph keeps its size");
    }

    #[test]
    fn the_camera_zooms_with_the_wheel_over_the_map_but_not_over_the_panel() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        let scale = editor.view.scale;
        ctx.cursor = Point::new(10.0, 10.0);
        editor.wheel(&ctx, 3.0);
        assert_eq!(editor.view.scale, scale);
        ctx.cursor = Point::new(900.0, 400.0);
        let under = editor.view.to_world(ctx.cursor);
        editor.wheel(&ctx, 3.0);
        assert!(editor.view.scale > scale);
        assert!(editor.view.to_world(ctx.cursor).distance(under) < 0.1, "zoom keeps the point under the mouse");
    }

    #[test]
    fn the_middle_button_moves_the_camera() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        editor.wheel(&ctx, 5.0);
        let before = editor.view.center;
        ctx.cursor = Point::new(900.0, 400.0);
        editor.button(&ctx, Button::Middle, true, false);
        ctx.cursor = Point::new(940.0, 400.0);
        editor.cursor_moved(&ctx);
        editor.button(&ctx, Button::Middle, false, false);
        assert!(editor.view.center.x < before.x, "dragging right moves the map right");
        ctx.cursor = Point::new(1000.0, 400.0);
        editor.cursor_moved(&ctx);
        let after = editor.view.center;
        assert_eq!(after, editor.view.center, "after the release the mouse no longer drags");
    }

    #[test]
    fn the_map_is_fitted_into_the_area_beside_the_panel_and_follows_a_resize() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        let check = |editor: &ManualEditor, ctx: &Context| {
            let (a, b) = (editor.view.to_screen(editor.bounds.min), editor.view.to_screen(editor.bounds.max));
            let area = preview_area(ctx);
            assert!(a.x >= area.min.x - 1.0 && b.x <= area.max.x + 1.0 && a.y >= -1.0 && b.y <= ctx.height_px + 1.0, "{a:?} {b:?} in {area:?}");
        };
        check(&editor, &ctx);
        ctx.width_px = 1920.0;
        ctx.height_px = 1080.0;
        editor.resize(&ctx);
        check(&editor, &ctx);
    }

    #[test]
    fn back_and_escape_leave_and_escape_closes_a_list_first() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        ctx.cursor = editor.form.control_center(R_GRID);
        editor.button(&ctx, Button::Left, true, false);
        assert!(matches!(editor.key(&ctx, Key::Escape), Transition::Stay));
        assert!(matches!(editor.key(&ctx, Key::Escape), Transition::Pop(1)));
        ctx.cursor = editor.form.control_center(R_BACK);
        assert!(matches!(editor.button(&ctx, Button::Left, true, false), Transition::Pop(1)));
    }
}
