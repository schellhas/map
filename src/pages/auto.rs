//! The automatic map creator. On the left a panel with settings, on the right a preview of the map
//! that the settings make: nodes (junctions) and edges (streets) of the network, and later the
//! buildings. Two steps: first the network, then the buildings. A street can be clicked to see it.

use super::dialogs::NameDialog;
use super::{Context, Dirty, Page, Transition};
use crate::creator::fill::{build, Built, FillParams, Zone};
use crate::creator::mix::Mix;
use crate::creator::network::{generate, Network, NetworkParams, DEGREES};
use crate::draw::{DrawList, Item};
use crate::form::{Control, Entry as FormEntry, Form, FormStyle, Outcome, Row};
use crate::game::{Button, Game, Key};
use crate::geom::Bounds;
use crate::theme::Role;
use crate::world::World;

/// Half the side of the square that marks a junction, in pixels.
const NODE_RADIUS_PX: f32 = 3.0;

/// The sizes of the map: width and height in metres, and the name.
const SIZES: [(f32, f32, &str); 3] = [(1000.0, 750.0, "Small 1 x 0.75 km"), (2000.0, 1500.0, "Medium 2 x 1.5 km"), (4000.0, 3000.0, "Large 4 x 3 km")];
const DEFAULT_SIZE: usize = 1;
/// Junctions per square kilometre: the range of the slider and where it starts.
const DENSITY_MIN: u32 = 20;
const DENSITY_MAX: u32 = 400;
const DENSITY_STEP: u32 = 10;
const DEFAULT_DENSITY: u32 = 110;
const DEFAULT_RIGHT_ANGLES: u32 = 40;
/// The shares of junctions with 1, 2, 3, 4, 5 and 6 or more roads that a new editor starts with.
const DEFAULT_DEGREES: [u32; DEGREES] = [5, 20, 40, 25, 8, 2];

/// The words for the density and wealth sliders (0 to 100 in as many steps).
pub(super) const DENSITY_WORDS: [&str; 6] = ["very scarce", "scarce", "loose", "normal", "dense", "super dense"];
pub(super) const WEALTH_WORDS: [&str; 6] = ["run down", "poor", "modest", "comfortable", "wealthy", "posh"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Network,
    Buildings,
}

// The rows of the network step, counted over the rows (not the headings).
const N_SIZE: usize = 0;
const N_DENSITY: usize = 1;
const N_DEGREE_0: usize = 2;
const N_RIGHT: usize = N_DEGREE_0 + DEGREES;
const N_NEW_LAYOUT: usize = N_RIGHT + 1;
const N_INFO_NODES: usize = N_NEW_LAYOUT + 1;
const N_INFO_RIGHT: usize = N_INFO_NODES + 1;
const N_INFO_DEGREES: usize = N_INFO_RIGHT + 1;
const N_NEXT: usize = N_INFO_DEGREES + 1;
const N_SAVE: usize = N_NEXT + 1;
const N_BACK: usize = N_SAVE + 1;

// The rows of the buildings step.
const B_ZONE_0: usize = 0;
const B_DENSITY: usize = Zone::ALL.len();
const B_DENSITY_WORD: usize = B_DENSITY + 1;
const B_BUILDING_SIZE: usize = B_DENSITY_WORD + 1;
const B_BUILDING_SIZE_WORD: usize = B_BUILDING_SIZE + 1;
const B_WEALTH: usize = B_BUILDING_SIZE_WORD + 1;
const B_WEALTH_WORD: usize = B_WEALTH + 1;
const B_REROLL: usize = B_WEALTH_WORD + 1;
const B_INFO_COUNT: usize = B_REROLL + 1;
const B_INFO_ZONES: usize = B_INFO_COUNT + 1;
const B_PREVIOUS: usize = B_INFO_ZONES + 1;
const B_SAVE: usize = B_PREVIOUS + 1;
const B_BACK: usize = B_SAVE + 1;

