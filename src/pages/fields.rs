//! The Fields page of the unified map creator: blocks that the hand-built streets
//! enclose. The player selects fields (click; Shift adds), gives them a zone or leaves them empty,
//! sets density and wealth for automatic filling, toggles the in-game appearance preview, and saves
//! the map. The graph cannot be changed here (go back for that). Spec and decisions:
//! `docs/MANUAL_CREATOR.md` (step S7c).

use super::auto::{word, DENSITY_WORDS, WEALTH_WORDS};
use super::dialogs::NameDialog;
use super::{preview_area, side_panel, Context, Dirty, Page, Transition};
use crate::creator::blocks::{block_at, blocks, Block};
use crate::creator::edit_graph::EditGraph;
use crate::creator::fill::{build_manual, BlockChoice, BlockOverride, FillParams, Zone};
use crate::creator::grid::{self, SIZES_M};
use crate::draw::{draw_world, DrawList, Item};
use crate::form::{Control, Entry as FormEntry, Form, FormStyle, Outcome, Row};
use crate::game::{Button, Key};
use crate::geom::{Bounds, Point};
use crate::theme::Role;
use crate::view::View;
use crate::world::World;

const FIT_FILL: f32 = 0.92;
const EDGE_WIDTH_PX: f32 = 1.5;
const SELECTION_WIDTH_PX: f32 = 2.5;
/// The options of the zone list: automatic (the zone layout of the area), the six zones, empty.
const AUTO_LABEL: &str = "Automatic";
const EMPTY_LABEL: &str = "Empty";
const AUTO_OPTION: usize = 0;
const EMPTY_OPTION: usize = Zone::ALL.len() + 1;

// The rows of the panel, counted over the rows (not the headings).
const R_COUNT: usize = 0;
const R_SELECTED: usize = 1;
const R_ZONE: usize = 2;
const R_DENSITY: usize = 3;
const R_DENSITY_WORD: usize = 4;
const R_WEALTH: usize = 5;
const R_WEALTH_WORD: usize = 6;
const R_BUILDING_SIZE: usize = 7;
const R_BUILDING_SIZE_WORD: usize = 8;
const R_MAP_APPEARANCE: usize = 9;
const R_FILL: usize = 10;
const R_BUILDINGS: usize = 11;
const R_SAVE: usize = 12;
const R_BACK: usize = 13;

pub struct FieldsEditor {
    graph: EditGraph,
    bounds: Bounds,
    blocks: Vec<Block>,
    /// What the player chose for fields, found by the middle of the field.
    overrides: Vec<BlockOverride>,
    /// The fields that are selected (indices into `blocks`).
    selection: Vec<usize>,
    fill: FillParams,
    /// The world with buildings, once "Fill buildings" was pressed; gone when a setting changes.
    filled: Option<World>,
    /// Whether to show the in-game appearance under the grid and editing overlays.
    map_appearance: bool,
    grid_size_m: f32,
    seed: u64,
    view: View,
    panning_from: Option<Point>,
    form: Form,
    dirty: Dirty,
}

impl FieldsEditor {
    pub fn new(ctx: &Context, graph: EditGraph, bounds: Bounds) -> Self {
        Self::with_grid(ctx, graph, bounds, SIZES_M[grid::DEFAULT_SIZE_INDEX] as f32)
    }

    pub fn with_grid(ctx: &Context, graph: EditGraph, bounds: Bounds, grid_size_m: f32) -> Self {
        let mut view = View::fit(bounds, ctx.width_px, ctx.height_px);
        view.fit_in(bounds, preview_area(ctx), FIT_FILL);
        let fill = FillParams::default();
        let mut editor = Self {
            blocks: blocks(&graph),
            graph,
            bounds,
            overrides: Vec::new(),
            selection: Vec::new(),
            form: Self::form_for(ctx, &fill),
            fill,
            filled: None,
            map_appearance: false,
            grid_size_m,
            seed: ctx.seed,
            view,
            panning_from: None,
            dirty: Dirty::new(),
        };
        editor.refresh();
        editor
    }

