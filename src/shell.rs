//! The program around the pages: it keeps the stack of pages (the one on top gets the input), moves
//! between them by what the pages ask for, and reports what the window has to do (apply new
//! settings, quit). Like the pages it has no window: the window backend forwards events and paints
//! `draw`.

use crate::creator::store::MapStore;
use crate::draw::DrawList;
use crate::game::{Button, Key};
use crate::geom::Point;
use crate::pages::{Context, MainMenu, Page, Transition};
use crate::settings::Settings;
use crate::ui;

pub struct Shell {
    ctx: Context,
    /// The pages, the first is the main menu and the last is the one that is shown.
    stack: Vec<Box<dyn Page>>,
    /// Set when the settings were changed; the window takes it, applies the settings and saves them.
    settings_changed: bool,
    quit: bool,
    dirty: bool,
}

impl Shell {
    /// Starts in the main menu. `seed` makes the "new random world".
    pub fn new(seed: u64, settings: Settings, store: MapStore, width_px: f32, height_px: f32) -> Self {
        let ctx = Context { settings, store, seed, width_px, height_px, cursor: Point::default(), fps: 0 };
        let menu = MainMenu::new(&ctx);
        Self { ctx, stack: vec![Box::new(menu)], settings_changed: false, quit: false, dirty: true }
    }

    pub fn settings(&self) -> &Settings {
        &self.ctx.settings
    }

    /// The new settings once after they changed, so that the window can apply and save them.
    pub fn take_settings_change(&mut self) -> Option<Settings> {
        std::mem::take(&mut self.settings_changed).then_some(self.ctx.settings)
    }

    /// True once the player has chosen Quit.
    pub fn wants_quit(&self) -> bool {
        self.quit
    }

    /// How many pages are open, the main menu counting as one.
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    /// True once after something changed that needs a new picture.
    pub fn take_dirty(&mut self) -> bool {
        let page = self.with_top(|page, _| page.take_dirty());
        std::mem::take(&mut self.dirty) | page
    }

    pub fn set_fps(&mut self, fps: u32) {
        self.ctx.fps = fps;
        self.with_top(|page, ctx| page.sync(ctx));
    }

    pub fn resize(&mut self, width_px: f32, height_px: f32) {
        (self.ctx.width_px, self.ctx.height_px) = (width_px, height_px);
        for page in &mut self.stack {
            page.resize(&self.ctx);
        }
        self.dirty = true;
    }

    pub fn cursor_moved(&mut self, position: Point) {
        self.ctx.cursor = position;
        let transition = self.with_top(|page, ctx| page.cursor_moved(ctx));
        self.apply(transition);
    }

    pub fn button(&mut self, button: Button, pressed: bool, shift: bool) {
        let transition = self.with_top(|page, ctx| page.button(ctx, button, pressed, shift));
        self.apply(transition);
    }

    pub fn wheel(&mut self, notches: f32) {
        self.with_top(|page, ctx| page.wheel(ctx, notches));
    }

    pub fn text(&mut self, text: &str) {
        let transition = self.with_top(|page, ctx| page.text(ctx, text));
        self.apply(transition);
    }

    pub fn key(&mut self, key: Key) {
        let transition = self.with_top(|page, ctx| page.key(ctx, key));
        self.apply(transition);
    }

    /// The picture of the whole screen.
    pub fn draw(&self) -> DrawList {
        let page = self.stack.last().expect("there is always a page");
        let mut list = page.draw(&self.ctx);
        if page.shows_fps() && self.ctx.settings.show_fps {
            list.extend(ui::fps_counter(self.ctx.fps, self.ctx.width_px));
        }
        list
    }

    /// Runs something with the page on top and the context (two different parts of the shell).
    fn with_top<R>(&mut self, f: impl FnOnce(&mut dyn Page, &Context) -> R) -> R {
        let page = self.stack.last_mut().expect("there is always a page");
        f(page.as_mut(), &self.ctx)
    }

