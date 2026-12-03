//! Playing a map.

use super::{Context, Page, Transition};
use crate::draw::DrawList;
use crate::game::{Button, Game, Key};
use crate::world::World;

pub struct Play {
    game: Game,
}

impl Play {
    pub fn new(ctx: &Context, world: World) -> Self {
        let mut game = Game::new(world, ctx.width_px, ctx.height_px);
        game.set_fps(ctx.fps);
        game.set_show_fps(ctx.settings.show_fps);
        Self { game }
    }
}

impl Page for Play {
    fn resize(&mut self, ctx: &Context) {
        self.game.resize(ctx.width_px, ctx.height_px);
    }

    fn cursor_moved(&mut self, ctx: &Context) -> Transition {
        self.game.cursor_moved(ctx.cursor);
        Transition::Stay
    }

    fn button(&mut self, _ctx: &Context, button: Button, pressed: bool, shift: bool) -> Transition {
        self.game.button(button, pressed, shift);
        Transition::Stay
    }

    fn wheel(&mut self, _ctx: &Context, notches: f32) {
        self.game.wheel(notches);
    }

    fn text(&mut self, _ctx: &Context, text: &str) -> Transition {
        self.game.text(text);
        Transition::Stay
    }

    /// Escape closes the search and clears the selection first; only then it leaves.
    fn key(&mut self, _ctx: &Context, key: Key) -> Transition {
        if key == Key::Escape && !self.game.is_searching() && self.game.selection().is_empty() {
            return Transition::Pop(1);
        }
        self.game.key(key);
        Transition::Stay
    }

    fn sync(&mut self, ctx: &Context) {
        self.game.set_fps(ctx.fps);
        if self.game.show_fps() != ctx.settings.show_fps {
            self.game.set_show_fps(ctx.settings.show_fps);
        }
    }

    fn draw(&self, _ctx: &Context) -> DrawList {
        self.game.draw()
    }

    fn take_dirty(&mut self) -> bool {
        self.game.take_dirty()
    }

    /// The game draws the counter itself.
    fn shows_fps(&self) -> bool {
        false
    }
}