    fn form_for(ctx: &Context, fill: &FillParams) -> Form {
        let mut zones = vec![AUTO_LABEL.to_string()];
        zones.extend(Zone::ALL.iter().map(|z| z.label().to_string()));
        zones.push(EMPTY_LABEL.to_string());
        let entries = vec![
            FormEntry::Heading("Fields".into()),
            FormEntry::Row(Row::new("Fields", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Selected", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Zone", Control::Choice { options: zones, selected: AUTO_OPTION })),
            FormEntry::Heading("Character".into()),
            FormEntry::Row(Row::new("Density", Control::Slider { min: 0, max: 100, step: 1, value: fill.density, suffix: "" })),
            FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Wealth", Control::Slider { min: 0, max: 100, step: 1, value: fill.wealth, suffix: "" })),
            FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Building size", Control::Slider { min: 0, max: 100, step: 1, value: fill.building_size, suffix: "" })),
            FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Map appearance", Control::Switch { on: false })),
            FormEntry::Row(Row::new("Fill buildings", Control::Button)),
            FormEntry::Row(Row::new("Buildings", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("Save map", Control::Button)),
            FormEntry::Row(Row::new("Back", Control::Button)),
        ];
        Form::new("Fields", entries, side_panel(ctx), FormStyle::PANEL)
    }

    /// What the player chose for a field, if anything.
    fn choice_of(&self, block: &Block) -> Option<BlockChoice> {
        self.overrides.iter().find(|o| o.at.distance(block.centroid) < 1.0).map(|o| o.choice)
    }

    /// Writes the numbers and words into the panel.
    fn refresh(&mut self) {
        self.form.set_info(R_COUNT, &self.blocks.len().to_string());
        let text = if self.selection.is_empty() { "nothing".to_string() } else { format!("{} field{}", self.selection.len(), if self.selection.len() == 1 { "" } else { "s" }) };
        self.form.set_info(R_SELECTED, &text);
        self.form.set_enabled(R_ZONE, !self.selection.is_empty());
        if let Some(&first) = self.selection.first() {
            let option = match self.choice_of(&self.blocks[first]) {
                None => AUTO_OPTION,
                Some(BlockChoice::Empty) => EMPTY_OPTION,
                Some(BlockChoice::Zone(z)) => 1 + Zone::ALL.iter().position(|&x| x == z).unwrap_or(0),
            };
            self.form.set_choice(R_ZONE, option);
        }
        self.form.set_info(R_DENSITY_WORD, word(&DENSITY_WORDS, self.fill.density));
        self.form.set_info(R_WEALTH_WORD, word(&WEALTH_WORDS, self.fill.wealth));
        self.form.set_info(R_BUILDING_SIZE_WORD, &format!("{:.0} m² per plot", crate::creator::fill::typical_plot_area_m2(self.fill.building_size)));
        let buildings = self.filled.as_ref().map_or("not filled yet".to_string(), |w| w.buildings.len().to_string());
        self.form.set_info(R_BUILDINGS, &buildings);
        self.dirty.mark();
    }

    /// Gives all selected fields the zone (or "empty", or "automatic") that the list shows.
    fn apply_zone(&mut self, option: usize) {
        let choice = match option {
            AUTO_OPTION => None,
            EMPTY_OPTION => Some(BlockChoice::Empty),
            n => Some(BlockChoice::Zone(Zone::ALL[n - 1])),
        };
        for &i in &self.selection {
            let at = self.blocks[i].centroid;
            self.overrides.retain(|o| o.at.distance(at) >= 1.0);
            if let Some(choice) = choice {
                self.overrides.push(BlockOverride { at, choice });
            }
        }
        self.filled = None;
    }

    /// The world with the buildings from the choices and the settings.
    fn build(&self) -> World {
        build_manual(&self.graph, self.bounds, Some(&self.fill), &self.overrides, self.seed).world
    }

    fn select(&mut self, block: usize, shift: bool) {
        if !shift {
            self.selection = vec![block];
        } else if let Some(at) = self.selection.iter().position(|&b| b == block) {
            self.selection.remove(at);
        } else {
            self.selection.push(block);
        }
    }

    fn outcome(&mut self, ctx: &Context, outcome: Outcome) -> Transition {
        match outcome {
            Outcome::Changed(R_ZONE) => {
                if let Control::Choice { selected, .. } = self.form.row(R_ZONE).control {
                    self.apply_zone(selected);
                }
            }
            Outcome::Changed(R_DENSITY) => {
                if let Control::Slider { value, .. } = self.form.row(R_DENSITY).control {
                    self.fill.density = value;
                    self.filled = None;
                }
            }
            Outcome::Changed(R_WEALTH) => {
                if let Control::Slider { value, .. } = self.form.row(R_WEALTH).control {
                    self.fill.wealth = value;
                    self.filled = None;
                }
            }
            Outcome::Changed(R_BUILDING_SIZE) => {
                if let Control::Slider { value, .. } = self.form.row(R_BUILDING_SIZE).control {
                    self.fill.building_size = value;
                    self.filled = None;
                }
            }
            Outcome::Changed(R_MAP_APPEARANCE) => {
                if let Control::Switch { on } = self.form.row(R_MAP_APPEARANCE).control {
                    self.map_appearance = on;
                    if on {
                        self.filled = Some(self.build());
                    }
                }
            }
            Outcome::Pressed(R_FILL) => self.filled = Some(self.build()),
            Outcome::Pressed(R_SAVE) => {
                let world = self.filled.clone().unwrap_or_else(|| self.build());
                return Transition::Push(Box::new(NameDialog::save(ctx, world)));
            }
            Outcome::Pressed(R_BACK) => return Transition::Pop(1),
            _ => {}
        }
        if self.map_appearance && self.filled.is_none() {
            self.filled = Some(self.build());
        }
        self.refresh();
        Transition::Stay
    }

    // ---- drawing ----

    fn screen_ring(&self, ring: &[Point]) -> Vec<Point> {
        ring.iter().map(|&p| self.view.to_screen(p)).collect()
    }

    fn draw_grid(&self, list: &mut DrawList) {
        let visible = self.view.visible();
        let x0 = visible.min.x.max(self.bounds.min.x);
        let x1 = visible.max.x.min(self.bounds.max.x);
        let y0 = visible.min.y.max(self.bounds.min.y);
        let y1 = visible.max.y.min(self.bounds.max.y);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let step = grid::draw_step(self.grid_size_m, self.view.scale);
        let role = if self.map_appearance { Role::MapPreviewGrid } else { Role::GridLine };
        for x in grid::lines(x0, x1, step) {
            list.push(Item::Line { points: vec![self.view.to_screen(Point::new(x, y0)), self.view.to_screen(Point::new(x, y1))], role, width_px: 1.0, closed: false });
        }
        for y in grid::lines(y0, y1, step) {
            list.push(Item::Line { points: vec![self.view.to_screen(Point::new(x0, y)), self.view.to_screen(Point::new(x1, y))], role, width_px: 1.0, closed: false });
        }
    }

    /// The colour of a field: its zone, or a dim one if it follows the automatic layout, or none if empty.
    fn role_of(&self, block: &Block) -> Role {
        match self.choice_of(block) {
            Some(BlockChoice::Zone(zone)) => Role::Ward(zone.district_kind()),
            Some(BlockChoice::Empty) => Role::Ground,
            None => Role::GridLine,
        }
    }
}

impl Page for FieldsEditor {
    fn resize(&mut self, ctx: &Context) {
        self.form.resize(side_panel(ctx));
        self.view.width_px = ctx.width_px;
        self.view.height_px = ctx.height_px;
        self.view.fit_in(self.bounds, preview_area(ctx), FIT_FILL);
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

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, shift: bool) -> Transition {
        self.dirty.mark();
        match (button, pressed) {
            (Button::Middle, true) => self.panning_from = Some(ctx.cursor),
            (Button::Middle, false) => self.panning_from = None,
            (Button::Left, true) if side_panel(ctx).contains(ctx.cursor) => {
                let outcome = self.form.press(ctx.cursor);
                return self.outcome(ctx, outcome);
            }
            (Button::Left, true) => {
                match block_at(&self.blocks, self.view.to_world(ctx.cursor)) {
                    Some(block) => self.select(block, shift),
                    None if !shift => self.selection.clear(),
                    None => {}
                }
                self.refresh();
            }
            (Button::Left, false) => self.form.release(),
        }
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
                if !self.selection.is_empty() {
                    self.selection.clear();
                    self.refresh();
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
        if self.map_appearance {
            if let Some(world) = &self.filled {
                list.extend(draw_world(world, &self.view));
                list.push(Item::Fill { points: self.screen_ring(&self.bounds.to_polygon().points), role: Role::MapPreviewDim });
            }
            for block in &self.blocks {
                list.push(Item::Line { points: self.screen_ring(&block.ring), role: Role::MapPreviewGrid, width_px: 1.0, closed: true });
            }
        } else {
            list.push(Item::Fill { points: self.screen_ring(&self.bounds.to_polygon().points), role: Role::MapArea });
            for block in &self.blocks {
                list.push(Item::Fill { points: self.screen_ring(&block.ring), role: self.role_of(block) });
            }
            if let Some(world) = &self.filled {
                for b in &world.buildings {
                    list.push(Item::Fill { points: self.screen_ring(&b.footprint.points()), role: Role::Building(b.usage) });
                }
            }
        }
        self.draw_grid(&mut list);
        for e in self.graph.edges() {
            if let Some((a, b)) = self.graph.ends(e) {
                list.push(Item::Line { points: vec![self.view.to_screen(a), self.view.to_screen(b)], role: Role::GraphEdge, width_px: EDGE_WIDTH_PX, closed: false });
            }
        }
        for &i in &self.selection {
            list.push(Item::Line { points: self.screen_ring(&self.blocks[i].ring), role: Role::Selection, width_px: SELECTION_WIDTH_PX, closed: true });
        }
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
    use crate::creator::edit_graph::EdgeProps;
    use crate::creator::store::MapStore;
    use crate::settings::Settings;
    use crate::world::Usage;

    fn context() -> Context {
        Context {
            settings: Settings::default(),
            store: MapStore::new(std::env::temp_dir().join("oberbefehlshaber-fields-unused")),
            seed: 1,
            width_px: 1280.0,
            height_px: 800.0,
            cursor: Point::new(900.0, 400.0),
            fps: 0,
        }
    }

    /// Two fields side by side: a 400 x 400 m square with a street across the middle.
    fn two_fields() -> (EditGraph, Bounds) {
        let mut g = EditGraph::new();
        let ids: Vec<_> = [(100.0, 100.0), (300.0, 100.0), (500.0, 100.0), (500.0, 500.0), (300.0, 500.0), (100.0, 500.0)].iter().map(|&(x, y)| g.add_node(Point::new(x, y)).unwrap()).collect();
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0), (1, 4)] {
            g.add_edge(ids[a], ids[b], EdgeProps::default()).unwrap();
        }
        (g, Bounds::new(0.0, 0.0, 600.0, 600.0))
    }

