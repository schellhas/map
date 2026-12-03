//! A settings form: a title and rows with a label and a control each: a switch, a drop-down list,
//! a slider or a button. Pure code like the rest of the game: it keeps the values and the state
//! of the controls (which row has the focus, which list is open, which slider is being dragged),
//! reacts to the mouse and the keyboard, and makes a draw list. The shell reads the values.

use crate::draw::{DrawList, Item};
use crate::font;
use crate::geom::{Bounds, Point};
use crate::theme::Role;

/// Which characters can be typed into a text row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharFilter {
    /// The characters of the name of a map.
    Name,
}

impl CharFilter {
    pub fn allows(self, c: char) -> bool {
        match self {
            Self::Name => crate::creator::store::is_name_char(c),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Switch { on: bool },
    /// A drop-down list: shows the chosen option and opens a list of all of them.
    Choice { options: Vec<String>, selected: usize },
    /// A slider; `suffix` is written after the number (like `%`).
    Slider { min: u32, max: u32, step: u32, value: u32, suffix: &'static str },
    /// A line of text that can be typed into (only characters that the filter allows).
    Text { value: String, max_chars: usize, allowed: CharFilter },
    /// A line that only shows something: not a control, the focus skips it.
    Info { text: String },
    /// Does something when pressed, like going back.
    Button,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub control: Control,
    /// A row that is not enabled is shown dimmed and does not react.
    pub enabled: bool,
}

impl Row {
    pub fn new(label: &str, control: Control) -> Self {
        Self { label: label.to_string(), control, enabled: true }
    }

    /// Whether the row takes part in input (it is enabled and not only a line of text).
    fn reacts(&self) -> bool {
        self.enabled && !matches!(self.control, Control::Info { .. })
    }
}

/// What the form is made of, from top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Heading(String),
    Row(Row),
}

/// What an input did, for the one who reads the values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// The value of this row (counted over the rows, not the headings) changed.
    Changed(usize),
    /// This button row was pressed.
    Pressed(usize),
    /// Enter was pressed while this text row was being edited.
    Submitted(usize),
}

// Sizes are multiples of the text scale `t` (screen pixels per font pixel).
const LABEL_WIDTH_T: f32 = 90.0;
const COLUMN_GAP_T: f32 = 6.0;
const CONTROL_WIDTH_T: f32 = 120.0;
const ROW_HEIGHT_T: f32 = 15.0;
const ROW_GAP_T: f32 = 3.0;
const HEADING_HEIGHT_T: f32 = 9.0;
const SECTION_GAP_T: f32 = 6.0;
const TITLE_GAP_T: f32 = 12.0;
const PADDING_T: f32 = 4.0;
const SIDE_MARGIN_PX: f32 = 20.0;
const MAX_TEXT_SCALE: u32 = 4;
const SWITCH_WIDTH_T: f32 = 28.0;
const SWITCH_HEIGHT_T: f32 = 11.0;
const KNOB_T: f32 = 9.0;
/// The room for the number at the right end of a slider.
const SLIDER_VALUE_WIDTH_T: f32 = 28.0;
const SLIDER_TRACK_HEIGHT_T: f32 = 3.0;
const KNOB_WIDTH_T: f32 = 5.0;
const KNOB_HEIGHT_T: f32 = 11.0;
const BUTTON_WIDTH_T: f32 = 60.0;

/// The place of one row on the screen.
#[derive(Clone, Debug, PartialEq)]
struct RowPlace {
    /// The whole row, label and control.
    row: Bounds,
    control: Bounds,
}

#[derive(Clone, Debug, PartialEq)]
struct Geometry {
    t: u32,
    title: Point,
    headings: Vec<Point>,
    rows: Vec<RowPlace>,
}

/// How the title of a form looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FormStyle {
    /// The title is this many times bigger than the text.
    pub title_scale: u32,
    /// Space above the title, as a share of the height of the area.
    pub top_share: f32,
}

impl FormStyle {
    /// A form that fills the screen.
    pub const SCREEN: Self = Self { title_scale: 3, top_share: 0.1 };
    /// A form in a side bar, next to something else.
    pub const PANEL: Self = Self { title_scale: 2, top_share: 0.02 };
}

pub struct Form {
    title: String,
    entries: Vec<Entry>,
    geometry: Geometry,
    area: Bounds,
    style: FormStyle,
    focused: usize,
    /// The text row that is being typed into.
    editing: Option<usize>,
    /// The drop-down list that is open: its row and the option that is highlighted.
    open: Option<(usize, usize)>,
    /// The slider that is being dragged.
    dragging: Option<usize>,
}

impl Form {
    /// A form in `area` of the screen. An empty title leaves the title out.
    pub fn new(title: &str, entries: Vec<Entry>, area: Bounds, style: FormStyle) -> Self {
        let geometry = Self::layout(title, &entries, area, style);
        let mut form = Self { title: title.to_string(), entries, geometry, area, style, focused: 0, editing: None, open: None, dragging: None };
        form.focused = form.first_enabled().unwrap_or(0);
        form
    }

