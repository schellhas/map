//! Small pages that ask something or tell something: a question with two answers, a name to type,
//! and a notice.

use super::{list_click, list_key, Chosen, Context, Dirty, Page, Transition};
use crate::creator::store::{StoreError, MAX_NAME_CHARS};
use crate::draw::DrawList;
use crate::form::{CharFilter, Control, Entry as FormEntry, Form, Outcome, Row};
use crate::game::{Button, Key};
use crate::geom::Bounds;
use crate::list::List;
use crate::world::World;

const BUTTON_WIDTH_T: f32 = 80.0;

/// A question with the answers "yes" (the first entry) and "cancel".
pub struct Confirm {
    list: List,
    action: ConfirmAction,
    dirty: Dirty,
}

pub enum ConfirmAction {
    DeleteMap(String),
}

impl Confirm {
    pub fn delete_map(ctx: &Context, name: &str) -> Self {
        let labels = vec!["Yes, delete it".to_string(), "Cancel".to_string()];
        let mut list = List::new(&format!("Delete {name}?"), labels, BUTTON_WIDTH_T, ctx.width_px, ctx.height_px);
        // The safe answer is the one that is chosen by a careless Enter.
        list.highlight(1);
        list.hover(ctx.cursor);
        Self { list, action: ConfirmAction::DeleteMap(name.to_string()), dirty: Dirty::new() }
    }

    fn answer(&mut self, ctx: &Context, index: usize) -> Transition {
        self.dirty.mark();
        if index != 0 {
            return Transition::Pop(1);
        }
        match &self.action {
            // Back to the list of maps: this question and the page of the map are left.
            ConfirmAction::DeleteMap(name) => match ctx.store.delete(name) {
                Ok(()) | Err(StoreError::NotFound) => Transition::Pop(2),
                Err(_) => Transition::Pop(1),
            },
        }
    }
}

impl Page for Confirm {
    fn resize(&mut self, ctx: &Context) {
        self.list.resize(ctx.width_px, ctx.height_px);
        self.dirty.mark();
    }

    fn cursor_moved(&mut self, ctx: &Context) -> Transition {
        if self.list.hover(ctx.cursor) {
            self.dirty.mark();
        }
        Transition::Stay
    }

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, _shift: bool) -> Transition {
        match list_click(&self.list, ctx.cursor, button, pressed) {
            Some(index) => self.answer(ctx, index),
            None => Transition::Stay,
        }
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        match list_key(&mut self.list, key) {
            Some(Chosen::Entry(index)) => self.answer(ctx, index),
            Some(Chosen::Back) => Transition::Pop(1),
            None => Transition::Stay,
        }
    }

    fn draw(&self, _ctx: &Context) -> DrawList {
        self.list.draw()
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}

/// A message with an "OK".
pub struct Notice {
    list: List,
    dirty: Dirty,
}

impl Notice {
    pub fn new(ctx: &Context, message: &str) -> Self {
        Self { list: List::new(message, vec!["OK".to_string()], BUTTON_WIDTH_T, ctx.width_px, ctx.height_px), dirty: Dirty::new() }
    }
}

impl Page for Notice {
    fn resize(&mut self, ctx: &Context) {
        self.list.resize(ctx.width_px, ctx.height_px);
        self.dirty.mark();
    }

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, _shift: bool) -> Transition {
        if list_click(&self.list, ctx.cursor, button, pressed).is_some() { Transition::Pop(1) } else { Transition::Stay }
    }

    fn key(&mut self, _ctx: &Context, key: Key) -> Transition {
        if matches!(key, Key::Enter | Key::Escape) { Transition::Pop(1) } else { Transition::Stay }
    }

    fn draw(&self, _ctx: &Context) -> DrawList {
        self.list.draw()
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}

/// What the name that is typed is for.
enum NameFor {
    /// Gives the map this name to a map that is there already.
    Rename(String),
    /// Saves a new map under this name.
    Save(Box<World>),
}

const NAME_ROW: usize = 0;
const MESSAGE_ROW: usize = 1;
const OK_ROW: usize = 2;
const CANCEL_ROW: usize = 3;

/// A page to type the name of a map into.
pub struct NameDialog {
    form: Form,
    purpose: NameFor,
    dirty: Dirty,
}

impl NameDialog {
    pub fn rename(ctx: &Context, old: &str) -> Self {
        Self::new(ctx, "Rename map", old, NameFor::Rename(old.to_string()))
    }

    pub fn save(ctx: &Context, world: World) -> Self {
        let suggestion = ctx.store.free_name("New map");
        Self::new(ctx, "Save map", &suggestion, NameFor::Save(Box::new(world)))
    }

