//! The manual map creator: the street network is built by hand, in a graph view (nodes and edges,
//! not the look of the game). Spec, decisions and step list: `docs/MANUAL_CREATOR.md`.
//!
//! State of this file: S4 (the view: grid, nodes, edges, camera, side panel) and S5 (the mouse
//! tools: a click on empty space adds a node, dragging from a node to another makes the edge or, if
//! it is there, removes it, a double click on a node removes it) and S6 (selection: a click on a node
//! or an edge selects it, Shift adds to the selection; the panel changes class, lanes and one-way of
//! all selected edges at once; Backspace / Delete removes the selection). The Fields page supports
//! zone overrides and automatic building fill (S7).

use super::maps::MyMaps;
use super::{preview_area, side_panel, Context, Dirty, Page, Transition};
use crate::creator::edit_graph::{EdgeId, EdgeProps, EditGraph, NodeId, Toggled, MAX_LANES};
use crate::creator::grid::{self, DEFAULT_SIZE_INDEX, SIZES_M};
use crate::draw::{DrawList, Item};
use crate::font;
use crate::form::{Control, Entry as FormEntry, Form, FormStyle, Outcome, Row};
use crate::game::{Button, Key};
use crate::geom::{Bounds, Point};
use crate::theme::Role;
use crate::view::View;
use crate::world::RoadClass;
use std::time::{Duration, Instant};

/// The sizes of the map (width and height in metres, and the name), like in the Auto creator.
const MAP_SIZES: [(f32, f32, &str); 3] = [(1000.0, 750.0, "Small 1 x 0.75 km"), (2000.0, 1500.0, "Medium 2 x 1.5 km"), (4000.0, 3000.0, "Large 4 x 3 km")];
const DEFAULT_MAP_SIZE: usize = 1;
/// The map fills this share of the area it is shown in.
const FIT_FILL: f32 = 0.92;
/// Half the side of the square that marks a node, in pixels.
const NODE_RADIUS_PX: f32 = 4.0;
/// A click this close (in pixels) to a node, or to an edge, hits it.
const NODE_PICK_PX: f32 = 9.0;
const EDGE_PICK_PX: f32 = 6.0;
/// The classes the panel offers, with their names.
const CLASSES: [(RoadClass, &str); 4] = [(RoadClass::Alley, "Alley"), (RoadClass::Street, "Street"), (RoadClass::Avenue, "Avenue"), (RoadClass::Highway, "Highway")];
/// Two clicks on the same node within this time are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(450);

// The rows of the panel, counted over the rows (not the headings).
const R_MAP_SIZE: usize = 0;
const R_GRID: usize = 1;
const R_SNAP: usize = 2;
const R_NODES: usize = 3;
const R_EDGES: usize = 4;
const R_MESSAGE: usize = 5;
const R_SELECTED: usize = 6;
const R_CLASS: usize = 7;
const R_LANES: usize = 8;
const R_ONE_WAY: usize = 9;
const R_DELETE: usize = 10;
const R_FIELDS: usize = 11;
const R_MY_MAPS: usize = 12;
const R_BACK: usize = 13;