    /// Does what a page asked for.
    fn apply(&mut self, transition: Transition) {
        match transition {
            Transition::Stay => {}
            Transition::Push(page) => {
                self.stack.push(page);
                self.dirty = true;
            }
            Transition::Replace(page) => {
                self.stack.pop();
                self.stack.push(page);
                self.dirty = true;
            }
            Transition::Pop(count) => {
                for _ in 0..count {
                    if self.stack.len() > 1 {
                        self.stack.pop();
                    }
                }
                let ctx = &self.ctx;
                if let Some(page) = self.stack.last_mut() {
                    page.resumed(ctx);
                    page.cursor_moved(ctx);
                }
                self.dirty = true;
            }
            Transition::Quit => self.quit = true,
            Transition::Settings(settings) => {
                self.ctx.settings = settings;
                self.settings_changed = true;
                self.dirty = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Item;
    use crate::font;

    struct Temp(std::path::PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn shell(name: &str) -> (Temp, Shell) {
        let folder = std::env::temp_dir().join(format!("oberbefehlshaber-shell-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        (Temp(folder.clone()), Shell::new(3, Settings::default(), MapStore::new(folder.join("maps")), 1280.0, 800.0))
    }

    fn texts(shell: &Shell) -> Vec<String> {
        shell.draw().iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect()
    }

    /// Clicks the middle of the first text with exactly this content, like a player would.
    fn click_text(shell: &mut Shell, wanted: &str) {
        let (pos, scale) = shell
            .draw()
            .iter()
            .find_map(|i| match i {
                Item::Text { pos, text, scale, .. } if text == wanted => Some((*pos, *scale)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {wanted:?} on the screen: {:?}", texts(shell)));
        let middle = Point::new(pos.x + font::text_width(wanted, scale) as f32 / 2.0, pos.y + font::text_height(scale) as f32 / 2.0);
        shell.cursor_moved(middle);
        shell.button(Button::Left, true, false);
        shell.button(Button::Left, false, false);
    }

    fn has(shell: &Shell, wanted: &str) -> bool {
        texts(shell).iter().any(|t| t == wanted)
    }

    #[test]
    fn the_program_starts_in_the_main_menu_with_all_entries() {
        let (_t, s) = shell("start");
        assert_eq!(s.depth(), 1);
        assert_eq!(&texts(&s)[..7], ["Oberbefehlshaber", "Singleplayer", "Multiplayer", "Sandbox", "Map Creator", "Settings", "Quit"]);
    }

    #[test]
    fn quit_ends_the_program() {
        let (_t, mut s) = shell("quit");
        click_text(&mut s, "Quit");
        assert!(s.wants_quit());
    }

    #[test]
    fn the_frame_rate_is_shown_on_every_page_while_it_is_switched_on_and_hidden_when_off() {
        let (_t, mut s) = shell("fps");
        s.set_fps(77);
        for path in [&[][..], &["Multiplayer"], &["Singleplayer"], &["Settings"], &["Map Creator"]] {
            for entry in path {
                click_text(&mut s, entry);
            }
            assert!(has(&s, "fps: 77"), "on the page after {path:?}");
            while s.depth() > 1 {
                s.key(Key::Escape);
            }
        }
        click_text(&mut s, "Settings");
        click_text(&mut s, "Show FPS");
        assert!(!texts(&s).iter().any(|t| t.starts_with("fps:")));
        assert_eq!(s.take_settings_change().map(|c| c.show_fps), Some(false));
        s.key(Key::Escape);
        click_text(&mut s, "Singleplayer");
        click_text(&mut s, "New random world");
        assert!(!texts(&s).iter().any(|t| t.starts_with("fps:")), "also in the game");
    }

    #[test]
    fn a_new_random_world_starts_the_game_and_escape_leads_back_page_by_page() {
        let (_t, mut s) = shell("play");
        click_text(&mut s, "Singleplayer");
        assert_eq!(s.depth(), 2);
        assert!(has(&s, "New random world") && has(&s, "Back"));
        click_text(&mut s, "New random world");
        assert_eq!(s.depth(), 3);
        s.key(Key::Escape);
        assert_eq!(s.depth(), 2, "the game is left");
        s.key(Key::Escape);
        assert_eq!(s.depth(), 1);
    }

    #[test]
    fn the_same_seed_starts_the_same_world_in_two_programs() {
        let (_t1, mut a) = shell("same-a");
        let (_t2, mut b) = shell("same-b");
        for s in [&mut a, &mut b] {
            click_text(s, "Singleplayer");
            click_text(s, "New random world");
        }
        assert_eq!(a.draw(), b.draw());
    }

    #[test]
    fn settings_are_reported_once_and_kept() {
        let (_t, mut s) = shell("settings");
        click_text(&mut s, "Settings");
        assert_eq!(s.take_settings_change(), None, "looking at them changes nothing");
        click_text(&mut s, "Unlimited FPS");
        let changed = s.take_settings_change().expect("a change");
        assert!(!changed.fps_unlimited);
        assert_eq!(s.take_settings_change(), None);
        assert!(!s.settings().fps_unlimited);
        s.key(Key::Escape);
        click_text(&mut s, "Settings");
        click_text(&mut s, "Unlimited FPS");
        assert!(s.settings().fps_unlimited, "the settings page starts from the settings that are kept");
    }

    #[test]
    fn unfinished_parts_say_so_and_escape_goes_back() {
        let (_t, mut s) = shell("soon");
        click_text(&mut s, "Multiplayer");
        assert!(has(&s, "Coming soon"));
        s.key(Key::Escape);
        click_text(&mut s, "Map Creator");
        click_text(&mut s, "Hybrid");
        assert!(has(&s, "Coming soon"));
        s.key(Key::Escape);
        assert!(has(&s, "Map Creator"), "back in the creator menu after Hybrid");
    }

    #[test]
    fn manual_opens_the_graph_editor_and_back_returns() {
        let (_t, mut s) = shell("manual");
        click_text(&mut s, "Map Creator");
        click_text(&mut s, "Manual");
        assert!(has(&s, "Manual") && has(&s, "Grid size") && has(&s, "Grid snap"), "{:?}", texts(&s));
        assert_eq!(s.depth(), 3);
        click_text(&mut s, "Back");
        assert!(has(&s, "Map Creator"));
    }

    #[test]
    fn the_manual_creator_leads_from_the_graph_to_the_fields_and_back() {
        let (_t, mut s) = shell("fields");
        click_text(&mut s, "Map Creator");
        click_text(&mut s, "Manual");
        click_text(&mut s, "Fields >");
        assert_eq!(s.depth(), 4);
        for wanted in ["Fields", "Zone", "Density", "Wealth", "Fill buildings", "Save map"] {
            assert!(has(&s, wanted), "no {wanted}: {:?}", texts(&s));
        }
        click_text(&mut s, "Back");
        assert!(has(&s, "Grid size"), "back in the graph editor");
    }

    #[test]
    fn the_creator_menu_has_the_three_ways_to_make_a_map() {
        let (_t, mut s) = shell("creator");
        click_text(&mut s, "Map Creator");
        assert_eq!(&texts(&s)[..6], ["Map Creator", "Manual", "Auto", "Hybrid", "My maps", "Back"]);
        click_text(&mut s, "Back");
        assert_eq!(s.depth(), 1);
    }

    /// Makes a map with the automatic creator and saves it under a name.
    fn make_map(s: &mut Shell, name: &str) {
        click_text(s, "Map Creator");
        click_text(s, "Auto");
        assert!(has(s, "Auto: network"));
        click_text(s, "Save map");
        assert!(has(s, "Save map") && has(s, "OK"), "the name dialog");
        for _ in 0..50 {
            s.key(Key::Backspace);
        }
        s.text(name);
        s.key(Key::Enter);
        assert!(texts(s).iter().any(|t| t.starts_with("Saved as")), "{:?}", texts(s));
        s.key(Key::Enter);
        assert!(has(s, "Auto: network"), "back in the editor");
        s.key(Key::Escape);
        s.key(Key::Escape);
        assert_eq!(s.depth(), 1, "back in the main menu");
    }

    #[test]
    fn a_map_made_by_the_auto_creator_can_be_saved_found_played_renamed_and_deleted() {
        let (_t, mut s) = shell("maps");
        make_map(&mut s, "Valley");

        // It is among the maps to play.
        click_text(&mut s, "Singleplayer");
        assert!(has(&s, "Valley"));
        click_text(&mut s, "Valley");
        assert_eq!(s.depth(), 3, "the map is played");
        s.key(Key::Escape);
        s.key(Key::Escape);

        // My maps: rename it.
        click_text(&mut s, "Map Creator");
        click_text(&mut s, "My maps");
        click_text(&mut s, "Valley");
        assert_eq!(&texts(&s)[..6], ["Valley", "Play", "Edit", "Rename", "Delete", "Back"]);
        click_text(&mut s, "Rename");
        for _ in 0..50 {
            s.key(Key::Backspace);
        }
        s.text("Hills");
        s.key(Key::Enter);
        assert!(has(&s, "My maps") && has(&s, "Hills") && !has(&s, "Valley"), "{:?}", texts(&s));

        // And delete it, after being asked.
        click_text(&mut s, "Hills");
        click_text(&mut s, "Delete");
        assert!(has(&s, "Delete Hills?"));
        click_text(&mut s, "Yes, delete it");
        assert!(has(&s, "My maps") && !has(&s, "Hills"));
        assert!(texts(&s).iter().any(|t| t.starts_with("No maps yet")));
    }

    #[test]
    fn a_name_that_is_taken_cannot_be_used_twice() {
        let (_t, mut s) = shell("twice");
        make_map(&mut s, "Twin");
        click_text(&mut s, "Map Creator");
        click_text(&mut s, "Auto");
        click_text(&mut s, "Save map");
        for _ in 0..50 {
            s.key(Key::Backspace);
        }
        s.text("twin");
        s.key(Key::Enter);
        assert!(texts(&s).iter().any(|t| t.contains("exists already")), "{:?}", texts(&s));
        assert!(has(&s, "OK"), "still in the dialog");
        click_text(&mut s, "Cancel");
        assert!(has(&s, "Auto: network"), "back in the editor, the map is not lost");
    }

    #[test]
    fn the_auto_editor_works_through_both_steps_and_the_buttons_of_the_panel() {
        let (_t, mut s) = shell("editor");
        click_text(&mut s, "Map Creator");
        click_text(&mut s, "Auto");
        click_text(&mut s, "New layout");
        assert!(has(&s, "Auto: network"));
        click_text(&mut s, "Buildings >");
        assert!(has(&s, "Auto: buildings") && has(&s, "Living"));
        click_text(&mut s, "New fill");
        click_text(&mut s, "< Network");
        assert!(has(&s, "Auto: network"));
        click_text(&mut s, "Back");
        assert!(has(&s, "Map Creator"));
    }

    #[test]
    fn the_shell_reports_when_a_new_picture_is_needed() {
        let (_t, mut s) = shell("dirty");
        assert!(s.take_dirty());
        assert!(!s.take_dirty());
        s.key(Key::Down);
        assert!(s.take_dirty());
        s.resize(900.0, 600.0);
        assert!(s.take_dirty());
    }

    #[test]
    fn a_resize_reaches_every_page() {
        let (_t, mut s) = shell("resize");
        click_text(&mut s, "Settings");
        s.resize(1600.0, 900.0);
        let right_edge = |s: &Shell| s.draw().iter().filter_map(|i| if let Item::Text { pos, text, scale, .. } = i { Some(pos.x + font::text_width(text, *scale) as f32) } else { None }).fold(0.0, f32::max);
        assert!(right_edge(&s) > 1280.0, "the page uses the new width");
        s.key(Key::Escape);
        click_text(&mut s, "Singleplayer");
        click_text(&mut s, "New random world");
        s.resize(1000.0, 700.0);
        s.key(Key::Escape);
        assert!(right_edge(&s) <= 1000.0 + 1.0);
    }
}