    /// A form that fills a screen of this size.
    pub fn on_screen(title: &str, entries: Vec<Entry>, width_px: f32, height_px: f32) -> Self {
        Self::new(title, entries, Bounds::new(0.0, 0.0, width_px, height_px), FormStyle::SCREEN)
    }

    pub fn area(&self) -> Bounds {
        self.area
    }

    pub fn resize(&mut self, area: Bounds) {
        self.geometry = Self::layout(&self.title, &self.entries, area, self.style);
        self.area = area;
    }

    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.entries.iter().filter_map(|e| if let Entry::Row(r) = e { Some(r) } else { None })
    }

    fn row_mut(&mut self, index: usize) -> &mut Row {
        self.entries.iter_mut().filter_map(|e| if let Entry::Row(r) = e { Some(r) } else { None }).nth(index).expect("a row with this index")
    }

    pub fn row(&self, index: usize) -> &Row {
        self.rows().nth(index).expect("a row with this index")
    }

    pub fn row_count(&self) -> usize {
        self.rows().count()
    }

    pub fn focused(&self) -> usize {
        self.focused
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Closes the open drop-down list. True if there was one.
    pub fn close_list(&mut self) -> bool {
        self.open.take().is_some()
    }

    /// Whether a row reacts to input.
    pub fn set_enabled(&mut self, index: usize, enabled: bool) {
        self.row_mut(index).enabled = enabled;
        if !enabled && self.open.is_some_and(|(row, _)| row == index) {
            self.open = None;
        }
    }

    pub fn set_switch(&mut self, index: usize, value: bool) {
        if let Control::Switch { on } = &mut self.row_mut(index).control {
            *on = value;
        }
    }

    pub fn set_choice(&mut self, index: usize, value: usize) {
        if let Control::Choice { options, selected } = &mut self.row_mut(index).control {
            *selected = value.min(options.len().saturating_sub(1));
        }
    }

    pub fn set_slider(&mut self, index: usize, value: u32) {
        if let Control::Slider { min, max, step, value: v, .. } = &mut self.row_mut(index).control {
            *v = snap(value, *min, *max, *step);
        }
    }

    fn first_enabled(&self) -> Option<usize> {
        self.rows().position(Row::reacts)
    }

    // ---- layout ----

    /// The biggest text size at which everything fits, and where everything is.
    fn layout(title: &str, entries: &[Entry], area: Bounds, style: FormStyle) -> Geometry {
        let panel_t = LABEL_WIDTH_T + COLUMN_GAP_T + CONTROL_WIDTH_T;
        let title_width = |t: u32| font::text_width(title, t * style.title_scale) as f32;
        let title_t = if title.is_empty() { 0.0 } else { 7.0 * style.title_scale as f32 + TITLE_GAP_T };
        let content_t: f32 = entries.iter().map(entry_height_t).sum();
        let total_height = |t: f32| style.top_share * area.height() + (title_t + content_t) * t;
        let fits = |t: u32| title_width(t).max(panel_t * t as f32) + 2.0 * SIDE_MARGIN_PX <= area.width() && total_height(t as f32) <= area.height();
        let t = (1..=MAX_TEXT_SCALE).rev().find(|&t| fits(t)).unwrap_or(1);
        let unit = t as f32;

        let left = area.min.x + (area.width() - panel_t * unit) / 2.0;
        let title_at = Point::new(area.min.x + (area.width() - title_width(t)) / 2.0, area.min.y + style.top_share * area.height());
        let mut y = title_at.y + title_t * unit;
        let (mut headings, mut rows) = (Vec::new(), Vec::new());
        for entry in entries {
            match entry {
                Entry::Heading(_) => {
                    headings.push(Point::new(left, y + SECTION_GAP_T * unit / 2.0));
                }
                Entry::Row(row) => {
                    let is_button = matches!(row.control, Control::Button);
                    let row_bounds = if is_button {
                        Bounds::new(area.min.x + (area.width() - BUTTON_WIDTH_T * unit) / 2.0, y, BUTTON_WIDTH_T * unit, ROW_HEIGHT_T * unit)
                    } else {
                        Bounds::new(left, y, panel_t * unit, ROW_HEIGHT_T * unit)
                    };
                    let control = if is_button {
                        row_bounds
                    } else {
                        Bounds::new(left + (LABEL_WIDTH_T + COLUMN_GAP_T) * unit, y, CONTROL_WIDTH_T * unit, ROW_HEIGHT_T * unit)
                    };
                    rows.push(RowPlace { row: row_bounds, control });
                }
            }
            y += entry_height_t(entry) * unit;
        }
        Geometry { t, title: title_at, headings, rows }
    }

    // ---- where things are (for the mouse, and for tests) ----

    /// The middle of the control of a row.
    pub fn control_center(&self, row: usize) -> Point {
        self.geometry.rows[row].control.center()
    }

    /// The middle of an option of the list of a row, as it is drawn when the list is open.
    pub fn option_center(&self, row: usize, option: usize) -> Point {
        self.list_places(row)[option].center()
    }

    /// The x positions of the left and right end of the track of a slider.
    pub fn slider_track(&self, row: usize) -> (f32, f32) {
        self.track(row)
    }

    // ---- hit testing ----

    /// The row whose control (or, for switches and buttons, whole row) is under the point.
    fn row_at(&self, p: Point) -> Option<usize> {
        self.rows().zip(&self.geometry.rows).position(|(row, place)| {
            let area = if matches!(row.control, Control::Switch { .. } | Control::Button) { place.row } else { place.control };
            row.reacts() && area.contains(p)
        })
    }

    /// Where the options of an open drop-down list are.
    fn list_places(&self, row: usize) -> Vec<Bounds> {
        let place = &self.geometry.rows[row];
        let Control::Choice { options, .. } = &self.row(row).control else { return Vec::new() };
        let (h, count) = (ROW_HEIGHT_T * self.geometry.t as f32, options.len() as f32);
        // Below the control, or above it when there is no room below.
        let below = place.control.max.y + count * h <= self.area.max.y;
        let top = if below { place.control.max.y } else { place.control.min.y - count * h };
        (0..options.len()).map(|i| Bounds::new(place.control.min.x, top + i as f32 * h, place.control.width(), h)).collect()
    }

    fn option_at(&self, row: usize, p: Point) -> Option<usize> {
        self.list_places(row).iter().position(|b| b.contains(p))
    }

    /// The value of the slider at a position on its track.
    fn slider_value_at(&self, row: usize, x: f32) -> u32 {
        let Control::Slider { min, max, step, .. } = self.row(row).control else { return 0 };
        let (from, to) = self.track(row);
        let share = ((x - from) / (to - from)).clamp(0.0, 1.0);
        snap(min + (share * (max - min) as f32).round() as u32, min, max, step)
    }

    /// The left and right end of the track of a slider.
    fn track(&self, row: usize) -> (f32, f32) {
        let (control, unit) = (self.geometry.rows[row].control, self.geometry.t as f32);
        (control.min.x + KNOB_WIDTH_T * unit / 2.0 + PADDING_T * unit / 2.0, control.max.x - SLIDER_VALUE_WIDTH_T * unit)
    }

    // ---- input ----

    /// The mouse moved: a slider that is dragged follows it, an open list highlights the option
    /// under it, otherwise the row under it gets the focus.
    pub fn cursor_moved(&mut self, p: Point) -> Outcome {
        if let Some(row) = self.dragging {
            return self.set_slider_from(row, p.x);
        }
        if let Some((row, _)) = self.open {
            if let Some(option) = self.option_at(row, p) {
                self.open = Some((row, option));
            }
            return Outcome::Nothing;
        }
        if let Some(row) = self.row_at(p) {
            self.focused = row;
        }
        Outcome::Nothing
    }

    pub fn press(&mut self, p: Point) -> Outcome {
        if let Some((row, _)) = self.open {
            let chosen = self.option_at(row, p);
            self.open = None;
            return chosen.map_or(Outcome::Nothing, |option| self.choose(row, option));
        }
        let clicked = self.row_at(p);
        if self.editing.is_some_and(|row| clicked != Some(row)) {
            self.editing = None;
        }
        let Some(row) = clicked else { return Outcome::Nothing };
        self.focused = row;
        match self.row(row).control {
            Control::Switch { on } => self.set_on(row, !on),
            Control::Choice { selected, .. } => {
                self.open = Some((row, selected));
                Outcome::Nothing
            }
            Control::Slider { .. } => {
                self.dragging = Some(row);
                self.set_slider_from(row, p.x)
            }
            Control::Text { .. } => {
                self.editing = Some(row);
                Outcome::Nothing
            }
            Control::Info { .. } => Outcome::Nothing,
            Control::Button => Outcome::Pressed(row),
        }
    }

    // ---- typing into a text row ----

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Starts typing into a text row.
    pub fn start_editing(&mut self, row: usize) {
        if matches!(self.row(row).control, Control::Text { .. }) {
            self.focused = row;
            self.editing = Some(row);
        }
    }

    /// Ends the typing. True if a text row was being edited.
    pub fn stop_editing(&mut self) -> bool {
        self.editing.take().is_some()
    }

    /// Typed characters go into the text row that is being edited (the allowed ones, up to its length).
    pub fn type_text(&mut self, typed: &str) -> Outcome {
        let Some(row) = self.editing else { return Outcome::Nothing };
        let Control::Text { value, max_chars, allowed } = &mut self.row_mut(row).control else { return Outcome::Nothing };
        let before = value.len();
        for c in typed.chars().filter(|&c| allowed.allows(c)) {
            if value.chars().count() < *max_chars {
                value.push(c);
            }
        }
        if value.len() == before { Outcome::Nothing } else { Outcome::Changed(row) }
    }

    pub fn backspace(&mut self) -> Outcome {
        let Some(row) = self.editing else { return Outcome::Nothing };
        let Control::Text { value, .. } = &mut self.row_mut(row).control else { return Outcome::Nothing };
        if value.pop().is_some() { Outcome::Changed(row) } else { Outcome::Nothing }
    }

    /// The text of a text row.
    pub fn text_of(&self, index: usize) -> &str {
        match &self.row(index).control {
            Control::Text { value, .. } => value,
            _ => "",
        }
    }

    pub fn set_text(&mut self, index: usize, text: &str) {
        if let Control::Text { value, max_chars, allowed } = &mut self.row_mut(index).control {
            *value = text.chars().filter(|&c| allowed.allows(c)).take(*max_chars).collect();
        }
    }

    pub fn set_info(&mut self, index: usize, text: &str) {
        if let Control::Info { text: shown } = &mut self.row_mut(index).control {
            *shown = text.to_string();
        }
    }

    pub fn release(&mut self) {
        self.dragging = None;
    }

    pub fn up(&mut self) {
        self.move_focus(-1);
    }

    pub fn down(&mut self) {
        self.move_focus(1);
    }

    pub fn left(&mut self) -> Outcome {
        self.nudge(-1)
    }

    pub fn right(&mut self) -> Outcome {
        self.nudge(1)
    }

    pub fn enter(&mut self) -> Outcome {
        if let Some((row, option)) = self.open.take() {
            return self.choose(row, option);
        }
        if let Some(row) = self.editing.take() {
            return Outcome::Submitted(row);
        }
        let row = self.focused;
        if !self.row(row).reacts() {
            return Outcome::Nothing;
        }
        match self.row(row).control {
            Control::Switch { on } => self.set_on(row, !on),
            Control::Choice { selected, .. } => {
                self.open = Some((row, selected));
                Outcome::Nothing
            }
            Control::Text { .. } => {
                self.editing = Some(row);
                Outcome::Nothing
            }
            Control::Slider { .. } | Control::Info { .. } => Outcome::Nothing,
            Control::Button => Outcome::Pressed(row),
        }
    }

    /// Up and down: move the highlight of an open list, or else the focus to the next row that
    /// reacts (round the ends).
    fn move_focus(&mut self, direction: i32) {
        if let Some((row, option)) = self.open {
            let count = match &self.row(row).control {
                Control::Choice { options, .. } => options.len(),
                _ => return,
            };
            self.open = Some((row, (option + count).wrapping_add_signed(direction as isize) % count));
            return;
        }
        let count = self.row_count();
        let mut at = self.focused;
        for _ in 0..count {
            at = (at + count).wrapping_add_signed(direction as isize) % count;
            if self.row(at).reacts() {
                self.focused = at;
                self.editing = None;
                return;
            }
        }
    }

    /// Left and right: a slider moves by a step, a list goes to the next option, a switch is set.
    fn nudge(&mut self, direction: i32) -> Outcome {
        let row = self.focused;
        if self.open.is_some() || self.editing.is_some() || !self.row(row).reacts() {
            return Outcome::Nothing;
        }
        match self.row(row).control.clone() {
            Control::Switch { .. } => self.set_on(row, direction > 0),
            Control::Choice { options, selected } => self.choose(row, (selected + options.len()).wrapping_add_signed(direction as isize) % options.len()),
            Control::Slider { min, max, step, value, .. } => {
                let wanted = (value as i64 + i64::from(direction) * i64::from(step)).clamp(i64::from(min), i64::from(max)) as u32;
                self.set_slider_value(row, wanted)
            }
            Control::Text { .. } | Control::Info { .. } | Control::Button => Outcome::Nothing,
        }
    }

    fn set_on(&mut self, row: usize, value: bool) -> Outcome {
        let Control::Switch { on } = &mut self.row_mut(row).control else { return Outcome::Nothing };
        if *on == value {
            return Outcome::Nothing;
        }
        *on = value;
        Outcome::Changed(row)
    }

    fn choose(&mut self, row: usize, option: usize) -> Outcome {
        let Control::Choice { options, selected } = &mut self.row_mut(row).control else { return Outcome::Nothing };
        if option >= options.len() || *selected == option {
            return Outcome::Nothing;
        }
        *selected = option;
        Outcome::Changed(row)
    }

    fn set_slider_from(&mut self, row: usize, x: f32) -> Outcome {
        let value = self.slider_value_at(row, x);
        self.set_slider_value(row, value)
    }

    fn set_slider_value(&mut self, row: usize, wanted: u32) -> Outcome {
        let Control::Slider { min, max, step, value, .. } = &mut self.row_mut(row).control else { return Outcome::Nothing };
        let new = snap(wanted, *min, *max, *step);
        if new == *value {
            return Outcome::Nothing;
        }
        *value = new;
        Outcome::Changed(row)
    }

    // ---- drawing ----

    pub fn draw(&self) -> DrawList {
        let t = self.geometry.t;
        let unit = t as f32;
        let mut list = DrawList::new();
        if !self.title.is_empty() {
            list.push(Item::Text { pos: self.geometry.title, text: self.title.clone(), role: Role::Title, scale: t * self.style.title_scale });
        }
        let mut headings = self.geometry.headings.iter();
        for entry in &self.entries {
            if let Entry::Heading(text) = entry
                && let Some(&pos) = headings.next()
            {
                list.push(Item::Text { pos, text: text.to_uppercase(), role: Role::TextDim, scale: t });
            }
        }
        for (index, (row, place)) in self.rows().zip(&self.geometry.rows).enumerate() {
            self.draw_row(&mut list, index, row, place, unit);
        }
        if let Some((row, highlighted)) = self.open {
            self.draw_list(&mut list, row, highlighted, unit);
        }
        list
    }

    fn draw_row(&self, list: &mut DrawList, index: usize, row: &Row, place: &RowPlace, unit: f32) {
        let t = self.geometry.t;
        let focused = index == self.focused;
        let text_role = if row.enabled { Role::PanelText } else { Role::TextDim };
        if focused && row.reacts() {
            list.push(fill(place.row, Role::Button));
        }
        if !matches!(row.control, Control::Button) {
            list.push(Item::Text { pos: Point::new(place.row.min.x + PADDING_T * unit, place.row.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: row.label.clone(), role: text_role, scale: t });
        }
        let c = place.control;
        match &row.control {
            Control::Switch { on } => {
                let switch = Bounds::new(c.min.x + PADDING_T * unit / 2.0, c.min.y + (c.height() - SWITCH_HEIGHT_T * unit) / 2.0, SWITCH_WIDTH_T * unit, SWITCH_HEIGHT_T * unit);
                list.push(fill(switch, if *on && row.enabled { Role::ButtonActive } else { Role::Track }));
                let knob_x = if *on { switch.max.x - KNOB_T * unit - unit } else { switch.min.x + unit };
                list.push(fill(Bounds::new(knob_x, switch.min.y + (switch.height() - KNOB_T * unit) / 2.0, KNOB_T * unit, KNOB_T * unit), if row.enabled { Role::Handle } else { Role::TextDim }));
                let word = if *on { "On" } else { "Off" };
                list.push(Item::Text { pos: Point::new(switch.max.x + PADDING_T * unit, c.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: word.to_string(), role: text_role, scale: t });
            }
            Control::Choice { options, selected } => {
                list.push(fill(c, Role::Track));
                list.push(Item::Text { pos: Point::new(c.min.x + PADDING_T * unit, c.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: options[*selected].clone(), role: text_role, scale: t });
                let arrow = if self.open.is_some_and(|(r, _)| r == index) { "^" } else { "v" };
                list.push(Item::Text { pos: Point::new(c.max.x - (PADDING_T + 6.0) * unit, c.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: arrow.to_string(), role: Role::TextDim, scale: t });
            }
            Control::Slider { min, max, value, suffix, .. } => {
                let (from, to) = self.track(index);
                let mid = c.min.y + c.height() / 2.0;
                let half = SLIDER_TRACK_HEIGHT_T * unit / 2.0;
                let share = (*value - *min) as f32 / (*max - *min) as f32;
                let knob_x = from + share * (to - from);
                list.push(fill(Bounds::new(from, mid - half, to - from, 2.0 * half), Role::Track));
                if row.enabled {
                    list.push(fill(Bounds::new(from, mid - half, knob_x - from, 2.0 * half), Role::ButtonActive));
                }
                list.push(fill(Bounds::new(knob_x - KNOB_WIDTH_T * unit / 2.0, mid - KNOB_HEIGHT_T * unit / 2.0, KNOB_WIDTH_T * unit, KNOB_HEIGHT_T * unit), if row.enabled { Role::Handle } else { Role::TextDim }));
                list.push(Item::Text { pos: Point::new(to + PADDING_T * unit, c.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: format!("{value}{suffix}"), role: text_role, scale: t });
            }
            Control::Text { value, .. } => {
                list.push(fill(c, Role::Track));
                let cursor = if self.editing == Some(index) { "_" } else { "" };
                list.push(Item::Text { pos: Point::new(c.min.x + PADDING_T * unit, c.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: format!("{value}{cursor}"), role: text_role, scale: t });
            }
            Control::Info { text } => {
                list.push(Item::Text { pos: Point::new(c.min.x + PADDING_T * unit, c.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: text.clone(), role: text_role, scale: t });
            }
            Control::Button => {
                list.push(fill(c, if focused { Role::ButtonActive } else { Role::Button }));
                let width = font::text_width(&row.label, t) as f32;
                list.push(Item::Text { pos: Point::new(c.min.x + (c.width() - width) / 2.0, c.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: row.label.clone(), role: Role::PanelText, scale: t });
            }
        }
    }

    fn draw_list(&self, list: &mut DrawList, row: usize, highlighted: usize, unit: f32) {
        let Control::Choice { options, selected } = &self.row(row).control else { return };
        for (i, (place, option)) in self.list_places(row).iter().zip(options).enumerate() {
            list.push(fill(*place, if i == highlighted { Role::ButtonActive } else { Role::Button }));
            let marker = if i == *selected { "> " } else { "  " };
            list.push(Item::Text { pos: Point::new(place.min.x + PADDING_T * unit, place.min.y + centred(ROW_HEIGHT_T, 7.0, unit)), text: format!("{marker}{option}"), role: Role::PanelText, scale: self.geometry.t });
        }
    }
}

/// Moves a value onto the scale of a slider.
fn snap(value: u32, min: u32, max: u32, step: u32) -> u32 {
    let stepped = (value.clamp(min, max) - min + step / 2) / step * step + min;
    stepped.min(max)
}

fn entry_height_t(entry: &Entry) -> f32 {
    match entry {
        Entry::Heading(_) => SECTION_GAP_T + HEADING_HEIGHT_T,
        Entry::Row(_) => ROW_HEIGHT_T + ROW_GAP_T,
    }
}

fn fill(b: Bounds, role: Role) -> Item {
    Item::Fill { points: b.to_polygon().points, role }
}

/// The distance from the top of a box of `outer` height to a text of `inner` height in its middle.
fn centred(outer: f32, inner: f32, unit: f32) -> f32 {
    (outer - inner) * unit / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 1280.0;
    const H: f32 = 800.0;

    fn entries() -> Vec<Entry> {
        let options = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        vec![
            Entry::Heading("General".into()),
            Entry::Row(Row::new("Font", Control::Choice { options: options(&["Pixel", "Mono"]), selected: 0 })),
            Entry::Heading("Video".into()),
            Entry::Row(Row::new("Fullscreen", Control::Switch { on: false })),
            Entry::Row(Row::new("Resolution", Control::Choice { options: options(&["1024 x 640", "1280 x 720", "1280 x 800", "1600 x 900"]), selected: 2 })),
            Entry::Row(Row::new("FPS limit", Control::Slider { min: 30, max: 360, step: 10, value: 60, suffix: "" })),
            Entry::Row(Row::new("Back", Control::Button)),
        ]
    }

    const FONT: usize = 0;
    const FULLSCREEN: usize = 1;
    const RESOLUTION: usize = 2;
    const FPS: usize = 3;
    const BACK: usize = 4;

    fn form() -> Form {
        Form::on_screen("Settings", entries(), W, H)
    }

    fn control_center(f: &Form, row: usize) -> Point {
        f.geometry.rows[row].control.center()
    }

    fn texts(list: &DrawList) -> Vec<String> {
        list.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect()
    }

    // ---- layout ----

    #[test]
    fn the_rows_are_stacked_under_the_title_inside_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1280.0, 800.0), (1024.0, 640.0), (800.0, 600.0), (640.0, 480.0)] {
            let f = Form::on_screen("Settings", entries(), w, h);
            let places = &f.geometry.rows;
            assert_eq!(places.len(), 5);
            for pair in places.windows(2) {
                assert!(pair[1].row.min.y >= pair[0].row.max.y, "{w}x{h}: rows overlap");
            }
            assert!(places.iter().all(|p| p.row.min.x >= 0.0 && p.row.max.x <= w && p.row.max.y <= h), "{w}x{h}: a row is off the screen");
            assert!(places[0].row.min.y > f.geometry.title.y);
        }
    }

    #[test]
    fn labels_and_controls_sit_in_two_columns_and_the_button_is_centred() {
        let f = form();
        let (font, fullscreen) = (&f.geometry.rows[FONT], &f.geometry.rows[FULLSCREEN]);
        assert_eq!(font.control.min.x, fullscreen.control.min.x);
        assert!(font.control.min.x > font.row.min.x + LABEL_WIDTH_T);
        let back = &f.geometry.rows[BACK];
        assert!((back.row.center().x - W / 2.0).abs() < 0.01);
    }

    #[test]
    fn a_big_screen_gets_big_text() {
        let big = Form::on_screen("Settings", entries(), 1920.0, 1080.0);
        let small = Form::on_screen("Settings", entries(), 640.0, 480.0);
        assert!(big.geometry.t > small.geometry.t);
    }

    // ---- switches ----

    #[test]
    fn a_click_on_a_switch_or_its_label_flips_it() {
        let mut f = form();
        assert_eq!(f.press(control_center(&f, FULLSCREEN)), Outcome::Changed(FULLSCREEN));
        assert_eq!(f.row(FULLSCREEN).control, Control::Switch { on: true });
        let on_label = Point::new(f.geometry.rows[FULLSCREEN].row.min.x + 5.0, f.geometry.rows[FULLSCREEN].row.center().y);
        assert_eq!(f.press(on_label), Outcome::Changed(FULLSCREEN));
        assert_eq!(f.row(FULLSCREEN).control, Control::Switch { on: false });
    }

    #[test]
    fn the_arrow_keys_set_a_switch_and_enter_flips_it() {
        let mut f = form();
        f.down();
        assert_eq!(f.focused(), FULLSCREEN);
        assert_eq!(f.right(), Outcome::Changed(FULLSCREEN));
        assert_eq!(f.right(), Outcome::Nothing, "it is on already");
        assert_eq!(f.left(), Outcome::Changed(FULLSCREEN));
        assert_eq!(f.left(), Outcome::Nothing);
        assert_eq!(f.enter(), Outcome::Changed(FULLSCREEN));
        assert_eq!(f.row(FULLSCREEN).control, Control::Switch { on: true });
    }

    // ---- drop-down lists ----

    #[test]
    fn a_click_opens_the_list_and_a_click_on_an_option_chooses_it_and_closes_it() {
        let mut f = form();
        assert_eq!(f.press(control_center(&f, RESOLUTION)), Outcome::Nothing);
        assert!(f.is_open());
        let option = f.list_places(RESOLUTION)[3].center();
        assert_eq!(f.press(option), Outcome::Changed(RESOLUTION));
        assert!(!f.is_open());
        assert!(matches!(f.row(RESOLUTION).control, Control::Choice { selected: 3, .. }));
    }

    #[test]
    fn the_list_lies_below_the_control_and_above_it_when_there_is_no_room() {
        let f = form();
        let below = f.list_places(RESOLUTION);
        assert_eq!(below.len(), 4);
        assert!((below[0].min.y - f.geometry.rows[RESOLUTION].control.max.y).abs() < 0.01);
        let short = Form::on_screen("Settings", entries(), 1280.0, 360.0);
        let above = short.list_places(RESOLUTION);
        assert!(above[3].max.y <= short.geometry.rows[RESOLUTION].control.min.y + 0.01);
    }

    #[test]
    fn a_click_beside_an_open_list_closes_it_without_changing_anything() {
        let mut f = form();
        f.press(control_center(&f, RESOLUTION));
        assert_eq!(f.press(Point::new(2.0, 2.0)), Outcome::Nothing);
        assert!(!f.is_open());
        assert!(matches!(f.row(RESOLUTION).control, Control::Choice { selected: 2, .. }));
    }

    #[test]
    fn choosing_the_option_that_is_already_chosen_changes_nothing() {
        let mut f = form();
        f.press(control_center(&f, RESOLUTION));
        let same = f.list_places(RESOLUTION)[2].center();
        assert_eq!(f.press(same), Outcome::Nothing);
    }

    #[test]
    fn the_keyboard_opens_the_list_moves_in_it_chooses_and_escape_closes_it() {
        let mut f = form();
        (0..2).for_each(|_| f.down());
        assert_eq!(f.focused(), RESOLUTION);
        assert_eq!(f.enter(), Outcome::Nothing);
        assert!(f.is_open());
        f.down();
        f.down();
        assert_eq!(f.enter(), Outcome::Changed(RESOLUTION), "wrapped from the last back to the first, then the second");
        assert!(matches!(f.row(RESOLUTION).control, Control::Choice { selected: 0, .. }));
        f.enter();
        assert!(f.close_list());
        assert!(!f.close_list());
    }

    #[test]
    fn left_and_right_go_to_the_next_option_without_opening_the_list() {
        let mut f = form();
        assert_eq!(f.right(), Outcome::Changed(FONT));
        assert!(matches!(f.row(FONT).control, Control::Choice { selected: 1, .. }));
        assert_eq!(f.right(), Outcome::Changed(FONT), "round the end");
        assert!(matches!(f.row(FONT).control, Control::Choice { selected: 0, .. }));
        assert!(!f.is_open());
    }

    #[test]
    fn the_mouse_over_an_open_list_highlights_an_option() {
        let mut f = form();
        f.press(control_center(&f, RESOLUTION));
        let second = f.list_places(RESOLUTION)[1].center();
        f.cursor_moved(second);
        assert_eq!(f.open, Some((RESOLUTION, 1)));
    }

    // ---- sliders ----

    #[test]
    fn a_click_on_the_track_sets_the_value_and_a_drag_follows_the_mouse() {
        let mut f = form();
        let (from, to) = f.track(FPS);
        let y = f.geometry.rows[FPS].control.center().y;
        assert_eq!(f.press(Point::new(to, y)), Outcome::Changed(FPS));
        assert!(matches!(f.row(FPS).control, Control::Slider { value: 360, .. }));
        assert_eq!(f.cursor_moved(Point::new(from, y + 40.0)), Outcome::Changed(FPS), "the mouse may leave the track sideways");
        assert!(matches!(f.row(FPS).control, Control::Slider { value: 30, .. }));
        f.cursor_moved(Point::new((from + to) / 2.0, y));
        let Control::Slider { value, .. } = f.row(FPS).control else { panic!() };
        assert!((190..=200).contains(&value) && (value - 30) % 10 == 0, "{value}");
        f.release();
        assert_eq!(f.cursor_moved(Point::new(to, y)), Outcome::Nothing, "after the release the mouse no longer drags");
    }

    #[test]
    fn the_slider_moves_by_one_step_with_the_arrow_keys_and_stops_at_the_ends() {
        let mut f = form();
        (0..3).for_each(|_| f.down());
        assert_eq!(f.focused(), FPS);
        assert_eq!(f.right(), Outcome::Changed(FPS));
        assert!(matches!(f.row(FPS).control, Control::Slider { value: 70, .. }));
        assert_eq!(f.left(), Outcome::Changed(FPS));
        f.set_slider(FPS, 30);
        assert_eq!(f.left(), Outcome::Nothing, "the lower end");
        f.set_slider(FPS, 360);
        assert_eq!(f.right(), Outcome::Nothing, "the upper end");
    }

    #[test]
    fn values_set_from_outside_are_put_on_the_scale() {
        let mut f = form();
        f.set_slider(FPS, 144);
        assert!(matches!(f.row(FPS).control, Control::Slider { value: 140, .. }));
        f.set_slider(FPS, 9999);
        assert!(matches!(f.row(FPS).control, Control::Slider { value: 360, .. }));
        f.set_choice(FONT, 7);
        assert!(matches!(f.row(FONT).control, Control::Choice { selected: 1, .. }));
        f.set_switch(FULLSCREEN, true);
        assert_eq!(f.row(FULLSCREEN).control, Control::Switch { on: true });
    }

    // ---- focus, disabled rows, buttons ----

    #[test]
    fn the_focus_follows_the_mouse_and_the_arrow_keys_wrap_round() {
        let mut f = form();
        f.cursor_moved(control_center(&f, FPS));
        assert_eq!(f.focused(), FPS);
        f.down();
        assert_eq!(f.focused(), BACK);
        f.down();
        assert_eq!(f.focused(), FONT);
        f.up();
        assert_eq!(f.focused(), BACK);
    }

    #[test]
    fn a_disabled_row_is_skipped_and_does_not_react() {
        let mut f = form();
        f.set_enabled(RESOLUTION, false);
        assert_eq!(f.press(control_center(&f, RESOLUTION)), Outcome::Nothing);
        assert!(!f.is_open());
        f.cursor_moved(f.geometry.rows[FULLSCREEN].control.center());
        f.down();
        assert_eq!(f.focused(), FPS, "the resolution is skipped");
        f.set_enabled(FPS, false);
        assert_eq!(f.press(control_center(&f, FPS)), Outcome::Nothing);
        f.up();
        assert_eq!(f.focused(), FULLSCREEN);
    }

    #[test]
    fn disabling_a_row_closes_its_list() {
        let mut f = form();
        f.press(control_center(&f, RESOLUTION));
        f.set_enabled(RESOLUTION, false);
        assert!(!f.is_open());
    }

    #[test]
    fn the_button_reports_that_it_was_pressed() {
        let mut f = form();
        assert_eq!(f.press(control_center(&f, BACK)), Outcome::Pressed(BACK));
        f.cursor_moved(control_center(&f, BACK));
        assert_eq!(f.enter(), Outcome::Pressed(BACK));
    }

    #[test]
    fn a_click_on_nothing_does_nothing() {
        let mut f = form();
        assert_eq!(f.press(Point::new(3.0, 3.0)), Outcome::Nothing);
        assert_eq!(f.right(), Outcome::Changed(FONT), "the focus stayed where it was");
    }

    // ---- drawing ----

    #[test]
    fn the_picture_shows_the_title_headings_labels_and_values() {
        let texts = texts(&form().draw());
        for wanted in ["Settings", "GENERAL", "VIDEO", "Font", "Pixel", "Fullscreen", "Off", "Resolution", "1280 x 800", "FPS limit", "60", "Back"] {
            assert!(texts.iter().any(|t| t == wanted), "no {wanted}: {texts:?}");
        }
    }

    #[test]
    fn an_open_list_is_drawn_last_with_all_its_options_and_marks_the_chosen_one() {
        let mut f = form();
        f.press(control_center(&f, RESOLUTION));
        let picture = f.draw();
        let tail = texts(&picture[picture.len() - 8..].to_vec());
        assert_eq!(tail, ["  1024 x 640", "  1280 x 720", "> 1280 x 800", "  1600 x 900"]);
        assert!(picture.iter().any(|i| matches!(i, Item::Text { text, .. } if text == "^")), "the arrow points up while it is open");
    }

    #[test]
    fn disabled_rows_are_drawn_dimmed_and_without_the_accent_colour() {
        let mut f = form();
        f.set_enabled(FPS, false);
        let picture = f.draw();
        assert!(picture.iter().any(|i| matches!(i, Item::Text { text, role: Role::TextDim, .. } if text == "FPS limit")));
        assert!(picture.iter().any(|i| matches!(i, Item::Text { text, role: Role::TextDim, .. } if text == "60")));
    }

    #[test]
    fn the_knob_of_a_slider_moves_with_its_value() {
        let knob_x = |f: &Form| {
            f.draw()
                .iter()
                .filter_map(|i| if let Item::Fill { points, role: Role::Handle } = i { Some(Bounds::enclosing(points)) } else { None })
                .map(|b| b.center().x)
                .fold(0.0, f32::max)
        };
        let mut f = form();
        let low = knob_x(&f);
        f.set_slider(FPS, 300);
        assert!(knob_x(&f) > low);
    }

    #[test]
    fn snapping_puts_values_on_the_scale() {
        assert_eq!(snap(64, 30, 360, 10), 60);
        assert_eq!(snap(65, 30, 360, 10), 70);
        assert_eq!(snap(1, 30, 360, 10), 30);
        assert_eq!(snap(1000, 30, 360, 10), 360);
    }
}
