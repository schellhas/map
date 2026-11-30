//! The settings menu: what can be changed, how it is laid out, and what a click hits.

use glam::Vec2;
use winit::keyboard::KeyCode;

use super::canvas::{Canvas, Color, Rect, rgba};
use super::font::{ADVANCE, GLYPH_HEIGHT, LINE_HEIGHT};
use crate::settings::{BuildingView, NameMode, Settings};
use crate::theme::UiColors;

/// Everything the menu or a hotkey can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ToggleMapMode,
    CycleTheme,
    CycleNames,
    ToggleGrid,
    ToggleBuildingView,
    ResetTilt,
    Home,
    OpenSearch,
}

impl Action {
    /// In menu order.
    pub const ALL: [Self; 8] = [
        Self::ToggleMapMode,
        Self::CycleTheme,
        Self::CycleNames,
        Self::ToggleGrid,
        Self::ToggleBuildingView,
        Self::ResetTilt,
        Self::Home,
        Self::OpenSearch,
    ];

    /// The hotkey and how the menu shows it.
    #[must_use]
    pub fn hotkey(self) -> (KeyCode, &'static str) {
        match self {
            Self::ToggleMapMode => (KeyCode::KeyM, "M"),
            Self::CycleTheme => (KeyCode::KeyT, "T"),
            Self::CycleNames => (KeyCode::KeyN, "N"),
            Self::ToggleGrid => (KeyCode::KeyG, "G"),
            Self::ToggleBuildingView => (KeyCode::KeyB, "B"),
            Self::ResetTilt => (KeyCode::KeyR, "R"),
            Self::Home => (KeyCode::KeyH, "H"),
            Self::OpenSearch => (KeyCode::Slash, "/"),
        }
    }

    #[must_use]
    pub fn for_key(key: KeyCode) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.hotkey().0 == key)
    }
}

/// What the menu shows besides the settings.
#[derive(Clone, Copy, Debug)]
pub struct MenuState {
    pub settings: Settings,
    pub map_mode: bool,
}

/// A menu row: what it is called and what it is set to (empty for plain actions).
#[must_use]
pub fn describe(action: Action, state: MenuState) -> (&'static str, &'static str) {
    match action {
        Action::ToggleMapMode => ("VIEW", if state.map_mode { "FLAT MAP" } else { "GLOBE" }),
        Action::CycleTheme => ("THEME", state.settings.theme.theme().name),
        Action::CycleNames => (
            "NAMES",
            match state.settings.names {
                NameMode::Off => "OFF",
                NameMode::Local => "LOCAL",
                NameMode::English => "ENGLISH",
            },
        ),
        Action::ToggleGrid => (
            "GRID",
            if state.settings.grid_negative {
                "INVERTED"
            } else {
                "NORMAL"
            },
        ),
        Action::ToggleBuildingView => (
            "BUILDINGS",
            match state.settings.buildings {
                BuildingView::Extruded => "3D",
                BuildingView::TopDown => "TOP-DOWN",
            },
        ),
        Action::ResetTilt => ("RESET TILT", ""),
        Action::Home => ("GO HOME", ""),
        Action::OpenSearch => ("SEARCH", ""),
    }
}

const CONTROLS: [(&str, &str); 11] = [
    ("SCROLL", "ZOOM"),
    ("LEFT DRAG", "PAN"),
    ("RIGHT DRAG", "TILT AND ROTATE"),
    ("CLICK NAME", "SELECT + OUTLINE"),
    ("CLICK MAP", "CLEAR SELECTION"),
    ("SHIFT+CLICK", "ADD TO SELECTION"),
    ("SHIFT+DRAG", "SELECT AN AREA"),
    ("/ OR CTRL+F", "SEARCH A NAME"),
    ("TAB", "MENU ON / OFF"),
    ("ESC", "CLOSE MENU / QUIT"),
    ("CLICK ROW", "OR USE ITS [KEY]"),
];