    fn new(ctx: &Context, title: &str, name: &str, purpose: NameFor) -> Self {
        let entries = vec![
            FormEntry::Row(Row::new("Name", Control::Text { value: String::new(), max_chars: MAX_NAME_CHARS, allowed: CharFilter::Name })),
            FormEntry::Row(Row::new("", Control::Info { text: String::new() })),
            FormEntry::Row(Row::new("OK", Control::Button)),
            FormEntry::Row(Row::new("Cancel", Control::Button)),
        ];
        let mut form = Form::on_screen(title, entries, ctx.width_px, ctx.height_px);
        form.set_text(NAME_ROW, name);
        form.start_editing(NAME_ROW);
        Self { form, purpose, dirty: Dirty::new() }
    }

    /// Does what the name is for. Stays with a message if that does not work.
    fn accept(&mut self, ctx: &Context) -> Transition {
        let name = self.form.text_of(NAME_ROW).to_string();
        let done = match &self.purpose {
            NameFor::Rename(old) => ctx.store.rename(old, &name).map(|_| Transition::Pop(2)),
            NameFor::Save(world) => ctx.store.save(&name, world, false).map(|saved| Transition::Replace(Box::new(Notice::new(ctx, &format!("Saved as {saved}"))))),
        };
        match done {
            Ok(transition) => transition,
            Err(error) => {
                self.form.set_info(MESSAGE_ROW, &error.to_string());
                // The player goes on typing.
                self.form.start_editing(NAME_ROW);
                Transition::Stay
            }
        }
    }

    fn outcome(&mut self, ctx: &Context, outcome: Outcome) -> Transition {
        self.dirty.mark();
        match outcome {
            Outcome::Submitted(_) => self.accept(ctx),
            Outcome::Pressed(OK_ROW) => self.accept(ctx),
            Outcome::Pressed(CANCEL_ROW) => Transition::Pop(1),
            // Typing clears an old message.
            Outcome::Changed(_) => {
                self.form.set_info(MESSAGE_ROW, "");
                Transition::Stay
            }
            Outcome::Nothing | Outcome::Pressed(_) => Transition::Stay,
        }
    }
}

impl Page for NameDialog {
    fn resize(&mut self, ctx: &Context) {
        self.form.resize(Bounds::new(0.0, 0.0, ctx.width_px, ctx.height_px));
        self.dirty.mark();
    }

    fn cursor_moved(&mut self, ctx: &Context) -> Transition {
        let at = ctx.cursor;
        let outcome = self.form.cursor_moved(at);
        self.outcome(ctx, outcome)
    }

    fn button(&mut self, ctx: &Context, button: Button, pressed: bool, _shift: bool) -> Transition {
        match (button, pressed) {
            (Button::Left, true) => {
                let outcome = self.form.press(ctx.cursor);
                self.outcome(ctx, outcome)
            }
            (Button::Left, false) => {
                self.form.release();
                Transition::Stay
            }
            _ => Transition::Stay,
        }
    }

