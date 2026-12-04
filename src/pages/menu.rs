//! The main menu.

use super::manual::ManualEditor;
use super::maps::{MapPicker, PickerPurpose};
use super::settings_page::SettingsPage;
use super::soon::Soon;
use super::{list_click, list_key, Chosen, Context, Dirty, Page, Transition};
use crate::draw::DrawList;
use crate::game::{Button, Key};
use crate::list::List;
use crate::menu::{main_menu, Entry};

pub struct MainMenu {
    list: List,
    dirty: Dirty,
}

impl MainMenu {
    pub fn new(ctx: &Context) -> Self {
        Self { list: main_menu(ctx.width_px, ctx.height_px), dirty: Dirty::new() }
    }

    fn choose(&mut self, ctx: &Context, entry: Entry) -> Transition {
        self.dirty.mark();
        match entry {
            Entry::Singleplayer => Transition::Push(Box::new(MapPicker::new(ctx, PickerPurpose::Singleplayer))),
            Entry::Sandbox => Transition::Push(Box::new(MapPicker::new(ctx, PickerPurpose::Sandbox))),
            Entry::Multiplayer => Transition::Push(Box::new(Soon::new(entry.label()))),
            Entry::MapCreator => Transition::Push(Box::new(ManualEditor::new(ctx))),
            Entry::Settings => Transition::Push(Box::new(SettingsPage::new(ctx))),
            Entry::Quit => Transition::Quit,
        }
    }
}

impl Page for MainMenu {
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
            Some(index) => self.choose(ctx, Entry::ALL[index]),
            None => Transition::Stay,
        }
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        match list_key(&mut self.list, key) {
            Some(Chosen::Entry(index)) => self.choose(ctx, Entry::ALL[index]),
            _ => Transition::Stay,
        }
    }

    fn draw(&self, _ctx: &Context) -> DrawList {
        self.list.draw()
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}