// Layout, in font pixels (multiplied by the interface scale).
const MARGIN: f32 = 6.0;
const PADDING: f32 = 4.0;
const LABEL_COLUMNS: usize = 18;
const VALUE_COLUMNS: usize = 10;
const KEY_COLUMNS: usize = 3;
const TEXT_COLUMNS: usize = LABEL_COLUMNS + VALUE_COLUMNS + KEY_COLUMNS;
const CONTROLS_KEY_COLUMNS: usize = 13;
const ROW_HEIGHT: f32 = LINE_HEIGHT as f32 + 2.0;
/// Lines: title, one per action, a gap, the controls heading, one per control.
const LINES: usize = 1 + Action::ALL.len() + 1 + 1 + CONTROLS.len();

/// Where everything of the open menu is, for one interface scale.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    scale: f32,
}

impl Layout {
    #[must_use]
    pub fn new(scale: f32) -> Self {
        Self { scale }
    }

    #[must_use]
    pub fn panel(self) -> Rect {
        Rect {
            x: MARGIN * self.scale,
            y: MARGIN * self.scale,
            w: (TEXT_COLUMNS * ADVANCE) as f32 * self.scale + 2.0 * PADDING * self.scale,
            h: LINES as f32 * ROW_HEIGHT * self.scale + 2.0 * PADDING * self.scale,
        }
    }

    /// The row of text line `line` (0 is the title).
    fn line(self, line: usize) -> Rect {
        let panel = self.panel();
        Rect {
            x: panel.x + PADDING * self.scale,
            y: panel.y + PADDING * self.scale + line as f32 * ROW_HEIGHT * self.scale,
            w: panel.w - 2.0 * PADDING * self.scale,
            h: ROW_HEIGHT * self.scale,
        }
    }

    /// The row of `action` (the title is line 0).
    #[must_use]
    pub fn row(self, action: Action) -> Rect {
        let index = Action::ALL.iter().position(|&a| a == action).unwrap_or(0);
        self.line(1 + index)
    }

