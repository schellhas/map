//! The settings: a form with a control for every setting. Every change takes effect at once.

use super::{Context, Dirty, Page, Transition};
use crate::draw::DrawList;
use crate::form::{Control, Entry as FormEntry, Form, Outcome, Row as FormRow};
use crate::game::{Button, Key};
use crate::geom::Point;
use crate::settings::{FontChoice, Settings, FPS_CAP_MAX, FPS_CAP_MIN, FPS_CAP_STEP, RESOLUTIONS};

const TITLE: &str = "Settings";

/// The rows of the form, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setting {
    Font,
    Fullscreen,
    Resolution,
    FpsLimit,
    FpsUnlimited,
    ShowFps,
    Back,
}

const SETTINGS: [Setting; 7] = [Setting::Font, Setting::Fullscreen, Setting::Resolution, Setting::FpsLimit, Setting::FpsUnlimited, Setting::ShowFps, Setting::Back];

fn row_of(setting: Setting) -> usize {
    SETTINGS.iter().position(|&s| s == setting).expect("every setting is a row")
}

pub struct SettingsPage {
    form: Form,
    settings: Settings,
    dirty: Dirty,
}

impl SettingsPage {
    pub fn new(ctx: &Context) -> Self {
        let settings = ctx.settings;
        let mut page = Self { form: build_form(&settings, ctx), settings, dirty: Dirty::new() };
        page.form.cursor_moved(ctx.cursor);
        page
    }

    /// Lets the form handle an input and does what its outcome asks for.
    fn input(&mut self, input: impl FnOnce(&mut Form) -> Outcome) -> Transition {
        let outcome = input(&mut self.form);
        self.dirty.mark();
        match outcome {
            Outcome::Changed(row) => self.take_over(row),
            Outcome::Pressed(row) if SETTINGS[row] == Setting::Back => Transition::Pop(1),
            Outcome::Nothing | Outcome::Pressed(_) | Outcome::Submitted(_) => Transition::Stay,
        }
    }

    /// Takes the new value of a row over into the settings, and keeps the rows that depend on
    /// others right (the resolution means nothing in full screen, and the frame rate limit
    /// nothing while it is switched off).
    fn take_over(&mut self, row: usize) -> Transition {
        let s = &mut self.settings;
        match (SETTINGS[row], &self.form.row(row).control) {
            (Setting::Font, Control::Choice { selected, .. }) => s.font = FontChoice::ALL[*selected],
            (Setting::Fullscreen, Control::Switch { on }) => s.fullscreen = *on,
            (Setting::Resolution, Control::Choice { selected, .. }) => s.resolution = RESOLUTIONS[*selected],
            (Setting::FpsLimit, Control::Slider { value, .. }) => s.set_fps_cap(*value),
            (Setting::FpsUnlimited, Control::Switch { on }) => s.fps_unlimited = *on,
            (Setting::ShowFps, Control::Switch { on }) => s.show_fps = *on,
            _ => return Transition::Stay,
        }
        self.form.set_enabled(row_of(Setting::Resolution), !s.fullscreen);
        self.form.set_enabled(row_of(Setting::FpsLimit), !s.fps_unlimited);
        Transition::Settings(*s)
    }
}

fn build_form(s: &Settings, ctx: &Context) -> Form {
    let entries = vec![
        FormEntry::Heading("General".into()),
        FormEntry::Row(FormRow::new("Font", Control::Choice { options: FontChoice::ALL.iter().map(|f| f.label().to_string()).collect(), selected: FontChoice::ALL.iter().position(|&f| f == s.font).unwrap_or(0) })),
        FormEntry::Heading("Video".into()),
        FormEntry::Row(FormRow::new("Fullscreen", Control::Switch { on: s.fullscreen })),
        FormEntry::Row(FormRow::new("Resolution", Control::Choice { options: RESOLUTIONS.iter().map(|(w, h)| format!("{w} x {h}")).collect(), selected: RESOLUTIONS.iter().position(|&r| r == s.resolution).unwrap_or(0) })),
        FormEntry::Row(FormRow::new("FPS limit", Control::Slider { min: FPS_CAP_MIN, max: FPS_CAP_MAX, step: FPS_CAP_STEP, value: s.fps_cap, suffix: "" })),
        FormEntry::Row(FormRow::new("Unlimited FPS", Control::Switch { on: s.fps_unlimited })),
        FormEntry::Row(FormRow::new("Show FPS", Control::Switch { on: s.show_fps })),
        FormEntry::Row(FormRow::new("Back", Control::Button)),
    ];
    let mut form = Form::on_screen(TITLE, entries, ctx.width_px, ctx.height_px);
    form.set_enabled(row_of(Setting::Resolution), !s.fullscreen);
    form.set_enabled(row_of(Setting::FpsLimit), !s.fps_unlimited);
    form
}