    fn text(&mut self, ctx: &Context, text: &str) -> Transition {
        let outcome = self.form.type_text(text);
        self.outcome(ctx, outcome)
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        let outcome = match key {
            Key::Backspace => self.form.backspace(),
            Key::Enter => self.form.enter(),
            Key::Up => {
                self.form.up();
                Outcome::Nothing
            }
            Key::Down => {
                self.form.down();
                Outcome::Nothing
            }
            Key::Escape => return if self.form.stop_editing() { Transition::Stay } else { Transition::Pop(1) },
            Key::Left | Key::Right => Outcome::Nothing,
        };
        self.outcome(ctx, outcome)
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
    use crate::geom::Point;
    use crate::settings::Settings;

    pub struct Temp(pub std::path::PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn context(name: &str) -> (Temp, Context) {
        let folder = std::env::temp_dir().join(format!("oberbefehlshaber-dialogs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        (Temp(folder.clone()), Context { settings: Settings::default(), store: MapStore::new(folder.join("maps")), seed: 1, width_px: 1280.0, height_px: 800.0, cursor: Point::new(1.0, 1.0), fps: 0 })
    }

    fn world() -> World {
        World::new(Bounds::new(0.0, 0.0, 100.0, 100.0))
    }

    fn type_name(page: &mut NameDialog, ctx: &Context, name: &str) {
        for _ in 0..MAX_NAME_CHARS + 2 {
            page.key(ctx, Key::Backspace);
        }
        page.text(ctx, name);
    }

    #[test]
    fn the_name_dialog_starts_with_a_free_name_that_can_be_changed() {
        let (_t, ctx) = context("name");
        ctx.store.save("New map", &world(), false).unwrap();
        let mut page = NameDialog::save(&ctx, world());
        assert_eq!(page.form.text_of(NAME_ROW), "New map 2");
        assert!(page.form.is_editing());
        type_name(&mut page, &ctx, "Valley");
        assert_eq!(page.form.text_of(NAME_ROW), "Valley");
        page.key(&ctx, Key::Backspace);
        assert_eq!(page.form.text_of(NAME_ROW), "Valle");
    }

    #[test]
    fn only_characters_of_a_name_can_be_typed_and_only_so_many() {
        let (_t, ctx) = context("chars");
        let mut page = NameDialog::save(&ctx, world());
        type_name(&mut page, &ctx, "a/b*c\nd");
        assert_eq!(page.form.text_of(NAME_ROW), "abcd");
        type_name(&mut page, &ctx, &"x".repeat(100));
        assert_eq!(page.form.text_of(NAME_ROW).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn enter_saves_the_map_and_shows_a_notice() {
        let (_t, ctx) = context("save");
        let mut page = NameDialog::save(&ctx, world());
        type_name(&mut page, &ctx, "My town");
        let next = page.key(&ctx, Key::Enter);
        assert!(matches!(next, Transition::Replace(_)));
        assert_eq!(ctx.store.load("My town").unwrap(), world());
    }

    #[test]
    fn a_taken_or_bad_name_stays_in_the_dialog_with_a_message_that_goes_when_typing() {
        let (_t, ctx) = context("taken");
        ctx.store.save("Taken", &world(), false).unwrap();
        let mut page = NameDialog::save(&ctx, world());
        type_name(&mut page, &ctx, "taken");
        assert!(matches!(page.key(&ctx, Key::Enter), Transition::Stay));
        assert!(page.draw(&ctx).iter().any(|i| matches!(i, crate::draw::Item::Text { text, .. } if text.contains("exists already"))));
        page.text(&ctx, "2");
        assert!(!page.draw(&ctx).iter().any(|i| matches!(i, crate::draw::Item::Text { text, .. } if text.contains("exists already"))));
        type_name(&mut page, &ctx, "   ");
        assert!(matches!(page.key(&ctx, Key::Enter), Transition::Stay));
        assert!(page.draw(&ctx).iter().any(|i| matches!(i, crate::draw::Item::Text { text, .. } if text.contains("empty"))));
    }

    #[test]
    fn rename_renames_and_goes_back_two_pages() {
        let (_t, ctx) = context("rename");
        ctx.store.save("Old", &world(), false).unwrap();
        let mut page = NameDialog::rename(&ctx, "Old");
        assert_eq!(page.form.text_of(NAME_ROW), "Old");
        type_name(&mut page, &ctx, "Fresh");
        assert!(matches!(page.key(&ctx, Key::Enter), Transition::Pop(2)));
        assert!(!ctx.store.exists("Old") && ctx.store.exists("Fresh"));
    }

    #[test]
    fn escape_stops_typing_first_and_then_cancels_and_the_buttons_work() {
        let (_t, mut ctx) = context("cancel");
        let mut page = NameDialog::save(&ctx, world());
        assert!(matches!(page.key(&ctx, Key::Escape), Transition::Stay));
        assert!(!page.form.is_editing());
        assert!(matches!(page.key(&ctx, Key::Escape), Transition::Pop(1)));
        ctx.cursor = page.form.control_center(CANCEL_ROW);
        page.button(&ctx, Button::Left, true, false);
        assert!(matches!(page.button(&ctx, Button::Left, true, false), Transition::Pop(1)));
        assert!(ctx.store.list().is_empty(), "nothing was saved");
        ctx.cursor = page.form.control_center(OK_ROW);
        let t = page.button(&ctx, Button::Left, true, false);
        assert!(matches!(t, Transition::Replace(_)), "the OK button saves too");
    }

    #[test]
    fn deleting_asks_first_and_the_careless_answer_is_the_safe_one() {
        let (_t, ctx) = context("delete");
        ctx.store.save("Doomed", &world(), false).unwrap();
        let mut page = Confirm::delete_map(&ctx, "Doomed");
        assert_eq!(page.list.highlighted(), 1);
        assert!(matches!(page.key(&ctx, Key::Enter), Transition::Pop(1)));
        assert!(ctx.store.exists("Doomed"), "Cancel keeps it");
        page.key(&ctx, Key::Up);
        assert!(matches!(page.key(&ctx, Key::Enter), Transition::Pop(2)));
        assert!(!ctx.store.exists("Doomed"));
    }

    #[test]
    fn a_notice_goes_away_with_enter_escape_or_a_click() {
        let (_t, mut ctx) = context("notice");
        let mut page = Notice::new(&ctx, "Saved as Town");
        assert!(matches!(page.key(&ctx, Key::Enter), Transition::Pop(1)));
        assert!(matches!(page.key(&ctx, Key::Escape), Transition::Pop(1)));
        assert!(matches!(page.key(&ctx, Key::Down), Transition::Stay));
        ctx.cursor = page.list.center_of(0);
        assert!(matches!(page.button(&ctx, Button::Left, false, false), Transition::Pop(1)));
    }
}
