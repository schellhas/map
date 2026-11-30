//! Translates raw mouse state into high-level camera drags and clicks.

use glam::DVec2;
use winit::event::{ElementState, MouseButton};

/// A camera manipulation requested by the user, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    Pan(DVec2),
    Rotate(DVec2),
}

/// A left press and release that did not turn into a drag moves the cursor less than this many
/// pixels.
const CLICK_SLOP_PX: f64 = 5.0;

/// What a finished left-button gesture meant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    /// A click at `at`; `shift` was held (add to the selection instead of replacing it).
    Click { at: DVec2, shift: bool },
    /// A rectangle dragged with Shift held, from `from` to `to`.
    Box { from: DVec2, to: DVec2 },
}

#[derive(Debug, Default)]
pub struct Input {
    left_down: bool,
    right_down: bool,
    shift: bool,
    cursor: Option<DVec2>,
    /// Where the left button went down, and whether Shift was held then.
    press: Option<(DVec2, bool)>,
    /// How far the cursor has moved since the left button went down.
    left_travel: f64,
}

impl Input {
    /// Whether Shift is held (it turns a left drag into a box selection).
    pub fn set_shift(&mut self, held: bool) {
        self.shift = held;
    }

    /// Records a button change. Returns what a released left button meant, if anything.
    pub fn mouse_button(&mut self, button: MouseButton, state: ElementState) -> Option<Gesture> {
        let down = state == ElementState::Pressed;
        match button {
            MouseButton::Left => {
                let press = self.press.take();
                let travelled = self.left_travel;
                self.left_down = down;
                self.left_travel = 0.0;
                if down {
                    self.press = self.cursor.map(|at| (at, self.shift));
                    return None;
                }
                let (from, shift) = press?;
                let to = self.cursor?;
                if travelled < CLICK_SLOP_PX {
                    return Some(Gesture::Click { at: to, shift });
                }
                return shift.then_some(Gesture::Box { from, to });
            }
            MouseButton::Right => self.right_down = down,
            _ => {}
        }
        None
    }

    /// The rectangle being dragged with Shift held, for drawing it while the button is down.
    #[must_use]
    pub fn box_in_progress(&self) -> Option<(DVec2, DVec2)> {
        let (from, shift) = self.press?;
        (self.left_down && shift && self.left_travel >= CLICK_SLOP_PX)
            .then_some(())
            .and(self.cursor.map(|to| (from, to)))
    }

    /// Records the new cursor position and returns the drag it implies, if any.
    pub fn cursor_moved(&mut self, position: DVec2) -> Option<Drag> {
        let delta = self.cursor.map(|previous| position - previous);
        self.cursor = Some(position);
        if self.left_down {
            self.left_travel += delta.map_or(0.0, DVec2::length);
        }
        match delta? {
            _ if self.left_down && self.press.is_some_and(|(_, shift)| shift) => None,
            d if self.left_down => Some(Drag::Pan(d)),
            d if self.right_down => Some(Drag::Rotate(d)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_drag_without_button() {
        let mut input = Input::default();
        assert_eq!(input.cursor_moved(DVec2::new(1.0, 1.0)), None);
        assert_eq!(input.cursor_moved(DVec2::new(5.0, 5.0)), None);
    }

    #[test]
    fn left_pans_and_right_rotates() {
        let mut input = Input::default();
        input.cursor_moved(DVec2::ZERO);
        input.mouse_button(MouseButton::Left, ElementState::Pressed);
        assert_eq!(
            input.cursor_moved(DVec2::new(3.0, 4.0)),
            Some(Drag::Pan(DVec2::new(3.0, 4.0)))
        );
        input.mouse_button(MouseButton::Left, ElementState::Released);
        input.mouse_button(MouseButton::Right, ElementState::Pressed);
        assert_eq!(
            input.cursor_moved(DVec2::new(4.0, 4.0)),
            Some(Drag::Rotate(DVec2::new(1.0, 0.0)))
        );
    }

    #[test]
    fn a_press_and_release_in_place_is_a_click_where_the_cursor_is() {
        let mut input = Input::default();
        input.cursor_moved(DVec2::new(10.0, 20.0));
        assert_eq!(
            input.mouse_button(MouseButton::Left, ElementState::Pressed),
            None
        );
        input.cursor_moved(DVec2::new(12.0, 21.0));
        assert_eq!(
            input.mouse_button(MouseButton::Left, ElementState::Released),
            Some(Gesture::Click {
                at: DVec2::new(12.0, 21.0),
                shift: false
            })
        );
    }

    #[test]
    fn a_drag_is_not_a_click() {
        let mut input = Input::default();
        input.cursor_moved(DVec2::ZERO);
        input.mouse_button(MouseButton::Left, ElementState::Pressed);
        input.cursor_moved(DVec2::new(30.0, 0.0));
        input.cursor_moved(DVec2::new(0.0, 0.0));
        assert_eq!(
            input.mouse_button(MouseButton::Left, ElementState::Released),
            None
        );
        // and the next press starts counting afresh
        input.mouse_button(MouseButton::Left, ElementState::Pressed);
        assert!(
            input
                .mouse_button(MouseButton::Left, ElementState::Released)
                .is_some()
        );
    }

    #[test]
    fn a_release_without_a_press_and_other_buttons_are_no_clicks() {
        let mut input = Input::default();
        input.cursor_moved(DVec2::ZERO);
        assert_eq!(
            input.mouse_button(MouseButton::Left, ElementState::Released),
            None
        );
        input.mouse_button(MouseButton::Right, ElementState::Pressed);
        assert_eq!(
            input.mouse_button(MouseButton::Right, ElementState::Released),
            None
        );
    }

    #[test]
    fn shift_click_is_an_additive_click() {
        let mut input = Input::default();
        input.cursor_moved(DVec2::new(5.0, 5.0));
        input.set_shift(true);
        input.mouse_button(MouseButton::Left, ElementState::Pressed);
        assert_eq!(
            input.mouse_button(MouseButton::Left, ElementState::Released),
            Some(Gesture::Click {
                at: DVec2::new(5.0, 5.0),
                shift: true
            })
        );
    }

    #[test]
    fn shift_drag_draws_a_box_instead_of_panning() {
        let mut input = Input::default();
        input.cursor_moved(DVec2::new(10.0, 10.0));
        input.set_shift(true);
        input.mouse_button(MouseButton::Left, ElementState::Pressed);
        assert_eq!(input.box_in_progress(), None, "not before the cursor moved");
        assert_eq!(input.cursor_moved(DVec2::new(60.0, 40.0)), None, "no pan");
        assert_eq!(
            input.box_in_progress(),
            Some((DVec2::new(10.0, 10.0), DVec2::new(60.0, 40.0)))
        );
        assert_eq!(
            input.mouse_button(MouseButton::Left, ElementState::Released),
            Some(Gesture::Box {
                from: DVec2::new(10.0, 10.0),
                to: DVec2::new(60.0, 40.0)
            })
        );
        assert_eq!(input.box_in_progress(), None);
    }

    #[test]
    fn releasing_shift_during_a_drag_does_not_turn_it_into_a_box() {
        let mut input = Input::default();
        input.cursor_moved(DVec2::ZERO);
        input.mouse_button(MouseButton::Left, ElementState::Pressed);
        input.set_shift(true);
        input.cursor_moved(DVec2::new(50.0, 0.0));
        assert_eq!(
            input.mouse_button(MouseButton::Left, ElementState::Released),
            None
        );
    }
}