/// Where a mouse button that is held down started: the panel or the map.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Panel,
    Map,
}

pub struct AutoEditor {
    stage: Stage,
    size: usize,
    density: u32,
    degrees: Mix,
    right_angles: u32,
    network_seed: u64,
    build_seed: u64,
    fill: FillParams,
    network: Network,
    built: Built,
    form: Form,
    game: Game,
    /// Where the mouse button went down.
    pressed_in: Option<Target>,
    /// A setting changed while the mouse was held; the map is made when it is let go.
    pending: bool,
    dirty: Dirty,
}

impl AutoEditor {
    pub fn new(ctx: &Context) -> Self {
        let (width, height, _) = SIZES[DEFAULT_SIZE];
        let degrees = Mix::new(&DEFAULT_DEGREES);
        let network_seed = ctx.seed;
        let fill = FillParams::default();
        let network = generate(&NetworkParams { width_m: width, height_m: height, nodes_per_km2: DEFAULT_DENSITY as f32, degree_mix: degrees.clone(), right_angle_percent: DEFAULT_RIGHT_ANGLES, seed: network_seed });
        let built = build(&network, None, network_seed);
        let mut game = Game::new(built.world.clone(), ctx.width_px, ctx.height_px);
        game.set_fine_picking(true);
        game.set_show_labels(false);
        game.set_show_fps(ctx.settings.show_fps);
        let form = Self::form_for(Stage::Network, ctx, &degrees, &fill, DEFAULT_SIZE, DEFAULT_DENSITY, DEFAULT_RIGHT_ANGLES);
        let mut editor = Self {
            stage: Stage::Network,
            size: DEFAULT_SIZE,
            density: DEFAULT_DENSITY,
            degrees,
            right_angles: DEFAULT_RIGHT_ANGLES,
            network_seed,
            build_seed: network_seed,
            fill,
            network,
            built,
            form,
            game,
            pressed_in: None,
            pending: false,
            dirty: Dirty::new(),
        };
        editor.show_world(ctx);
        editor
    }

    // ---- the map ----

    fn panel(ctx: &Context) -> Bounds {
        super::side_panel(ctx)
    }

    fn preview(ctx: &Context) -> Bounds {
        super::preview_area(ctx)
    }

    fn world(&self) -> &World {
        &self.built.world
    }

    /// Makes the map from the settings of the step, and shows it.
    fn regenerate(&mut self, ctx: &Context) {
        let (width, height, _) = SIZES[self.size];
        self.network = generate(&NetworkParams {
            width_m: width,
            height_m: height,
            nodes_per_km2: self.density as f32,
            degree_mix: self.degrees.clone(),
            right_angle_percent: self.right_angles,
            seed: self.network_seed,
        });
        self.rebuild(ctx);
    }

    /// Makes the world (streets, and buildings in the second step) from the network.
    fn rebuild(&mut self, ctx: &Context) {
        let fill = (self.stage == Stage::Buildings).then_some(&self.fill);
        self.built = build(&self.network, fill, self.build_seed);
        self.show_world(ctx);
    }

    fn show_world(&mut self, ctx: &Context) {
        self.game.replace_world(self.built.world.clone(), Self::preview(ctx));
        self.refresh_info();
        self.dirty.mark();
    }

    // ---- the panel ----

