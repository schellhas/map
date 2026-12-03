//! The screens of the program. Every screen is a `Page` with its own module; the shell keeps a
//! stack of them (the one on top gets the input) and moves between them by the `Transition` that a
//! page returns. Pages have no window, like the rest of the game.

mod auto;
mod creator;
mod dialogs;
mod fields;
mod manual;
mod maps;
mod menu;
mod play;
mod settings_page;
mod soon;

pub use auto::AutoEditor;
pub use fields::FieldsEditor;
pub use manual::ManualEditor;
pub use menu::MainMenu;

use crate::creator::store::MapStore;
use crate::draw::DrawList;
use crate::game::{Button, Key};
use crate::geom::Point;
use crate::list::List;
use crate::settings::Settings;

/// What every page may look at.
pub struct Context {
    pub settings: Settings,
    pub store: MapStore,
    /// The seed of the world that "New random world" makes.
    pub seed: u64,
    pub width_px: f32,
    pub height_px: f32,
    pub cursor: Point,
    pub fps: u32,
}

/// The width of a side panel (settings of an editor) in pixels, at most this share of the screen.
const PANEL_WIDTH_PX: f32 = 480.0;
const PANEL_MAX_SHARE: f32 = 0.5;

/// The panel on the left of an editor page.
pub(crate) fn side_panel(ctx: &Context) -> crate::geom::Bounds {
    crate::geom::Bounds::new(0.0, 0.0, PANEL_WIDTH_PX.min(ctx.width_px * PANEL_MAX_SHARE), ctx.height_px)
}

/// The rest of the screen, where the map of an editor is shown.
pub(crate) fn preview_area(ctx: &Context) -> crate::geom::Bounds {
    let panel = side_panel(ctx);
    crate::geom::Bounds::new(panel.max.x, 0.0, ctx.width_px - panel.max.x, ctx.height_px)
}

/// What a page asks the shell to do.
pub enum Transition {
    Stay,
    /// Show another page on top of this one.
    Push(Box<dyn Page>),
    /// Show another page instead of this one.
    Replace(Box<dyn Page>),
    /// Leave this many pages (usually one).
    Pop(usize),
    Quit,
    /// The settings changed: apply and save them.
    Settings(Settings),
}

pub trait Page {
    /// The screen has another size (also called when the page is shown).
    fn resize(&mut self, _ctx: &Context) {}

    /// The page on top of this one was left: this page is the top again.
    fn resumed(&mut self, _ctx: &Context) {}

    /// The mouse moved to `ctx.cursor`.
    fn cursor_moved(&mut self, _ctx: &Context) -> Transition {
        Transition::Stay
    }

    fn button(&mut self, _ctx: &Context, _button: Button, _pressed: bool, _shift: bool) -> Transition {
        Transition::Stay
    }

    fn wheel(&mut self, _ctx: &Context, _notches: f32) {}

    /// Typed characters.
    fn text(&mut self, _ctx: &Context, _text: &str) -> Transition {
        Transition::Stay
    }

    fn key(&mut self, _ctx: &Context, _key: Key) -> Transition {
        Transition::Stay
    }

    /// Called before the page is drawn: tells it things that change without input (the frame rate).
    fn sync(&mut self, _ctx: &Context) {}

    fn draw(&self, ctx: &Context) -> DrawList;

    /// True once after something changed that needs a new picture.
    fn take_dirty(&mut self) -> bool;

    /// Whether the shell adds the frame rate counter to the picture (a page that draws its own says no).
    fn shows_fps(&self) -> bool {
        true
    }
}

/// A flag for "something changed", that pages keep.
#[derive(Default)]
pub(crate) struct Dirty(bool);

impl Dirty {
    pub(crate) fn new() -> Self {
        Self(true)
    }

    pub(crate) fn mark(&mut self) {
        self.0 = true;
    }

    pub(crate) fn take(&mut self) -> bool {
        std::mem::take(&mut self.0)
    }
}

// ---- what lists do with input (shared by all list pages) ----

/// What a list screen makes of an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// An entry was chosen (by Enter or by a click).
    Entry(usize),
    /// Escape was pressed.
    Back,
}

pub(crate) fn list_key(list: &mut List, key: Key) -> Option<Chosen> {
    match key {
        Key::Up => list.up(),
        Key::Down => list.down(),
        Key::Enter => return Some(Chosen::Entry(list.highlighted())),
        Key::Escape => return Some(Chosen::Back),
        _ => {}
    }
    None
}

/// An entry is chosen when the left button is let go over it.
pub(crate) fn list_click(list: &List, cursor: Point, button: Button, pressed: bool) -> Option<usize> {
    if button == Button::Left && !pressed { list.index_at(cursor) } else { None }
}