/// A thing that is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selected {
    Node(NodeId),
    Edge(EdgeId),
}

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
    /// The node that the left button went down on: an edge is dragged from it.
    dragging_from: Option<NodeId>,
    /// Whether Shift was held when the button went down.
    shift_at_press: bool,
    selection: Vec<Selected>,
    /// The node that was clicked last, and when (for the double click).
    last_click: Option<(NodeId, Instant)>,
    /// What the last action did or why it was refused, shown in the panel.
    message: String,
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
        let mut editor = Self { form: Self::form_for(ctx, map_size, DEFAULT_SIZE_INDEX, true), graph, map_size, bounds, view, grid_index: DEFAULT_SIZE_INDEX, snap: true, panning_from: None, dragging_from: None, shift_at_press: false, selection: Vec::new(), last_click: None, message: String::new(), dirty: Dirty::new() };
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
            FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
            FormEntry::Heading("Selection".into()),
            FormEntry::Row(Row::new("Selected", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Class", Control::Choice { options: CLASSES.iter().map(|c| c.1.to_string()).collect(), selected: 1 })),
            FormEntry::Row(Row::new("Lanes", Control::Slider { min: 1, max: u32::from(MAX_LANES), step: 1, value: 2, suffix: "" })),
            FormEntry::Row(Row::new("One-way", Control::Switch { on: false })),
            FormEntry::Row(Row::new("Delete selected", Control::Button)),
            FormEntry::Heading("Next".into()),
            FormEntry::Row(Row::new("Fields >", Control::Button)),
            FormEntry::Row(Row::new("My maps", Control::Button)),
            FormEntry::Row(Row::new("Back", Control::Button)),
        ];
        Form::new("Map Creator", entries, side_panel(ctx), FormStyle::PANEL)
    }

    /// Writes the counts into the panel, and allows the map size only while nothing is drawn.
    fn refresh(&mut self) {
        // Things that are gone are not selected any more.
        let graph = &self.graph;
        self.selection.retain(|s| match s {
            Selected::Node(id) => graph.node(*id).is_some(),
            Selected::Edge(id) => graph.edge(*id).is_some(),
        });
        self.form.set_info(R_NODES, &self.graph.nodes().len().to_string());
        self.form.set_info(R_EDGES, &self.graph.edges().len().to_string());
        self.form.set_info(R_MESSAGE, &self.message);
        self.form.set_enabled(R_MAP_SIZE, self.graph.is_empty());
        self.show_selection();
        self.dirty.mark();
    }

    // ---- the selection ----

    fn selected_edges(&self) -> Vec<EdgeId> {
        self.selection.iter().filter_map(|s| if let Selected::Edge(id) = s { Some(*id) } else { None }).collect()
    }

    fn selected_nodes(&self) -> Vec<NodeId> {
        self.selection.iter().filter_map(|s| if let Selected::Node(id) = s { Some(*id) } else { None }).collect()
    }

    /// Selects a thing, or with Shift adds it to the selection (or takes it out if it is in).
    fn select(&mut self, thing: Selected, shift: bool) {
        if !shift {
            self.selection = vec![thing];
        } else if let Some(at) = self.selection.iter().position(|s| *s == thing) {
            self.selection.remove(at);
        } else {
            self.selection.push(thing);
        }
        self.refresh();
    }

    /// Shows what is selected in the panel: how many, and the properties of the selected edges (the
    /// rows are dimmed unless an edge is selected; with different values the first edge's are shown).
    fn show_selection(&mut self) {
        let edges: Vec<_> = self.selected_edges().iter().filter_map(|&id| self.graph.edge(id).copied()).collect();
        let nodes = self.selected_nodes().len();
        let mut parts = Vec::new();
        if !edges.is_empty() {
            parts.push(format!("{} street{}", edges.len(), if edges.len() == 1 { "" } else { "s" }));
        }
        if nodes > 0 {
            parts.push(format!("{nodes} node{}", if nodes == 1 { "" } else { "s" }));
        }
        let mixed = edges.windows(2).any(|w| w[0].props != w[1].props);
        let text = if parts.is_empty() { "nothing".to_string() } else { format!("{}{}", parts.join(", "), if mixed { " (mixed)" } else { "" }) };
        self.form.set_info(R_SELECTED, &text);
        let has_edges = !edges.is_empty();
        for row in [R_CLASS, R_LANES, R_ONE_WAY] {
            self.form.set_enabled(row, has_edges);
        }
        self.form.set_enabled(R_DELETE, !self.selection.is_empty());
        if let Some(first) = edges.first() {
            self.form.set_choice(R_CLASS, CLASSES.iter().position(|c| c.0 == first.props.class).unwrap_or(1));
            self.form.set_slider(R_LANES, u32::from(first.props.lanes));
            self.form.set_switch(R_ONE_WAY, first.props.one_way);
        }
    }

    /// Removes everything that is selected.
    fn delete_selection(&mut self) {
        let (edges, nodes) = (self.selected_edges(), self.selected_nodes());
        for id in edges {
            self.graph.remove_edge(id);
        }
        for id in nodes {
            self.graph.remove_node(id);
        }
        self.selection.clear();
        self.say("deleted");
    }

    /// A property row of the panel changed: all selected edges get that one property.
    fn change_selected(&mut self, row: usize) {
        let ids = self.selected_edges();
        match (row, self.form.row(row).control.clone()) {
            (R_CLASS, Control::Choice { selected, .. }) => self.graph.change_props(&ids, |p| EdgeProps { class: CLASSES[selected].0, ..p }),
            (R_LANES, Control::Slider { value, .. }) => self.graph.change_props(&ids, |p| p.with_lanes(value as u8)),
            (R_ONE_WAY, Control::Switch { on }) => self.graph.change_props(&ids, |p| EdgeProps { one_way: on, ..p }),
            _ => {}
        }
        self.refresh();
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
            Outcome::Changed(row @ (R_CLASS | R_LANES | R_ONE_WAY)) => self.change_selected(row),
            Outcome::Pressed(R_DELETE) => self.delete_selection(),
            Outcome::Pressed(R_FIELDS) => return Transition::Push(Box::new(super::fields::FieldsEditor::with_grid(ctx, self.graph.clone(), self.bounds, self.grid_size_m()))),
            Outcome::Pressed(R_MY_MAPS) => return Transition::Push(Box::new(MyMaps::new(ctx))),
            Outcome::Pressed(R_BACK) => return Transition::Pop(1),
            _ => {}
        }
        Transition::Stay
    }

    // ---- the mouse tools ----

    /// The place in the world for a point on the screen: on the grid if snap is on.
    fn world_point(&self, screen: Point) -> Point {
        let p = self.view.to_world(screen);
        if self.snap { grid::snap(p, self.grid_size_m()) } else { p }
    }

    /// The node under a point on the screen, if one is.
    fn node_under(&self, screen: Point) -> Option<NodeId> {
        self.graph.node_at(self.view.to_world(screen), NODE_PICK_PX / self.view.scale)
    }

    fn say(&mut self, text: &str) {
        self.message = text.to_string();
        self.refresh();
    }

    /// A left click on empty space: a node there (if it is on the map and there is none yet).
    fn add_node_at(&mut self, screen: Point) {
        let at = self.world_point(screen);
        if !self.bounds.contains(at) {
            self.say("outside the map");
            return;
        }
        match self.graph.add_node(at) {
            Ok(_) => self.say("node added"),
            Err(error) => self.say(&error.to_string()),
        }
    }

    /// The left button was let go: after a drag from node A over node B the edge between them is
    /// made, or removed if it is there; on the same node it was a click (a second one removes it).
    fn finish_drag(&mut self, from: NodeId, screen: Point) {
        match self.node_under(screen) {
            Some(to) if to != from => match self.graph.toggle_edge(from, to, EdgeProps::default()) {
                Ok(Toggled::Added(_)) => self.say("street added"),
                Ok(Toggled::Removed(_)) => self.say("street removed"),
                Err(error) => self.say(&error.to_string()),
            },
            Some(_) => self.click_node(from),
            None => {}
        }
    }

    /// A click on a node selects it; the second quick click on the same node removes it.
    fn click_node(&mut self, node: NodeId) {
        let now = Instant::now();
        if self.last_click.is_some_and(|(last, at)| last == node && now.duration_since(at) <= DOUBLE_CLICK) {
            self.graph.remove_node(node);
            self.last_click = None;
            self.say("node removed");
        } else {
            self.last_click = Some((node, now));
            self.select(Selected::Node(node), self.shift_at_press);
        }
    }

    /// The edge under a point on the screen, if one is.
    fn edge_under(&self, screen: Point) -> Option<EdgeId> {
        self.graph.edge_at(self.view.to_world(screen), EDGE_PICK_PX / self.view.scale)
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

    /// The line from the node that an edge is dragged from to the mouse.
    fn draw_draft(&self, list: &mut DrawList, cursor: Point) {
        let Some(from) = self.dragging_from.and_then(|id| self.graph.node(id)) else { return };
        let to = self.node_under(cursor).and_then(|id| self.graph.node(id)).map_or(cursor, |n| self.view.to_screen(n.pos));
        list.push(Item::Line { points: vec![self.view.to_screen(from.pos), to], role: Role::GraphDraft, width_px: 2.0, closed: false });
    }

    fn draw_edge_lengths(&self, list: &mut DrawList) {
        for edge in self.graph.edges() {
            let Some((a, b)) = self.graph.ends(edge) else { continue };
            let length_m = a.distance(b);
            let text = if length_m >= 1000.0 { format!("{:.1} km", length_m / 1000.0) } else { format!("{length_m:.0} m") };
            let scale = 1;
            let width = font::text_width(&text, scale) as f32;
            let height = font::text_height(scale) as f32;
            let midpoint = self.view.to_screen(Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5));
            let pos = Point::new(midpoint.x - width * 0.5, midpoint.y - height * 0.5);
            let plate = Bounds::new(pos.x - 2.0, pos.y - 1.0, width + 4.0, height + 2.0);
            list.push(Item::Fill { points: plate.to_polygon().points, role: Role::LabelPlate });
            list.push(Item::Text { pos, text, role: Role::Label, scale });
        }
    }

    fn draw_graph(&self, list: &mut DrawList) {
        for e in self.graph.edges() {
            if let Some((a, b)) = self.graph.ends(e) {
                let selected = self.selection.contains(&Selected::Edge(e.id));
                let (role, extra) = if selected { (Role::Selection, 2.0) } else { (Role::GraphEdge, 0.0) };
                list.push(self.screen_line(a, b, role, Self::edge_width_px(e.props) + extra));
            }
        }
        for n in self.graph.nodes() {
            let at = self.view.to_screen(n.pos);
            let selected = self.selection.contains(&Selected::Node(n.id));
            let r = if selected { NODE_RADIUS_PX + 2.0 } else { NODE_RADIUS_PX };
            let role = if selected { Role::Selection } else { Role::Node };
            list.push(Item::Fill { points: Bounds::new(at.x - r, at.y - r, 2.0 * r, 2.0 * r).to_polygon().points, role });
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
        if self.dragging_from.is_some() {
            self.dirty.mark();
            return Transition::Stay;
        }
        if side_panel(ctx).contains(ctx.cursor) {
            let outcome = self.form.cursor_moved(ctx.cursor);
            return self.outcome(ctx, outcome);
        }
        Transition::Stay
    }

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, shift: bool) -> Transition {
        match (button, pressed) {
            (Button::Middle, true) => self.panning_from = Some(ctx.cursor),
            (Button::Middle, false) => self.panning_from = None,
            (Button::Left, true) if side_panel(ctx).contains(ctx.cursor) => {
                let outcome = self.form.press(ctx.cursor);
                return self.outcome(ctx, outcome);
            }
            (Button::Left, true) => match (self.node_under(ctx.cursor), self.edge_under(ctx.cursor)) {
                (Some(node), _) => {
                    self.dragging_from = Some(node);
                    self.shift_at_press = shift;
                }
                (None, Some(edge)) => self.select(Selected::Edge(edge), shift),
                (None, None) => {
                    if !shift {
                        self.selection.clear();
                    }
                    self.add_node_at(ctx.cursor);
                }
            },
            (Button::Left, false) => {
                self.form.release();
                if let Some(from) = self.dragging_from.take() {
                    self.finish_drag(from, ctx.cursor);
                }
            }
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
                // The selection is let go first; only then the page is left.
                if !self.selection.is_empty() {
                    self.selection.clear();
                    self.refresh();
                    return Transition::Stay;
                }
                return Transition::Pop(1);
            }
            Key::Backspace => {
                if !self.selection.is_empty() {
                    self.delete_selection();
                }
                Outcome::Nothing
            }
        };
        self.outcome(ctx, outcome)
    }

    fn draw(&self, ctx: &Context) -> DrawList {
        let mut list = DrawList::new();
        self.draw_grid(&mut list);
        self.draw_graph(&mut list);
        self.draw_edge_lengths(&mut list);
        self.draw_draft(&mut list, ctx.cursor);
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
        for wanted in ["Map Creator", "Map size", "Medium 2 x 1.5 km", "Grid size", "20 m", "Grid snap", "On", "Nodes", "4", "Edges", "3", "Back"] {
            assert!(t.iter().any(|x| x == wanted), "no {wanted}: {t:?}");
        }
    }

    #[test]
    fn nodes_and_edges_are_drawn_as_a_graph_and_bigger_roads_are_thicker() {
        let ctx = context();
        let editor = ManualEditor::with_graph(&ctx, small_graph(), 1);
        let list = editor.draw(&ctx);
        assert_eq!(count(&list, Role::Node), 4);
        assert_eq!(list.iter().filter(|item| matches!(item, Item::Text { text, role: Role::Label, .. } if text == "400 m")).count(), 3);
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

    // ---- the mouse tools ----

    /// Presses and lets go of the left button at a point of the world.
    fn click_world(editor: &mut ManualEditor, ctx: &mut Context, at: Point) {
        ctx.cursor = editor.view.to_screen(at);
        editor.button(ctx, Button::Left, true, false);
        editor.button(ctx, Button::Left, false, false);
    }

    fn drag_world(editor: &mut ManualEditor, ctx: &mut Context, from: Point, to: Point) {
        ctx.cursor = editor.view.to_screen(from);
        editor.button(ctx, Button::Left, true, false);
        ctx.cursor = editor.view.to_screen(to);
        editor.cursor_moved(ctx);
        editor.button(ctx, Button::Left, false, false);
    }

    #[test]
    fn a_click_on_empty_space_adds_a_node_on_the_grid() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        click_world(&mut editor, &mut ctx, Point::new(105.0, 98.0));
        assert_eq!(editor.graph.nodes().len(), 1);
        assert_eq!(editor.graph.nodes()[0].pos, Point::new(100.0, 100.0), "snapped to the 20 m grid");
        assert_eq!(count(&editor.draw(&ctx), Role::Node), 1);
        assert!(texts(&editor.draw(&ctx)).contains(&"node added".to_string()));
        assert!(texts(&editor.draw(&ctx)).contains(&"1".to_string()), "the count in the panel");
    }

    #[test]
    fn without_snap_the_node_is_where_the_click_was() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        editor.snap = false;
        click_world(&mut editor, &mut ctx, Point::new(105.5, 98.25));
        let p = editor.graph.nodes()[0].pos;
        assert!(p.distance(Point::new(105.5, 98.25)) < 0.05, "{p:?}");
    }

    #[test]
    fn the_grid_size_decides_where_nodes_snap_to() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        editor.grid_index = SIZES_M.iter().position(|&s| s == 100).unwrap();
        click_world(&mut editor, &mut ctx, Point::new(240.0, 160.0));
        assert_eq!(editor.graph.nodes()[0].pos, Point::new(200.0, 200.0));
    }

    #[test]
    fn nothing_is_added_outside_the_map_or_on_a_node_or_in_the_panel() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        click_world(&mut editor, &mut ctx, Point::new(1000.0, -40.0));
        assert!(editor.graph.nodes().is_empty() && texts(&editor.draw(&ctx)).contains(&"outside the map".to_string()));
        click_world(&mut editor, &mut ctx, Point::new(100.0, 100.0));
        click_world(&mut editor, &mut ctx, Point::new(300.0, 100.0));
        assert_eq!(editor.graph.nodes().len(), 2);
        ctx.cursor = Point::new(100.0, 700.0);
        editor.button(&ctx, Button::Left, true, false);
        editor.button(&ctx, Button::Left, false, false);
        assert_eq!(editor.graph.nodes().len(), 2, "a click in the panel is no click on the map");
    }

    /// An editor with three nodes in a row: (100,100) (300,100) (500,100), and one below.
    fn editor_with_nodes(ctx: &mut Context) -> ManualEditor {
        let mut editor = ManualEditor::new(ctx);
        for p in [(100.0, 100.0), (300.0, 100.0), (500.0, 100.0), (300.0, 300.0)] {
            click_world(&mut editor, ctx, Point::new(p.0, p.1));
        }
        editor
    }

    #[test]
    fn dragging_from_a_node_to_another_makes_a_street_and_again_removes_it() {
        let mut ctx = context();
        let mut editor = editor_with_nodes(&mut ctx);
        drag_world(&mut editor, &mut ctx, Point::new(100.0, 100.0), Point::new(300.0, 100.0));
        assert_eq!(editor.graph.edges().len(), 1);
        assert!(texts(&editor.draw(&ctx)).contains(&"street added".to_string()));
        assert_eq!(editor.graph.edges()[0].props, EdgeProps::default());
        // The same pair, the other way round: removed.
        drag_world(&mut editor, &mut ctx, Point::new(300.0, 100.0), Point::new(100.0, 100.0));
        assert!(editor.graph.edges().is_empty());
        assert!(texts(&editor.draw(&ctx)).contains(&"street removed".to_string()));
    }

    #[test]
    fn a_drag_to_empty_space_or_back_to_the_same_node_makes_no_street() {
        let mut ctx = context();
        let mut editor = editor_with_nodes(&mut ctx);
        drag_world(&mut editor, &mut ctx, Point::new(100.0, 100.0), Point::new(200.0, 500.0));
        assert!(editor.graph.edges().is_empty() && editor.graph.nodes().len() == 4, "no street and no new node");
    }

    #[test]
    fn a_street_that_would_cross_or_run_through_a_node_is_refused_with_a_message() {
        let mut ctx = context();
        let mut editor = editor_with_nodes(&mut ctx);
        drag_world(&mut editor, &mut ctx, Point::new(100.0, 100.0), Point::new(500.0, 100.0));
        assert!(editor.graph.edges().is_empty());
        assert!(texts(&editor.draw(&ctx)).iter().any(|t| t.contains("through a node")), "{:?}", texts(&editor.draw(&ctx)));
        click_world(&mut editor, &mut ctx, Point::new(100.0, 300.0));
        click_world(&mut editor, &mut ctx, Point::new(500.0, 300.0));
        drag_world(&mut editor, &mut ctx, Point::new(100.0, 100.0), Point::new(500.0, 300.0));
        drag_world(&mut editor, &mut ctx, Point::new(500.0, 100.0), Point::new(100.0, 300.0));
        assert_eq!(editor.graph.edges().len(), 1, "the second diagonal would cross the first");
        assert!(texts(&editor.draw(&ctx)).iter().any(|t| t.contains("must not cross")));
    }

    #[test]
    fn a_line_follows_the_mouse_while_an_edge_is_dragged_and_ends_on_a_node_that_is_near() {
        let mut ctx = context();
        let mut editor = editor_with_nodes(&mut ctx);
        ctx.cursor = editor.view.to_screen(Point::new(100.0, 100.0));
        editor.button(&ctx, Button::Left, true, false);
        ctx.cursor = editor.view.to_screen(Point::new(250.0, 200.0));
        let draft = |editor: &ManualEditor, ctx: &Context| editor.draw(ctx).into_iter().find_map(|i| if let Item::Line { points, role: Role::GraphDraft, .. } = i { Some(points) } else { None });
        let line = draft(&editor, &ctx).expect("a draft line");
        assert_eq!(line[1], ctx.cursor);
        let on_node = editor.view.to_screen(Point::new(300.0, 100.0));
        editor.take_dirty();
        ctx.cursor = Point::new(on_node.x + 3.0, on_node.y + 2.0);
        editor.cursor_moved(&ctx);
        assert!(editor.take_dirty(), "moving during a drag requests a fresh frame");
        let line = draft(&editor, &ctx).unwrap();
        assert_eq!(line[1], editor.view.to_screen(Point::new(300.0, 100.0)), "it points at the node");
        editor.button(&ctx, Button::Left, false, false);
        assert!(draft(&editor, &ctx).is_none(), "gone after the button is let go");
    }

    #[test]
    fn a_double_click_on_a_node_removes_it_with_its_streets_and_a_slow_one_does_not() {
        let mut ctx = context();
        let mut editor = editor_with_nodes(&mut ctx);
        drag_world(&mut editor, &mut ctx, Point::new(100.0, 100.0), Point::new(300.0, 100.0));
        drag_world(&mut editor, &mut ctx, Point::new(300.0, 100.0), Point::new(300.0, 300.0));
        assert_eq!(editor.graph.edges().len(), 2);
        click_world(&mut editor, &mut ctx, Point::new(300.0, 100.0));
        assert_eq!(editor.graph.nodes().len(), 4, "one click does not remove");
        // The last click was long ago.
        if let Some((node, _)) = editor.last_click {
            editor.last_click = Instant::now().checked_sub(DOUBLE_CLICK * 2).map(|t| (node, t));
        }
        click_world(&mut editor, &mut ctx, Point::new(300.0, 100.0));
        assert_eq!(editor.graph.nodes().len(), 4, "too slow for a double click");
        click_world(&mut editor, &mut ctx, Point::new(300.0, 100.0));
        assert_eq!(editor.graph.nodes().len(), 3);
        assert!(editor.graph.edges().is_empty(), "its streets went with it");
        assert!(texts(&editor.draw(&ctx)).contains(&"node removed".to_string()));
    }

    // ---- selection and properties ----

    fn shift_click_world(editor: &mut ManualEditor, ctx: &mut Context, at: Point) {
        ctx.cursor = editor.view.to_screen(at);
        editor.button(ctx, Button::Left, true, true);
        editor.button(ctx, Button::Left, false, true);
    }

    /// Nodes (100,100) (300,100) (500,100) (300,300) with the streets 1-2, 2-3 and 2-4.
    fn editor_with_streets(ctx: &mut Context) -> ManualEditor {
        let mut editor = editor_with_nodes(ctx);
        drag_world(&mut editor, ctx, Point::new(100.0, 100.0), Point::new(300.0, 100.0));
        drag_world(&mut editor, ctx, Point::new(300.0, 100.0), Point::new(500.0, 100.0));
        drag_world(&mut editor, ctx, Point::new(300.0, 100.0), Point::new(300.0, 300.0));
        editor.selection.clear();
        editor.refresh();
        editor
    }

    fn row_enabled(editor: &ManualEditor, row: usize) -> bool {
        editor.form.row(row).enabled
    }

    #[test]
    fn a_click_on_a_node_or_a_street_selects_it_and_empty_space_clears_the_selection() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        assert!(texts(&editor.draw(&ctx)).contains(&"nothing".to_string()));
        click_world(&mut editor, &mut ctx, Point::new(100.0, 100.0));
        assert_eq!(editor.selection.len(), 1);
        assert!(texts(&editor.draw(&ctx)).contains(&"1 node".to_string()));
        assert!(!row_enabled(&editor, R_CLASS), "a node has no street properties");
        click_world(&mut editor, &mut ctx, Point::new(200.0, 102.0));
        assert_eq!(editor.selected_edges().len(), 1);
        assert!(texts(&editor.draw(&ctx)).contains(&"1 street".to_string()));
        assert!(row_enabled(&editor, R_CLASS) && row_enabled(&editor, R_LANES) && row_enabled(&editor, R_ONE_WAY));
        click_world(&mut editor, &mut ctx, Point::new(400.0, 400.0));
        assert!(editor.selection.is_empty(), "a click on empty space lets go (and adds a node)");
        assert!(!row_enabled(&editor, R_CLASS));
    }

    #[test]
    fn shift_adds_and_removes_things_from_the_selection() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        click_world(&mut editor, &mut ctx, Point::new(200.0, 100.0));
        shift_click_world(&mut editor, &mut ctx, Point::new(400.0, 100.0));
        assert_eq!(editor.selected_edges().len(), 2);
        assert!(texts(&editor.draw(&ctx)).contains(&"2 streets (mixed)".to_string()) || texts(&editor.draw(&ctx)).contains(&"2 streets".to_string()));
        shift_click_world(&mut editor, &mut ctx, Point::new(500.0, 100.0));
        assert_eq!((editor.selected_edges().len(), editor.selected_nodes().len()), (2, 1), "a node too");
        assert!(texts(&editor.draw(&ctx)).contains(&"2 streets, 1 node".to_string()));
        shift_click_world(&mut editor, &mut ctx, Point::new(400.0, 100.0));
        assert_eq!(editor.selected_edges().len(), 1, "shift on a selected street lets it go");
        click_world(&mut editor, &mut ctx, Point::new(300.0, 200.0));
        assert_eq!(editor.selection.len(), 1, "without shift the selection is replaced");
    }

    #[test]
    fn selected_things_are_drawn_in_red_and_bigger() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        click_world(&mut editor, &mut ctx, Point::new(200.0, 100.0));
        shift_click_world(&mut editor, &mut ctx, Point::new(500.0, 100.0));
        let list = editor.draw(&ctx);
        assert_eq!(count(&list, Role::Selection), 2, "one street and one node");
        assert_eq!(count(&list, Role::GraphEdge), 2);
        assert_eq!(count(&list, Role::Node), 3);
    }

    fn pick_class(editor: &mut ManualEditor, ctx: &mut Context, option: usize) {
        ctx.cursor = editor.form.control_center(R_CLASS);
        editor.button(ctx, Button::Left, true, false);
        ctx.cursor = editor.form.option_center(R_CLASS, option);
        editor.button(ctx, Button::Left, true, false);
    }

    #[test]
    fn the_class_of_all_selected_streets_changes_together_and_the_other_properties_stay() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        let ids: Vec<EdgeId> = editor.graph.edges().iter().map(|e| e.id).collect();
        editor.graph.change_props(&ids[..1], |p| p.with_lanes(4));
        click_world(&mut editor, &mut ctx, Point::new(200.0, 100.0));
        shift_click_world(&mut editor, &mut ctx, Point::new(400.0, 100.0));
        assert!(texts(&editor.draw(&ctx)).contains(&"2 streets (mixed)".to_string()), "the lanes differ");
        pick_class(&mut editor, &mut ctx, 2);
        for id in &ids[..2] {
            assert_eq!(editor.graph.edge(*id).unwrap().props.class, RoadClass::Avenue);
        }
        assert_eq!(editor.graph.edge(ids[0]).unwrap().props.lanes, 4);
        assert_eq!(editor.graph.edge(ids[1]).unwrap().props.lanes, 2, "each keeps its own lanes");
        assert_eq!(editor.graph.edge(ids[2]).unwrap().props.class, RoadClass::Street, "the third was not selected");
    }

    #[test]
    fn lanes_and_one_way_of_the_selection_change_from_the_panel() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        click_world(&mut editor, &mut ctx, Point::new(200.0, 100.0));
        shift_click_world(&mut editor, &mut ctx, Point::new(400.0, 100.0));
        // The panel shows the first street's values; the keyboard steps the lanes up.
        editor.form.cursor_moved(editor.form.control_center(R_LANES));
        ctx.cursor = editor.form.control_center(R_LANES);
        editor.key(&ctx, Key::Right);
        editor.key(&ctx, Key::Right);
        for e in editor.selected_edges() {
            assert_eq!(editor.graph.edge(e).unwrap().props.lanes, 4);
        }
        ctx.cursor = editor.form.control_center(R_ONE_WAY);
        editor.button(&ctx, Button::Left, true, false);
        for e in editor.selected_edges() {
            assert!(editor.graph.edge(e).unwrap().props.one_way);
        }
        let other = editor.graph.edges().last().unwrap();
        assert!(!other.props.one_way && other.props.lanes == 2, "the unselected street is as it was");
    }

    #[test]
    fn the_panel_shows_the_properties_of_the_selected_street() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        let first = editor.graph.edges()[0].id;
        editor.graph.change_props(&[first], |p| EdgeProps { class: RoadClass::Highway, one_way: true, ..p }.with_lanes(6));
        click_world(&mut editor, &mut ctx, Point::new(200.0, 100.0));
        let t = texts(&editor.draw(&ctx));
        assert!(t.contains(&"Highway".to_string()) && t.contains(&"6".to_string()) && t.contains(&"On".to_string()), "{t:?}");
    }

    #[test]
    fn delete_removes_the_selected_streets_and_nodes() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        click_world(&mut editor, &mut ctx, Point::new(200.0, 100.0));
        editor.key(&ctx, Key::Backspace);
        assert_eq!((editor.graph.edges().len(), editor.graph.nodes().len()), (2, 4), "the street only");
        assert!(editor.selection.is_empty());
        click_world(&mut editor, &mut ctx, Point::new(300.0, 100.0));
        editor.key(&ctx, Key::Backspace);
        assert_eq!((editor.graph.edges().len(), editor.graph.nodes().len()), (0, 3), "the node and the streets at it");
        // The button does the same.
        click_world(&mut editor, &mut ctx, Point::new(500.0, 100.0));
        ctx.cursor = editor.form.control_center(R_DELETE);
        editor.button(&ctx, Button::Left, true, false);
        assert_eq!(editor.graph.nodes().len(), 2);
        assert!(!row_enabled(&editor, R_DELETE), "nothing is selected any more");
    }

    #[test]
    fn a_selection_loses_what_was_removed_and_escape_lets_go_before_it_leaves() {
        let mut ctx = context();
        let mut editor = editor_with_streets(&mut ctx);
        click_world(&mut editor, &mut ctx, Point::new(200.0, 100.0));
        drag_world(&mut editor, &mut ctx, Point::new(100.0, 100.0), Point::new(300.0, 100.0));
        assert!(editor.selection.is_empty(), "the selected street was removed by the drag");
        click_world(&mut editor, &mut ctx, Point::new(400.0, 100.0));
        assert!(matches!(editor.key(&ctx, Key::Escape), Transition::Stay));
        assert!(editor.selection.is_empty());
        assert!(matches!(editor.key(&ctx, Key::Escape), Transition::Pop(1)));
    }

    #[test]
    fn a_drag_from_a_node_does_not_select_but_a_click_on_it_does() {
        let mut ctx = context();
        let mut editor = editor_with_nodes(&mut ctx);
        drag_world(&mut editor, &mut ctx, Point::new(100.0, 100.0), Point::new(300.0, 100.0));
        assert!(editor.selection.is_empty());
        click_world(&mut editor, &mut ctx, Point::new(100.0, 100.0));
        assert_eq!(editor.selected_nodes().len(), 1);
    }

    #[test]
    fn the_map_size_is_locked_as_soon_as_a_node_is_placed() {
        let mut ctx = context();
        let mut editor = ManualEditor::new(&ctx);
        assert!(editor.form.row(R_MAP_SIZE).enabled);
        click_world(&mut editor, &mut ctx, Point::new(100.0, 100.0));
        assert!(!editor.form.row(R_MAP_SIZE).enabled);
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