    /// What is under `point` when the menu is open.
    #[must_use]
    pub fn hit(self, point: Vec2) -> Hit {
        if let Some(action) = Action::ALL
            .into_iter()
            .find(|&a| self.row(a).contains(point))
        {
            Hit::Row(action)
        } else if self.panel().contains(point) {
            Hit::Panel
        } else {
            Hit::Outside
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Row(Action),
    Panel,
    Outside,
}

/// A translucent plate behind interface text.
pub fn plate(canvas: &mut Canvas, rect: Rect, ui: &UiColors) {
    canvas.rect(rect, rgba(ui.panel, 0.88));
    canvas.rect(Rect { h: 1.0, ..rect }, rgba(ui.dim, 0.5));
}

fn text_at(canvas: &mut Canvas, row: Rect, column: usize, scale: f32, text: &str, color: Color) {
    let y = row.y + (ROW_HEIGHT - GLYPH_HEIGHT as f32) * 0.5 * scale;
    canvas.text(
        Vec2::new(row.x + (column * ADVANCE) as f32 * scale, y),
        scale,
        text,
        color,
    );
}

/// Draws the open menu; `hover` highlights the row under the cursor.
pub fn paint(
    canvas: &mut Canvas,
    layout: Layout,
    state: MenuState,
    ui: &UiColors,
    hover: Option<Action>,
) {
    let scale = layout.scale;
    let (text, dim, accent) = (rgba(ui.text, 1.0), rgba(ui.dim, 1.0), rgba(ui.accent, 1.0));
    plate(canvas, layout.panel(), ui);

    text_at(canvas, layout.line(0), 0, scale, "MENU", accent);
    for action in Action::ALL {
        let row = layout.row(action);
        if hover == Some(action) {
            canvas.rect(row, rgba(ui.accent, 0.2));
        }
        let (label, value) = describe(action, state);
        text_at(canvas, row, 0, scale, label, text);
        text_at(canvas, row, LABEL_COLUMNS, scale, value, accent);
        text_at(
            canvas,
            row,
            LABEL_COLUMNS + VALUE_COLUMNS,
            scale,
            &format!("[{}]", action.hotkey().1),
            dim,
        );
    }

    let heading = 1 + Action::ALL.len() + 1;
    text_at(canvas, layout.line(heading), 0, scale, "CONTROLS", accent);
    for (i, (input, effect)) in CONTROLS.iter().enumerate() {
        let row = layout.line(heading + 1 + i);
        text_at(canvas, row, 0, scale, input, text);
        text_at(canvas, row, CONTROLS_KEY_COLUMNS, scale, effect, dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeId;

    fn state() -> MenuState {
        MenuState {
            settings: Settings::default(),
            map_mode: false,
        }
    }

    #[test]
    fn every_action_has_a_distinct_hotkey_that_finds_it_again() {
        for action in Action::ALL {
            assert_eq!(Action::for_key(action.hotkey().0), Some(action));
        }
        let mut keys: Vec<_> = Action::ALL.iter().map(|a| a.hotkey().1).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Action::ALL.len());
        assert_eq!(Action::for_key(KeyCode::KeyQ), None);
    }

    #[test]
    fn rows_show_the_current_values() {
        let mut s = state();
        assert_eq!(describe(Action::ToggleMapMode, s), ("VIEW", "GLOBE"));
        assert_eq!(describe(Action::CycleTheme, s).1, "COMMAND");
        s.map_mode = true;
        s.settings.theme = ThemeId::Paper;
        s.settings.names = NameMode::English;
        s.settings.grid_negative = true;
        s.settings.toggle_buildings();
        assert_eq!(describe(Action::ToggleMapMode, s).1, "FLAT MAP");
        assert_eq!(describe(Action::CycleTheme, s).1, "PAPER");
        assert_eq!(describe(Action::CycleNames, s).1, "ENGLISH");
        assert_eq!(describe(Action::ToggleGrid, s).1, "INVERTED");
        assert_eq!(describe(Action::ToggleBuildingView, s).1, "TOP-DOWN");
    }

    #[test]
    fn rows_are_stacked_inside_the_panel_and_hit_testing_finds_them() {
        let layout = Layout::new(2.0);
        let panel = layout.panel();
        let mut previous_bottom = f32::MIN;
        for action in Action::ALL {
            let row = layout.row(action);
            assert!(row.y >= previous_bottom && row.x >= panel.x);
            assert!(row.x + row.w <= panel.x + panel.w && row.y + row.h <= panel.y + panel.h);
            previous_bottom = row.y + row.h;
            let centre = Vec2::new(row.x + row.w * 0.5, row.y + row.h * 0.5);
            assert_eq!(layout.hit(centre), Hit::Row(action));
        }
        assert_eq!(
            layout.hit(Vec2::new(panel.x + 1.0, panel.y + 1.0)),
            Hit::Panel
        );
        assert_eq!(
            layout.hit(Vec2::new(panel.x + panel.w + 5.0, panel.y)),
            Hit::Outside
        );
    }

    #[test]
    fn the_longest_texts_fit_their_columns() {
        for action in Action::ALL {
            for theme in ThemeId::ALL {
                let mut s = state();
                s.settings.theme = theme;
                s.map_mode = true;
                let (label, value) = describe(action, s);
                assert!(label.len() < LABEL_COLUMNS, "{label}");
                assert!(value.len() < VALUE_COLUMNS, "{value}");
            }
        }
        for (key, effect) in CONTROLS {
            assert!(key.len() < CONTROLS_KEY_COLUMNS, "{key}");
            assert!(
                CONTROLS_KEY_COLUMNS + effect.len() <= TEXT_COLUMNS,
                "{effect}"
            );
        }
    }

    #[test]
    fn painting_draws_something_and_scales_with_the_interface() {
        let mut small = Canvas::new(Vec2::new(1000.0, 800.0));
        let mut big = Canvas::new(Vec2::new(1000.0, 800.0));
        let ui = ThemeId::Command.theme().ui;
        paint(&mut small, Layout::new(1.0), state(), &ui, None);
        paint(&mut big, Layout::new(2.0), state(), &ui, Some(Action::Home));
        assert_ne!(small.vertices(), []);
        assert!(
            big.vertices().len() > small.vertices().len(),
            "the hover highlight adds a rectangle"
        );
    }
}