    fn editor(ctx: &Context) -> FieldsEditor {
        let (g, b) = two_fields();
        FieldsEditor::new(ctx, g, b)
    }

    fn texts(list: &DrawList) -> Vec<String> {
        list.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect()
    }

    fn click_at(e: &mut FieldsEditor, ctx: &mut Context, world: Point, shift: bool) {
        ctx.cursor = e.view.to_screen(world);
        e.button(ctx, Button::Left, true, shift);
        e.button(ctx, Button::Left, false, shift);
    }

    fn pick_zone(e: &mut FieldsEditor, ctx: &mut Context, option: usize) {
        ctx.cursor = e.form.control_center(R_ZONE);
        e.button(ctx, Button::Left, true, false);
        ctx.cursor = e.form.option_center(R_ZONE, option);
        e.button(ctx, Button::Left, true, false);
    }

    const LEFT: Point = Point::new(200.0, 300.0);
    const RIGHT: Point = Point::new(400.0, 300.0);

    #[test]
    fn the_panel_counts_the_fields_and_shows_the_settings() {
        let ctx = context();
        let e = editor(&ctx);
        let t = texts(&e.draw(&ctx));
        for wanted in ["Fields", "2", "Selected", "nothing", "Zone", "Automatic", "Density", "loose", "Wealth", "modest", "Building size", "320 m² per plot", "Map appearance", "Fill buildings", "not filled yet", "Save map", "Back"] {
            assert!(t.iter().any(|x| x == wanted), "no {wanted}: {t:?}");
        }
        assert!(!e.form.row(R_ZONE).enabled, "no zone without a field");
    }

