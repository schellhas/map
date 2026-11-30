//! Everything drawn over the map: the menu (or its hint) and the scale bar.

use glam::Vec2;

use super::canvas::{Canvas, Color, Rect, rgba};
use super::font::{ADVANCE, GLYPH_HEIGHT, text_width};
use super::menu::{self, Action, Layout, MenuState};
use super::scale_bar;
use crate::theme::{Rgb, UiColors};

const MARGIN: f32 = 6.0;
const PADDING: f32 = 3.0;
/// Longest scale bar, in font pixels.
const BAR_MAX: f64 = 50.0;
const BAR_THICKNESS: f32 = 1.0;
const TICK_HEIGHT: f32 = 5.0;
const HINT: &str = "TAB: MENU";

/// What the heads-up display needs to know about the current frame.
#[derive(Clone, Copy, Debug)]
pub struct Hud {
    pub menu: MenuState,
    pub menu_open: bool,
    pub hover: Option<Action>,
    /// Ground metres per screen pixel at the camera.
    pub meters_per_pixel: f64,
    /// Screen pixels per font pixel.
    pub scale: f32,
    /// The rectangle being dragged for a box selection, in window pixels.
    pub drag_box: Option<Rect>,
    /// Colour of the selection (the box outline).
    pub highlight: Rgb,
}

/// Draws the whole interface of one frame.
pub fn paint(canvas: &mut Canvas, hud: &Hud, ui: &UiColors) {
    if hud.menu_open {
        menu::paint(canvas, Layout::new(hud.scale), hud.menu, ui, hud.hover);
    } else {
        paint_hint(canvas, hud.scale, ui);
    }
    paint_scale_bar(canvas, hud, ui);
    if let Some(area) = hud.drag_box {
        paint_outline(canvas, area, rgba(hud.highlight, 1.0));
    }
}

/// A 1 px outline of `area`.
fn paint_outline(canvas: &mut Canvas, area: Rect, color: Color) {
    let (x1, y1) = (area.x + area.w, area.y + area.h);
    for edge in [
        Rect { h: 1.0, ..area },
        Rect {
            y: y1 - 1.0,
            h: 1.0,
            ..area
        },
        Rect { w: 1.0, ..area },
        Rect {
            x: x1 - 1.0,
            w: 1.0,
            ..area
        },
    ] {
        canvas.rect(edge, color);
    }
}

fn paint_hint(canvas: &mut Canvas, scale: f32, ui: &UiColors) {
    let origin = Vec2::splat(MARGIN * scale);
    let size = Vec2::new(
        text_width(HINT) as f32 + 2.0 * PADDING,
        GLYPH_HEIGHT as f32 + 2.0 * PADDING,
    ) * scale;
    menu::plate(
        canvas,
        Rect {
            x: origin.x,
            y: origin.y,
            w: size.x,
            h: size.y,
        },
        ui,
    );
    canvas.text(
        origin + Vec2::splat(PADDING * scale),
        scale,
        HINT,
        rgba(ui.dim, 1.0),
    );
}

/// A bar with end ticks and its length written next to it, bottom left.
fn paint_scale_bar(canvas: &mut Canvas, hud: &Hud, ui: &UiColors) {
    let scale = hud.scale;
    let Some(bar) = scale_bar::choose(hud.meters_per_pixel, BAR_MAX * f64::from(scale)) else {
        return;
    };
    let label_width = text_width(&bar.label) as f32 * scale;
    let gap = ADVANCE as f32 * scale;
    let inner = Vec2::new(bar.pixels + gap + label_width, TICK_HEIGHT * scale);
    let size = inner + Vec2::splat(2.0 * PADDING * scale);
    let origin = Vec2::new(
        MARGIN * scale,
        canvas.viewport().y - MARGIN * scale - size.y,
    );
    menu::plate(
        canvas,
        Rect {
            x: origin.x,
            y: origin.y,
            w: size.x,
            h: size.y,
        },
        ui,
    );

    let ink = rgba(ui.text, 1.0);
    let left = origin.x + PADDING * scale;
    let top = origin.y + PADDING * scale;
    let thickness = BAR_THICKNESS * scale;
    let tick = |x: f32| Rect {
        x,
        y: top,
        w: thickness,
        h: TICK_HEIGHT * scale,
    };
    canvas.rect(
        Rect {
            x: left,
            y: top + inner.y - thickness,
            w: bar.pixels,
            h: thickness,
        },
        ink,
    );
    canvas.rect(tick(left), ink);
    canvas.rect(tick(left + bar.pixels - thickness), ink);
    let text_top = top + (inner.y - GLYPH_HEIGHT as f32 * scale) * 0.5;
    canvas.text(
        Vec2::new(left + bar.pixels + gap, text_top),
        scale,
        &bar.label,
        ink,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::theme::ThemeId;

    fn hud(menu_open: bool, meters_per_pixel: f64) -> Hud {
        Hud {
            menu: MenuState {
                settings: Settings::default(),
                map_mode: false,
            },
            menu_open,
            hover: None,
            meters_per_pixel,
            scale: 2.0,
            drag_box: None,
            highlight: [255, 0, 0],
        }
    }

    fn count(hud: &Hud) -> usize {
        let mut canvas = Canvas::new(Vec2::new(1280.0, 720.0));
        paint(&mut canvas, hud, &ThemeId::Command.theme().ui);
        canvas.vertices().len()
    }

    #[test]
    fn a_box_selection_draws_a_four_sided_outline() {
        let plain = hud(false, 5.0);
        let with_box = Hud {
            drag_box: Some(Rect {
                x: 100.0,
                y: 100.0,
                w: 200.0,
                h: 80.0,
            }),
            ..plain
        };
        assert_eq!(count(&with_box), count(&plain) + 4 * 6);
    }

    #[test]
    fn the_open_menu_draws_more_than_the_hint() {
        assert!(count(&hud(true, 5.0)) > count(&hud(false, 5.0)));
    }

    #[test]
    fn without_a_usable_scale_there_is_no_bar() {
        assert!(count(&hud(false, 5.0)) > count(&hud(false, f64::NAN)));
    }

    #[test]
    fn the_bar_stays_on_screen_at_the_bottom_left() {
        let mut canvas = Canvas::new(Vec2::new(1280.0, 720.0));
        paint_scale_bar(&mut canvas, &hud(false, 5.0), &ThemeId::Atlas.theme().ui);
        for v in canvas.vertices() {
            assert!(
                v.position[0] >= -1.0 && v.position[0] < 0.0,
                "{:?}",
                v.position
            );
            assert!(
                v.position[1] >= -1.0 && v.position[1] < -0.5,
                "{:?}",
                v.position
            );
        }
    }
}