    fn form_for(stage: Stage, ctx: &Context, degrees: &Mix, fill: &FillParams, size: usize, density: u32, right: u32) -> Form {
        let entries = match stage {
            Stage::Network => {
                let mut entries = vec![
                    FormEntry::Heading("Network".into()),
                    FormEntry::Row(Row::new("Map size", Control::Choice { options: SIZES.iter().map(|s| s.2.to_string()).collect(), selected: size })),
                    FormEntry::Row(Row::new("Density /km2", Control::Slider { min: DENSITY_MIN, max: DENSITY_MAX, step: DENSITY_STEP, value: density, suffix: "" })),
                    FormEntry::Heading("Roads per junction".into()),
                ];
                for i in 0..DEGREES {
                    let label = if i == 0 { "1 road".to_string() } else if i + 1 == DEGREES { format!("{}+ roads", i + 1) } else { format!("{} roads", i + 1) };
                    entries.push(FormEntry::Row(Row::new(&label, Control::Slider { min: 0, max: 100, step: 1, value: degrees.share(i), suffix: "%" })));
                }
                entries.extend([
                    FormEntry::Heading("Angles".into()),
                    FormEntry::Row(Row::new("Right angles", Control::Slider { min: 0, max: 100, step: 1, value: right, suffix: "%" })),
                    FormEntry::Row(Row::new("New layout", Control::Button)),
                    FormEntry::Row(Row::new("Junctions", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("Right angles", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("Roads got", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("Buildings >", Control::Button)),
                    FormEntry::Row(Row::new("Save map", Control::Button)),
                    FormEntry::Row(Row::new("Back", Control::Button)),
                ]);
                entries
            }
            Stage::Buildings => {
                let mut entries = vec![FormEntry::Heading("Zones".into())];
                for (i, zone) in Zone::ALL.iter().enumerate() {
                    entries.push(FormEntry::Row(Row::new(zone.label(), Control::Slider { min: 0, max: 100, step: 1, value: fill.zones.share(i), suffix: "%" })));
                }
                entries.extend([
                    FormEntry::Heading("Character".into()),
                    FormEntry::Row(Row::new("Density", Control::Slider { min: 0, max: 100, step: 1, value: fill.density, suffix: "" })),
                    FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("Building size", Control::Slider { min: 0, max: 100, step: 1, value: fill.building_size, suffix: "" })),
                    FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("Wealth", Control::Slider { min: 0, max: 100, step: 1, value: fill.wealth, suffix: "" })),
                    FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("New fill", Control::Button)),
                    FormEntry::Row(Row::new("Buildings", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("Zones got", Control::Info { text: String::new() })),
                    FormEntry::Row(Row::new("< Network", Control::Button)),
                    FormEntry::Row(Row::new("Save map", Control::Button)),
                    FormEntry::Row(Row::new("Back", Control::Button)),
                ]);
                entries
            }
        };
        let title = if stage == Stage::Network { "Auto: network" } else { "Auto: buildings" };
        Form::new(title, entries, Self::panel(ctx), FormStyle::PANEL)
    }

    /// Writes what the map is really like into the info rows.
    fn refresh_info(&mut self) {
        match self.stage {
            Stage::Network => {
                let stats = self.network.stats();
                self.form.set_info(N_INFO_NODES, &format!("{} ({:.0} /km2)", stats.nodes, stats.nodes_per_km2));
                self.form.set_info(N_INFO_RIGHT, &format!("{:.0} %", stats.right_angle_share * 100.0));
                let shares: Vec<String> = stats.degree_shares.iter().map(|s| format!("{:.0}", s * 100.0)).collect();
                self.form.set_info(N_INFO_DEGREES, &shares.join("/"));
            }
            Stage::Buildings => {
                self.form.set_info(B_DENSITY_WORD, word(&DENSITY_WORDS, self.fill.density));
                self.form.set_info(B_BUILDING_SIZE_WORD, &format!("{:.0} m² per plot", crate::creator::fill::typical_plot_area_m2(self.fill.building_size)));
                self.form.set_info(B_WEALTH_WORD, word(&WEALTH_WORDS, self.fill.wealth));
                self.form.set_info(B_INFO_COUNT, &self.world().buildings.len().to_string());
                let shares: Vec<String> = self.built.zone_shares.iter().map(|s| format!("{:.0}", s * 100.0)).collect();
                self.form.set_info(B_INFO_ZONES, &shares.join("/"));
            }
        }
    }

    fn switch_stage(&mut self, ctx: &Context, stage: Stage) {
        self.stage = stage;
        self.form = Self::form_for(stage, ctx, &self.degrees, &self.fill, self.size, self.density, self.right_angles);
        self.form.cursor_moved(ctx.cursor);
        self.rebuild(ctx);
    }

    /// A row of the panel changed its value: take it over, and make the map again (at once for the
    /// keyboard, when the mouse is let go for a slider that is dragged).
    fn changed(&mut self, ctx: &Context, row: usize) {
        match self.stage {
            Stage::Network => match row {
                N_SIZE => {
                    if let Control::Choice { selected, .. } = self.form.row(row).control {
                        self.size = selected;
                    }
                }
                N_DENSITY => {
                    if let Control::Slider { value, .. } = self.form.row(row).control {
                        self.density = value;
                    }
                }
                N_RIGHT => {
                    if let Control::Slider { value, .. } = self.form.row(row).control {
                        self.right_angles = value;
                    }
                }
                r if (N_DEGREE_0..N_DEGREE_0 + DEGREES).contains(&r) => {
                    if let Control::Slider { value, .. } = self.form.row(r).control {
                        self.degrees.set(r - N_DEGREE_0, value);
                        // The other shares moved with it.
                        for i in 0..DEGREES {
                            self.form.set_slider(N_DEGREE_0 + i, self.degrees.share(i));
                        }
                    }
                }
                _ => return,
            },
            Stage::Buildings => match row {
                r if (B_ZONE_0..B_ZONE_0 + Zone::ALL.len()).contains(&r) => {
                    if let Control::Slider { value, .. } = self.form.row(r).control {
                        self.fill.zones.set(r - B_ZONE_0, value);
                        for i in 0..Zone::ALL.len() {
                            self.form.set_slider(B_ZONE_0 + i, self.fill.zones.share(i));
                        }
                    }
                }
                B_DENSITY => {
                    if let Control::Slider { value, .. } = self.form.row(row).control {
                        self.fill.density = value;
                    }
                }
                B_BUILDING_SIZE => {
                    if let Control::Slider { value, .. } = self.form.row(row).control {
                        self.fill.building_size = value;
                    }
                }
                B_WEALTH => {
                    if let Control::Slider { value, .. } = self.form.row(row).control {
                        self.fill.wealth = value;
                    }
                }
                _ => return,
            },
        }
        if self.pressed_in == Some(Target::Panel) {
            self.pending = true;
        } else {
            self.remake(ctx);
        }
        self.dirty.mark();
    }

    /// Makes the map again after the settings of the step changed.
    fn remake(&mut self, ctx: &Context) {
        self.pending = false;
        match self.stage {
            Stage::Network => self.regenerate(ctx),
            Stage::Buildings => self.rebuild(ctx),
        }
    }

    /// What a button of the panel does.
    fn pressed(&mut self, ctx: &Context, row: usize) -> Transition {
        match (self.stage, row) {
            (Stage::Network, N_NEW_LAYOUT) => {
                self.network_seed += 1;
                self.build_seed += 1;
                self.regenerate(ctx);
            }
            (Stage::Network, N_NEXT) => self.switch_stage(ctx, Stage::Buildings),
            (Stage::Buildings, B_REROLL) => {
                self.build_seed += 1;
                self.rebuild(ctx);
            }
            (Stage::Buildings, B_PREVIOUS) => self.switch_stage(ctx, Stage::Network),
            (Stage::Network, N_SAVE) | (Stage::Buildings, B_SAVE) => return Transition::Push(Box::new(NameDialog::save(ctx, self.world().clone()))),
            (Stage::Network, N_BACK) | (Stage::Buildings, B_BACK) => return Transition::Pop(1),
            _ => {}
        }
        self.dirty.mark();
        Transition::Stay
    }

    fn outcome(&mut self, ctx: &Context, outcome: Outcome) -> Transition {
        self.dirty.mark();
        match outcome {
            Outcome::Changed(row) => {
                self.changed(ctx, row);
                Transition::Stay
            }
            Outcome::Pressed(row) => self.pressed(ctx, row),
            Outcome::Nothing | Outcome::Submitted(_) => Transition::Stay,
        }
    }

}

/// The word for a value from 0 to 100 among `words`, that are evenly spread over the range.
pub(super) fn word(words: &[&'static str], value: u32) -> &'static str {
    words[((value as usize * words.len()) / 101).min(words.len() - 1)]
}

impl Page for AutoEditor {
    fn resize(&mut self, ctx: &Context) {
        self.game.resize(ctx.width_px, ctx.height_px);
        self.form.resize(Self::panel(ctx));
        self.game.fit_to(Self::preview(ctx));
        self.dirty.mark();
    }

    fn cursor_moved(&mut self, ctx: &Context) -> Transition {
        // A mouse button that went down in one place keeps its target until it is let go.
        let target = self.pressed_in.unwrap_or(if Self::panel(ctx).contains(ctx.cursor) { Target::Panel } else { Target::Map });
        self.dirty.mark();
        match target {
            Target::Panel => {
                let outcome = self.form.cursor_moved(ctx.cursor);
                self.outcome(ctx, outcome)
            }
            Target::Map => {
                self.game.cursor_moved(ctx.cursor);
                Transition::Stay
            }
        }
    }

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, shift: bool) -> Transition {
        self.dirty.mark();
        if pressed {
            let target = if Self::panel(ctx).contains(ctx.cursor) { Target::Panel } else { Target::Map };
            self.pressed_in = Some(target);
            return match target {
                Target::Panel if button == Button::Left => {
                    let outcome = self.form.press(ctx.cursor);
                    self.outcome(ctx, outcome)
                }
                Target::Panel => Transition::Stay,
                Target::Map => {
                    self.game.cursor_moved(ctx.cursor);
                    self.game.button(button, true, shift);
                    Transition::Stay
                }
            };
        }
        match self.pressed_in.take() {
            Some(Target::Panel) => {
                self.form.release();
                if self.pending {
                    self.remake(ctx);
                }
            }
            Some(Target::Map) => self.game.button(button, false, shift),
            None => {}
        }
        Transition::Stay
    }

    fn wheel(&mut self, ctx: &Context, notches: f32) {
        if !Self::panel(ctx).contains(ctx.cursor) {
            self.game.wheel(notches);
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
                // A selected street is let go first; only then the page is left.
                if !self.game.selection().is_empty() {
                    self.game.key(Key::Escape);
                    return Transition::Stay;
                }
                return Transition::Pop(1);
            }
            Key::Backspace => Outcome::Nothing,
        };
        self.outcome(ctx, outcome)
    }

    fn sync(&mut self, ctx: &Context) {
        self.game.set_fps(ctx.fps);
        if self.game.show_fps() != ctx.settings.show_fps {
            self.game.set_show_fps(ctx.settings.show_fps);
        }
    }

    fn draw(&self, ctx: &Context) -> DrawList {
        let mut list = self.game.draw();
        if self.stage == Stage::Network {
            let view = self.game.view();
            let screen = Bounds::new(0.0, 0.0, ctx.width_px, ctx.height_px);
            for &node in &self.network.nodes {
                let at = view.to_screen(node);
                if screen.contains(at) {
                    list.push(Item::Fill {
                        points: Bounds::new(at.x - NODE_RADIUS_PX, at.y - NODE_RADIUS_PX, 2.0 * NODE_RADIUS_PX, 2.0 * NODE_RADIUS_PX).to_polygon().points,
                        role: Role::Node,
                    });
                }
            }
        }
        let panel = Self::panel(ctx);
        list.push(Item::Fill { points: panel.to_polygon().points, role: Role::Panel });
        list.extend(self.form.draw());
        list
    }

    fn take_dirty(&mut self) -> bool {
        self.game.take_dirty() | self.dirty.take()
    }

    /// The game inside draws the counter.
    fn shows_fps(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creator::store::MapStore;
    use crate::geom::Point;
    use crate::select::Object;
    use crate::settings::Settings;

    fn context() -> Context {
        Context {
            settings: Settings::default(),
            store: MapStore::new(std::env::temp_dir().join("oberbefehlshaber-auto-unused")),
            seed: 5,
            width_px: 1280.0,
            height_px: 800.0,
            cursor: Point::new(900.0, 400.0),
            fps: 0,
        }
    }

    fn texts(list: &DrawList) -> Vec<String> {
        list.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect()
    }

    impl AutoEditor {
        /// The street that is selected on the map, if one is.
        fn selected_road(&self) -> Option<crate::world::Id> {
            self.game.selection().iter().find_map(|o| if let Object::Road(id) = o { Some(*id) } else { None })
        }
    }

    fn click(editor: &mut AutoEditor, ctx: &mut Context, at: Point) -> Transition {
        ctx.cursor = at;
        // A button reacts when it goes down, a list entry when it is let go: the first reaction counts.
        let down = editor.button(ctx, Button::Left, true, false);
        let up = editor.button(ctx, Button::Left, false, false);
        if matches!(down, Transition::Stay) { up } else { down }
    }

    #[test]
    fn the_editor_starts_with_a_network_and_shows_the_panel_and_the_nodes() {
        let ctx = context();
        let editor = AutoEditor::new(&ctx);
        let picture = editor.draw(&ctx);
        let t = texts(&picture);
        for wanted in ["Auto: network", "Map size", "Medium 2 x 1.5 km", "Density /km2", "1 road", "6+ roads", "Right angles", "New layout", "Buildings >", "Save map", "Back"] {
            assert!(t.iter().any(|x| x == wanted), "no {wanted}: {t:?}");
        }
        assert_eq!(picture.iter().filter(|i| i.role() == Role::Node).count(), editor.network.nodes.len().min(picture.iter().filter(|i| i.role() == Role::Node).count()));
        assert!(picture.iter().filter(|i| i.role() == Role::Node).count() > 50, "the junctions are drawn");
        assert!(editor.world().buildings.is_empty() && !editor.world().roads.is_empty());
    }

    #[test]
    fn the_info_rows_tell_what_the_network_is_really_like() {
        let ctx = context();
        let editor = AutoEditor::new(&ctx);
        let t = texts(&editor.draw(&ctx));
        assert!(t.iter().any(|x| x.contains("/km2)")), "{t:?}");
        assert!(t.iter().any(|x| x.ends_with(" %") && x.chars().next().is_some_and(|c| c.is_ascii_digit())));
        assert!(t.iter().any(|x| x.split('/').count() == DEGREES));
    }

    #[test]
    fn the_degree_sliders_are_linked_and_always_add_up_to_one_hundred() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        editor.form.cursor_moved(editor.form.control_center(N_DEGREE_0 + 3));
        ctx.cursor = editor.form.control_center(N_DEGREE_0 + 3);
        let before = editor.degrees.clone();
        editor.key(&ctx, Key::Right);
        assert_eq!(editor.degrees.share(3), before.share(3) + 1);
        let shares: Vec<u32> = (0..DEGREES).map(|i| match editor.form.row(N_DEGREE_0 + i).control { Control::Slider { value, .. } => value, _ => unreachable!() }).collect();
        assert_eq!(shares.iter().sum::<u32>(), 100, "{shares:?}");
        assert_eq!(shares, editor.degrees.shares());
    }

    #[test]
    fn a_changed_setting_makes_the_network_again_at_once_with_the_keyboard() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let before = editor.network.clone();
        ctx.cursor = editor.form.control_center(N_DENSITY);
        editor.form.cursor_moved(ctx.cursor);
        (0..5).for_each(|_| {
            editor.key(&ctx, Key::Right);
        });
        assert_eq!(editor.density, DEFAULT_DENSITY + 50);
        assert!(editor.network.nodes.len() > before.nodes.len(), "a denser network has more junctions");
        assert_eq!(editor.world().roads.len(), editor.network.edges.len());
    }