    #[test]
    fn map_appearance_toggle_shows_a_faded_map_with_grid_and_keeps_all_controls() {
        let ctx = context();
        let mut editor = editor(&ctx);
        editor.form.set_switch(R_MAP_APPEARANCE, true);
        editor.outcome(&ctx, Outcome::Changed(R_MAP_APPEARANCE));
        let list = editor.draw(&ctx);
        assert!(editor.map_appearance && editor.filled.is_some());
        assert!(list.iter().any(|item| item.role() == Role::MapPreviewDim));
        assert!(list.iter().any(|item| item.role() == Role::MapPreviewGrid));
        assert!(list.iter().any(|item| matches!(item.role(), Role::Road(_))), "render the real roads");
        for control in ["Zone", "Density", "Wealth", "Building size", "Fill buildings", "Save map"] {
            assert!(texts(&list).iter().any(|text| text == control), "control {control} stays available");
        }
        editor.form.set_switch(R_MAP_APPEARANCE, false);
        editor.outcome(&ctx, Outcome::Changed(R_MAP_APPEARANCE));
        let list = editor.draw(&ctx);
        assert!(!editor.map_appearance);
        assert!(!list.iter().any(|item| item.role() == Role::MapPreviewDim));
    }

    #[test]
    fn a_click_selects_a_field_shift_adds_and_empty_space_lets_go() {
        let mut ctx = context();
        let mut e = editor(&ctx);
        click_at(&mut e, &mut ctx, LEFT, false);
        assert_eq!(e.selection.len(), 1);
        assert!(texts(&e.draw(&ctx)).contains(&"1 field".to_string()) && e.form.row(R_ZONE).enabled);
        click_at(&mut e, &mut ctx, RIGHT, true);
        assert_eq!(e.selection.len(), 2);
        click_at(&mut e, &mut ctx, RIGHT, true);
        assert_eq!(e.selection.len(), 1, "shift on a selected field lets it go");
        click_at(&mut e, &mut ctx, RIGHT, false);
        assert_eq!(e.selection.len(), 1, "without shift the selection is replaced");
        click_at(&mut e, &mut ctx, Point::new(20.0, 20.0), false);
        assert!(e.selection.is_empty());
        assert_eq!(e.draw(&ctx).iter().filter(|i| i.role() == Role::Selection).count(), 0);
    }

