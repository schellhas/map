//! A page for a part of the game that is not built yet.

use super::{Context, Dirty, Page, Transition};
use crate::draw::{DrawList, Item};
use crate::font;
use crate::game::{Button, Key};
use crate::geom::Point;
use crate::theme::Role;

const SOON_TEXT: &str = "Coming soon";
const SOON_HINT: &str = "Press Escape to go back";
const TITLE_SCALE: u32 = 6;
const TEXT_SCALE: u32 = 3;
const LINE_GAP_PX: f32 = 24.0;

pub struct Soon {
    name: String,
    dirty: Dirty,
}

impl Soon {
    pub fn new(name: &str) -> Self {
        Self { name: name.to_string(), dirty: Dirty::new() }
    }
}

impl Page for Soon {
    fn button(&mut self, _ctx: &Context, button: Button, pressed: bool, _shift: bool) -> Transition {
        if button == Button::Left && !pressed { Transition::Pop(1) } else { Transition::Stay }
    }

    fn key(&mut self, _ctx: &Context, key: Key) -> Transition {
        if matches!(key, Key::Escape | Key::Enter) { Transition::Pop(1) } else { Transition::Stay }
    }

    /// The name with a note that it is not there yet, in the middle of the screen.
    fn draw(&self, ctx: &Context) -> DrawList {
        let lines = [(self.name.as_str(), TITLE_SCALE, Role::Title), (SOON_TEXT, TEXT_SCALE, Role::PanelText), (SOON_HINT, TEXT_SCALE, Role::PanelText)];
        let total: f32 = lines.iter().map(|(_, scale, _)| font::text_height(*scale) as f32).sum::<f32>() + LINE_GAP_PX * (lines.len() - 1) as f32;
        let mut y = (ctx.height_px - total) / 2.0;
        let mut list = DrawList::new();
        for (text, scale, role) in lines {
            let x = (ctx.width_px - font::text_width(text, scale) as f32) / 2.0;
            list.push(Item::Text { pos: Point::new(x, y), text: text.to_string(), role, scale });
            y += font::text_height(scale) as f32 + LINE_GAP_PX;
        }
        list
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}