impl Page for SettingsPage {
    fn resize(&mut self, ctx: &Context) {
        self.form.resize(crate::geom::Bounds::new(0.0, 0.0, ctx.width_px, ctx.height_px));
        self.dirty.mark();
    }

    fn cursor_moved(&mut self, ctx: &Context) -> Transition {
        let at = ctx.cursor;
        self.input(|form| form.cursor_moved(at))
    }

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, _shift: bool) -> Transition {
        let at: Point = ctx.cursor;
        match (button, pressed) {
            (Button::Left, true) => self.input(|form| form.press(at)),
            (Button::Left, false) => self.input(|form| {
                form.release();
                Outcome::Nothing
            }),
            _ => Transition::Stay,
        }
    }

    fn key(&mut self, _ctx: &Context, key: Key) -> Transition {
        match key {
            Key::Up => self.form.up(),
            Key::Down => self.form.down(),
            Key::Left => return self.input(Form::left),
            Key::Right => return self.input(Form::right),
            Key::Enter => return self.input(Form::enter),
            // Escape closes an open list first; only then it leaves.
            Key::Escape if self.form.close_list() => {}
            Key::Escape => return Transition::Pop(1),
            Key::Backspace => return Transition::Stay,
        }
        self.dirty.mark();
        Transition::Stay
    }

    fn draw(&self, _ctx: &Context) -> DrawList {
        self.form.draw()
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creator::store::MapStore;

    fn context() -> Context {
        Context { settings: Settings::default(), store: MapStore::new(std::env::temp_dir().join("oberbefehlshaber-unused")), seed: 1, width_px: 1280.0, height_px: 800.0, cursor: Point::new(1.0, 1.0), fps: 0 }
    }

    fn click(page: &mut SettingsPage, ctx: &mut Context, at: Point) -> Transition {
        ctx.cursor = at;
        let down = page.button(ctx, Button::Left, true, false);
        let up = page.button(ctx, Button::Left, false, false);
        if matches!(down, Transition::Stay) { up } else { down }
    }

    fn click_row(page: &mut SettingsPage, ctx: &mut Context, row: usize) -> Transition {
        let at = page.form.control_center(row);
        click(page, ctx, at)
    }

    fn changed(t: Transition) -> Option<Settings> {
        if let Transition::Settings(s) = t { Some(s) } else { None }
    }

    #[test]
    fn the_form_shows_the_current_settings_with_the_dependent_rows_dimmed() {
        let ctx = Context { settings: Settings { fullscreen: true, fps_unlimited: false, fps_cap: 140, font: FontChoice::Mono, ..Settings::default() }, ..context() };
        let page = SettingsPage::new(&ctx);
        assert!(!page.form.row(row_of(Setting::Resolution)).enabled, "full screen: the resolution is dimmed");
        assert!(page.form.row(row_of(Setting::FpsLimit)).enabled);
        assert!(matches!(page.form.row(row_of(Setting::Font)).control, Control::Choice { selected: 1, .. }));
        assert!(matches!(page.form.row(row_of(Setting::FpsLimit)).control, Control::Slider { value: 140, .. }));
    }

    #[test]
    fn a_font_is_picked_from_a_list_and_reported() {
        let mut ctx = context();
        let mut page = SettingsPage::new(&ctx);
        let row = row_of(Setting::Font);
        click_row(&mut page, &mut ctx, row);
        let option = page.form.option_center(row, 1);
        let new = changed(click(&mut page, &mut ctx, option)).expect("a change");
        assert_eq!(new.font, FontChoice::Mono);
    }

    #[test]
    fn the_resolution_list_has_every_size_and_a_choice_is_reported() {
        let mut ctx = context();
        let mut page = SettingsPage::new(&ctx);
        let row = row_of(Setting::Resolution);
        click_row(&mut page, &mut ctx, row);
        let picture = page.draw(&ctx);
        for (w, h) in RESOLUTIONS {
            let wanted = format!("{w} x {h}");
            assert!(picture.iter().any(|i| matches!(i, crate::draw::Item::Text { text, .. } if text.ends_with(&wanted))), "{wanted}");
        }
        let option = page.form.option_center(row, 4);
        assert_eq!(changed(click(&mut page, &mut ctx, option)).map(|s| s.resolution), Some(RESOLUTIONS[4]));
    }

    #[test]
    fn fullscreen_dims_the_resolution_and_the_slider_follows_the_unlimited_switch() {
        let mut ctx = context();
        let mut page = SettingsPage::new(&ctx);
        click_row(&mut page, &mut ctx, row_of(Setting::Fullscreen));
        assert!(!page.form.row(row_of(Setting::Resolution)).enabled);
        click_row(&mut page, &mut ctx, row_of(Setting::Resolution));
        assert!(!page.form.is_open(), "a dimmed row does not open");
        assert!(!page.form.row(row_of(Setting::FpsLimit)).enabled, "unlimited by default");
        let new = changed(click_row(&mut page, &mut ctx, row_of(Setting::FpsUnlimited))).expect("change");
        assert_eq!(new.fps_limit(), Some(new.fps_cap));
        assert!(page.form.row(row_of(Setting::FpsLimit)).enabled);
    }

    #[test]
    fn the_slider_sets_the_cap_by_click_and_drag() {
        let mut ctx = context();
        let mut page = SettingsPage::new(&ctx);
        click_row(&mut page, &mut ctx, row_of(Setting::FpsUnlimited));
        let row = row_of(Setting::FpsLimit);
        let (from, to) = page.form.slider_track(row);
        let y = page.form.control_center(row).y;
        ctx.cursor = Point::new(to, y);
        let first = page.button(&ctx, Button::Left, true, false);
        assert_eq!(changed(first).map(|s| s.fps_cap), Some(FPS_CAP_MAX));
        ctx.cursor = Point::new(from, y);
        assert_eq!(changed(page.cursor_moved(&ctx)).map(|s| s.fps_cap), Some(FPS_CAP_MIN));
        page.button(&ctx, Button::Left, false, false);
        ctx.cursor = Point::new(to, y);
        assert!(changed(page.cursor_moved(&ctx)).is_none(), "a released slider is not dragged");
    }

    #[test]
    fn escape_closes_a_list_first_then_leaves_and_back_leaves() {
        let mut ctx = context();
        let mut page = SettingsPage::new(&ctx);
        click_row(&mut page, &mut ctx, row_of(Setting::Font));
        assert!(page.form.is_open());
        assert!(matches!(page.key(&ctx, Key::Escape), Transition::Stay) && !page.form.is_open());
        assert!(matches!(page.key(&ctx, Key::Escape), Transition::Pop(1)));
        let back = page.form.control_center(row_of(Setting::Back));
        assert!(matches!(click(&mut page, &mut ctx, back), Transition::Pop(1)));
    }

    #[test]
    fn the_keyboard_changes_values() {
        let mut ctx = context();
        ctx.cursor = Point::new(1.0, 1.0);
        let mut page = SettingsPage::new(&ctx);
        assert_eq!(page.form.focused(), 0);
        page.key(&ctx, Key::Enter);
        page.key(&ctx, Key::Down);
        let new = changed(page.key(&ctx, Key::Enter)).expect("the list option is chosen");
        assert_eq!(new.font, FontChoice::Mono);
        page.key(&ctx, Key::Down);
        let new = changed(page.key(&ctx, Key::Enter)).expect("fullscreen is flipped");
        assert!(new.fullscreen);
    }
}