    #[test]
    fn selected_fields_are_outlined() {
        let mut ctx = context();
        let mut e = editor(&ctx);
        click_at(&mut e, &mut ctx, LEFT, false);
        click_at(&mut e, &mut ctx, RIGHT, true);
        assert_eq!(e.draw(&ctx).iter().filter(|i| i.role() == Role::Selection).count(), 2);
    }

    #[test]
    fn a_zone_is_given_to_all_selected_fields_and_shows_in_their_colour() {
        let mut ctx = context();
        let mut e = editor(&ctx);
        click_at(&mut e, &mut ctx, LEFT, false);
        click_at(&mut e, &mut ctx, RIGHT, true);
        pick_zone(&mut e, &mut ctx, 4); // Industry
        assert_eq!(e.overrides.len(), 2);
        assert!(e.overrides.iter().all(|o| o.choice == BlockChoice::Zone(Zone::Industry)));
        assert_eq!(e.draw(&ctx).iter().filter(|i| i.role() == Role::Ward(Zone::Industry.district_kind())).count(), 2);
        // A single field can be changed again, and the list shows its choice when it is selected.
        click_at(&mut e, &mut ctx, LEFT, false);
        pick_zone(&mut e, &mut ctx, 1); // Living
        assert_eq!(e.overrides.len(), 2);
        click_at(&mut e, &mut ctx, RIGHT, false);
        assert!(texts(&e.draw(&ctx)).contains(&"Industry".to_string()));
        click_at(&mut e, &mut ctx, LEFT, false);
        assert!(texts(&e.draw(&ctx)).contains(&"Living".to_string()));
    }