    #[test]
    fn a_slider_that_is_dragged_makes_the_network_when_the_mouse_is_let_go() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let before = editor.network.nodes.len();
        let (from, to) = editor.form.slider_track(N_DENSITY);
        let y = editor.form.control_center(N_DENSITY).y;
        ctx.cursor = Point::new(to, y);
        editor.button(&ctx, Button::Left, true, false);
        ctx.cursor = Point::new((from + to) / 2.0, y);
        editor.cursor_moved(&ctx);
        assert_eq!(editor.network.nodes.len(), before, "nothing is made while the slider is held");
        editor.button(&ctx, Button::Left, false, false);
        assert_ne!(editor.network.nodes.len(), before);
        assert!(editor.density > DENSITY_MIN && editor.density < DENSITY_MAX);
    }

    #[test]
    fn a_new_layout_is_another_network_with_the_same_settings() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let before = editor.network.clone();
        let at = editor.form.control_center(N_NEW_LAYOUT);
        click(&mut editor, &mut ctx, at);
        assert_ne!(editor.network, before);
        assert_eq!(editor.density, DEFAULT_DENSITY);
    }

    #[test]
    fn the_map_size_is_chosen_from_a_list() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let at = editor.form.control_center(N_SIZE);
        click(&mut editor, &mut ctx, at);
        let option = editor.form.option_center(N_SIZE, 0);
        click(&mut editor, &mut ctx, option);
        assert_eq!(editor.world().bounds, Bounds::new(0.0, 0.0, 1000.0, 750.0));
    }

    #[test]
    fn a_street_that_is_clicked_is_selected_and_described() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let road = editor.world().roads.iter().max_by(|a, b| a.path[0].distance(a.path[1]).total_cmp(&b.path[0].distance(b.path[1]))).expect("a road").clone();
        let middle = road.path[0].lerp(road.path[1], 0.5);
        let at = editor.game.view().to_screen(middle);
        click(&mut editor, &mut ctx, at);
        assert_eq!(editor.selected_road(), Some(road.id));
        assert!(editor.game.selection().iter().any(|o| *o == Object::Road(road.id)));
        let t = texts(&editor.draw(&ctx));
        assert!(t.iter().any(|x| x.contains(&road.name)), "the street is described: {t:?}");
        // Escape lets the street go first.
        assert!(matches!(editor.key(&ctx, Key::Escape), Transition::Stay));
        assert!(editor.selected_road().is_none());
        assert!(matches!(editor.key(&ctx, Key::Escape), Transition::Pop(1)));
    }

    #[test]
    fn a_click_on_the_panel_does_not_select_anything_on_the_map() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        click(&mut editor, &mut ctx, Point::new(10.0, 790.0));
        assert!(editor.game.selection().is_empty());
    }

    #[test]
    fn the_second_step_fills_the_blocks_and_shows_its_own_panel() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let streets = editor.world().roads.clone();
        let at = editor.form.control_center(N_NEXT);
        click(&mut editor, &mut ctx, at);
        assert_eq!(editor.stage, Stage::Buildings);
        assert!(editor.world().buildings.len() > 100);
        assert_eq!(editor.world().roads, streets, "the streets stay as they were");
        let t = texts(&editor.draw(&ctx));
        for wanted in ["Auto: buildings", "Living", "Commercial", "Office", "Industry", "Services", "Culture", "Density", "Wealth", "New fill", "< Network", "Save map"] {
            assert!(t.iter().any(|x| x == wanted), "no {wanted}: {t:?}");
        }
        assert!(!editor.draw(&ctx).iter().any(|i| i.role() == Role::Node), "the junctions are only drawn for the network");
    }

    #[test]
    fn the_zone_sliders_are_linked_and_the_zones_follow_them() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let at = editor.form.control_center(N_NEXT);
        click(&mut editor, &mut ctx, at);
        ctx.cursor = editor.form.control_center(B_ZONE_0 + 3);
        editor.form.cursor_moved(ctx.cursor);
        editor.form.set_slider(B_ZONE_0 + 3, 40);
        editor.changed(&ctx, B_ZONE_0 + 3);
        assert_eq!(editor.fill.zones.share(3), 40);
        assert_eq!(editor.fill.zones.shares().iter().sum::<u32>(), 100);
        assert!((editor.built.zone_shares[3] - 0.40).abs() < 0.12, "industry is asked for 40 %: {:?}", editor.built.zone_shares);
    }

    #[test]
    fn density_and_wealth_have_words_and_change_the_buildings() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let at = editor.form.control_center(N_NEXT);
        click(&mut editor, &mut ctx, at);
        let t = texts(&editor.draw(&ctx));
        assert!(t.contains(&"loose".to_string()) && t.contains(&"modest".to_string()), "{t:?}");
        let normal = editor.world().buildings.len();
        editor.form.set_slider(B_DENSITY, 100);
        editor.changed(&ctx, B_DENSITY);
        assert!(editor.world().buildings.len() > normal);
        assert!(texts(&editor.draw(&ctx)).contains(&"super dense".to_string()));
        assert_eq!(word(&DENSITY_WORDS, 0), "very scarce");
        assert_eq!(word(&DENSITY_WORDS, 100), "super dense");
        assert_eq!(word(&WEALTH_WORDS, 100), "posh");
    }

    #[test]
    fn going_back_to_the_network_keeps_the_settings() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let at = editor.form.control_center(N_NEXT);
        click(&mut editor, &mut ctx, at);
        editor.form.set_slider(B_DENSITY, 80);
        editor.changed(&ctx, B_DENSITY);
        let at = editor.form.control_center(B_PREVIOUS);
        click(&mut editor, &mut ctx, at);
        assert_eq!(editor.stage, Stage::Network);
        assert!(editor.world().buildings.is_empty());
        let at = editor.form.control_center(N_NEXT);
        click(&mut editor, &mut ctx, at);
        assert_eq!(editor.fill.density, 80);
    }

    #[test]
    fn save_and_back_buttons() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let at = editor.form.control_center(N_SAVE);
        assert!(matches!(click(&mut editor, &mut ctx, at), Transition::Push(_)));
        let at = editor.form.control_center(N_BACK);
        assert!(matches!(click(&mut editor, &mut ctx, at), Transition::Pop(1)));
    }

    #[test]
    fn the_map_can_be_zoomed_but_not_by_the_wheel_over_the_panel() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        let scale = editor.game.view().scale;
        ctx.cursor = Point::new(10.0, 10.0);
        editor.wheel(&ctx, 3.0);
        assert_eq!(editor.game.view().scale, scale);
        ctx.cursor = Point::new(900.0, 400.0);
        editor.wheel(&ctx, 3.0);
        assert!(editor.game.view().scale > scale);
    }

    #[test]
    fn the_whole_map_is_seen_in_the_preview_and_not_under_the_panel() {
        let ctx = context();
        let editor = AutoEditor::new(&ctx);
        let preview = AutoEditor::preview(&ctx);
        let (a, b) = (editor.game.view().to_screen(editor.world().bounds.min), editor.game.view().to_screen(editor.world().bounds.max));
        assert!(a.x >= preview.min.x - 1.0 && b.x <= preview.max.x + 1.0 && a.y >= -1.0 && b.y <= ctx.height_px + 1.0, "{a:?} {b:?} in {preview:?}");
    }

    #[test]
    fn the_editor_follows_a_resize() {
        let mut ctx = context();
        let mut editor = AutoEditor::new(&ctx);
        ctx.width_px = 1920.0;
        ctx.height_px = 1080.0;
        editor.resize(&ctx);
        let preview = AutoEditor::preview(&ctx);
        let b = editor.game.view().to_screen(editor.world().bounds.max);
        assert!(b.x <= preview.max.x + 1.0);
    }
}
