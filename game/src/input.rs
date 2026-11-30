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

#[derive(Debug, Default)]
pub struct Input {
    left_down: bool,
    right_down: bool,
    cursor: Option<DVec2>,
    /// How far the cursor has moved since the left button went down.
    left_travel: f64,
}

impl Input {
    /// Records a button change. Returns the cursor position if this releases the left button
    /// after a click (not after a drag).
    pub fn mouse_button(&mut self, button: MouseButton, state: ElementState) -> Option<DVec2> {
        let down = state == ElementState::Pressed;
        match button {
            MouseButton::Left => {
                let clicked = !down && self.left_down && self.left_travel < CLICK_SLOP_PX;
                self.left_down = down;
                self.left_travel = 0.0;
                return clicked.then_some(self.cursor).flatten();
            }
            MouseButton::Right => self.right_down = down,
            _ => {}
        }
        None
    }

    /// Records the new cursor position and returns the drag it implies, if any.
    pub fn cursor_moved(&mut self, position: DVec2) -> Option<Drag> {
        let delta = self.cursor.map(|previous| position - previous);
        self.cursor = Some(position);
        if self.left_down {
            self.left_travel += delta.map_or(0.0, DVec2::length);
        }
        match delta? {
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
            Some(DVec2::new(12.0, 21.0))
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
}