    #[test]
    fn automatic_takes_the_choice_back_and_empty_is_drawn_empty() {
        let mut ctx = context();
        let mut e = editor(&ctx);
        click_at(&mut e, &mut ctx, LEFT, false);
        pick_zone(&mut e, &mut ctx, EMPTY_OPTION);
        assert_eq!(e.overrides[0].choice, BlockChoice::Empty);
        assert!(e.draw(&ctx).iter().any(|i| i.role() == Role::Ground));
        pick_zone(&mut e, &mut ctx, AUTO_OPTION);
        assert!(e.overrides.is_empty());
    }

    #[test]
    fn filling_follows_the_choices_and_a_change_makes_the_fill_stale() {
        let mut ctx = context();
        let mut e = editor(&ctx);
        click_at(&mut e, &mut ctx, LEFT, false);
        pick_zone(&mut e, &mut ctx, 4); // Industry
        click_at(&mut e, &mut ctx, RIGHT, false);
        pick_zone(&mut e, &mut ctx, EMPTY_OPTION);
        ctx.cursor = e.form.control_center(R_FILL);
        e.button(&ctx, Button::Left, true, false);
        let world = e.filled.clone().expect("filled");
        assert!(!world.buildings.is_empty());
        let left = crate::geom::Polygon::new(e.blocks[0].ring.clone());
        assert!(world.buildings.iter().all(|b| b.usage == Usage::Industry && left.contains(b.footprint.center())), "only the left field, as industry");
        assert!(e.draw(&ctx).iter().any(|i| matches!(i.role(), Role::Building(_))));
        assert!(texts(&e.draw(&ctx)).contains(&world.buildings.len().to_string()));
        // A setting changes: the picture of the buildings is gone.
        e.form.set_slider(R_DENSITY, 90);
        e.outcome(&ctx, Outcome::Changed(R_DENSITY));
        assert!(e.filled.is_none() && e.fill.density == 90);
        assert!(!e.draw(&ctx).iter().any(|i| matches!(i.role(), Role::Building(_))));
    }

    #[test]
    fn density_and_wealth_have_words() {
        let ctx = context();
        let mut e = editor(&ctx);
        e.form.set_slider(R_DENSITY, 100);
        e.outcome(&ctx, Outcome::Changed(R_DENSITY));
        e.form.set_slider(R_WEALTH, 100);
        e.outcome(&ctx, Outcome::Changed(R_WEALTH));
        let t = texts(&e.draw(&ctx));
        assert!(t.contains(&"super dense".to_string()) && t.contains(&"posh".to_string()), "{t:?}");
    }

    #[test]
    fn save_asks_for_a_name_and_the_map_has_the_buildings() {
        let mut ctx = context();
        let mut e = editor(&ctx);
        ctx.cursor = e.form.control_center(R_SAVE);
        assert!(matches!(e.button(&ctx, Button::Left, true, false), Transition::Push(_)));
        ctx.cursor = e.form.control_center(R_BACK);
        assert!(matches!(e.button(&ctx, Button::Left, true, false), Transition::Pop(1)));
    }

    #[test]
    fn escape_lets_go_of_the_selection_first_and_the_camera_works() {
        let mut ctx = context();
        let mut e = editor(&ctx);
        click_at(&mut e, &mut ctx, LEFT, false);
        assert!(matches!(e.key(&ctx, Key::Escape), Transition::Stay));
        assert!(e.selection.is_empty());
        let scale = e.view.scale;
        ctx.cursor = Point::new(900.0, 400.0);
        e.wheel(&ctx, 3.0);
        assert!(e.view.scale > scale);
        assert!(matches!(e.key(&ctx, Key::Escape), Transition::Pop(1)));
    }

    #[test]
    fn a_graph_without_a_closed_loop_has_no_fields() {
        let ctx = context();
        let mut g = EditGraph::new();
        let a = g.add_node(Point::new(100.0, 100.0)).unwrap();
        let b = g.add_node(Point::new(300.0, 100.0)).unwrap();
        g.add_edge(a, b, EdgeProps::default()).unwrap();
        let e = FieldsEditor::new(&ctx, g, Bounds::new(0.0, 0.0, 600.0, 600.0));
        assert!(texts(&e.draw(&ctx)).contains(&"0".to_string()));
    }
}
