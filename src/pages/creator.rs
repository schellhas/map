//! The map creator's first page: how to make a map. Three ways: by hand (Manual), by settings
//! (Auto) and both (Hybrid). The player's own maps are managed from here too.

use super::auto::AutoEditor;
use super::manual::ManualEditor;
use super::maps::MyMaps;
use super::soon::Soon;
use super::{list_click, list_key, Chosen, Context, Dirty, Page, Transition};
use crate::draw::DrawList;
use crate::game::{Button, Key};
use crate::list::List;

const TITLE: &str = "Map Creator";
const BUTTON_WIDTH_T: f32 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Manual,
    Auto,
    Hybrid,
    MyMaps,
    Back,
}

const ENTRIES: [Entry; 5] = [Entry::Manual, Entry::Auto, Entry::Hybrid, Entry::MyMaps, Entry::Back];

impl Entry {
    fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Auto => "Auto",
            Self::Hybrid => "Hybrid",
            Self::MyMaps => "My maps",
            Self::Back => "Back",
        }
    }
}

pub struct CreatorMenu {
    list: List,
    dirty: Dirty,
}

impl CreatorMenu {
    pub fn new(ctx: &Context) -> Self {
        let labels = ENTRIES.iter().map(|e| e.label().to_string()).collect();
        let mut list = List::new(TITLE, labels, BUTTON_WIDTH_T, ctx.width_px, ctx.height_px);
        list.hover(ctx.cursor);
        Self { list, dirty: Dirty::new() }
    }

    fn choose(&mut self, ctx: &Context, entry: Entry) -> Transition {
        self.dirty.mark();
        match entry {
            Entry::Manual => Transition::Push(Box::new(ManualEditor::new(ctx))),
            Entry::Auto => Transition::Push(Box::new(AutoEditor::new(ctx))),
            Entry::Hybrid => Transition::Push(Box::new(Soon::new("Hybrid creator"))),
            Entry::MyMaps => Transition::Push(Box::new(MyMaps::new(ctx))),
            Entry::Back => Transition::Pop(1),
        }
    }
}

impl Page for CreatorMenu {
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
            Some(index) => self.choose(ctx, ENTRIES[index]),
            None => Transition::Stay,
        }
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        match list_key(&mut self.list, key) {
            Some(Chosen::Entry(index)) => self.choose(ctx, ENTRIES[index]),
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
