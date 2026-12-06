//! Pages with maps: choosing a map to play, the list of the player's own maps and what can be done
//! with one of them (play, edit, rename, delete).

use super::dialogs::{Confirm, NameDialog};
use super::play::Play;
use super::{list_click, list_key, Chosen, Context, Dirty, Page, Transition};
use crate::draw::{DrawList, Item};
use crate::font;
use crate::game::{Button, Key};
use crate::generate::generate;
use crate::geom::Point;
use crate::list::List;
use crate::theme::Role;

const BUTTON_WIDTH_T: f32 = 120.0;
/// How many maps one page of a list shows.
const PAGE_SIZE: usize = 6;
const NEW_WORLD: &str = "New random world";
const BACK: &str = "Back";
const NEXT: &str = "More maps";
const HINT_GAP_PX: f32 = 18.0;

/// The names of the maps, a page at a time.
struct Paged {
    names: Vec<String>,
    page: usize,
}

impl Paged {
    fn new(names: Vec<String>) -> Self {
        Self { names, page: 0 }
    }

    fn pages(&self) -> usize {
        self.names.len().div_ceil(PAGE_SIZE).max(1)
    }

    fn visible(&self) -> &[String] {
        let from = (self.page * PAGE_SIZE).min(self.names.len());
        &self.names[from..(from + PAGE_SIZE).min(self.names.len())]
    }

    fn has_more(&self) -> bool {
        self.pages() > 1
    }

    fn next_page(&mut self) {
        self.page = (self.page + 1) % self.pages();
    }

    fn more_label(&self) -> String {
        format!("{NEXT} ({}/{})", self.page + 1, self.pages())
    }
}

fn map_names(ctx: &Context) -> Vec<String> {
    ctx.store.list().into_iter().map(|m| m.name).collect()
}

/// Writes a line of text under a list, centred.
fn note_below(list: &List, ctx: &Context, text: &str, role: Role) -> Item {
    let scale = list.text_scale();
    let width = font::text_width(text, scale) as f32;
    Item::Text { pos: Point::new((ctx.width_px - width) / 2.0, list.bottom() + HINT_GAP_PX), text: text.to_string(), role, scale }
}

// ---- choosing a map to play ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerPurpose {
    Singleplayer,
    Sandbox,
}

impl PickerPurpose {
    fn title(self) -> &'static str {
        match self {
            Self::Singleplayer => "Singleplayer",
            Self::Sandbox => "Sandbox",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PickerRow {
    NewWorld,
    Tokyo,
    Map(String),
    More,
    Back,
}

pub struct MapPicker {
    purpose: PickerPurpose,
    maps: Paged,
    rows: Vec<PickerRow>,
    list: List,
    /// A problem to tell the player, like a map that could not be opened.
    problem: Option<String>,
    dirty: Dirty,
}

impl MapPicker {
    pub fn new(ctx: &Context, purpose: PickerPurpose) -> Self {
        let mut picker = Self { purpose, maps: Paged::new(map_names(ctx)), rows: Vec::new(), list: List::new("", vec![String::new()], BUTTON_WIDTH_T, ctx.width_px, ctx.height_px), problem: None, dirty: Dirty::new() };
        picker.rebuild(ctx);
        picker.list.hover(ctx.cursor);
        picker
    }

    fn rebuild(&mut self, ctx: &Context) {
        let mut rows = vec![PickerRow::NewWorld, PickerRow::Tokyo];
        rows.extend(self.maps.visible().iter().cloned().map(PickerRow::Map));
        if self.maps.has_more() {
            rows.push(PickerRow::More);
        }
        rows.push(PickerRow::Back);
        let labels = rows
            .iter()
            .map(|r| match r {
                PickerRow::NewWorld => NEW_WORLD.to_string(),
                PickerRow::Tokyo => crate::examples::TOKYO_NAME.to_string(),
                PickerRow::Map(name) => name.clone(),
                PickerRow::More => self.maps.more_label(),
                PickerRow::Back => BACK.to_string(),
            })
            .collect();
        let highlighted = self.list.highlighted().min(rows.len() - 1);
        self.list = List::new(self.purpose.title(), labels, BUTTON_WIDTH_T, ctx.width_px, ctx.height_px);
        self.list.highlight(highlighted);
        self.rows = rows;
    }

    fn choose(&mut self, ctx: &Context, index: usize) -> Transition {
        self.dirty.mark();
        match self.rows[index].clone() {
            PickerRow::NewWorld => Transition::Push(Box::new(Play::new(ctx, generate(ctx.seed)))),
            PickerRow::Tokyo => match crate::examples::tokyo() {
                Ok(world) => Transition::Push(Box::new(Play::new(ctx, world))),
                Err(error) => {
                    self.problem = Some(format!("Cannot open {}: {error}", crate::examples::TOKYO_NAME));
                    Transition::Stay
                }
            },
            PickerRow::Map(name) => match ctx.store.load(&name) {
                Ok(world) => Transition::Push(Box::new(Play::new(ctx, world))),
                Err(error) => {
                    self.problem = Some(format!("Cannot open {name}: {error}"));
                    Transition::Stay
                }
            },
            PickerRow::More => {
                self.maps.next_page();
                self.rebuild(ctx);
                Transition::Stay
            }
            PickerRow::Back => Transition::Pop(1),
        }
    }
}

impl Page for MapPicker {
    fn resize(&mut self, ctx: &Context) {
        self.rebuild(ctx);
        self.dirty.mark();
    }

    fn resumed(&mut self, ctx: &Context) {
        self.maps = Paged::new(map_names(ctx));
        self.rebuild(ctx);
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
            Some(index) => self.choose(ctx, index),
            None => Transition::Stay,
        }
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        match list_key(&mut self.list, key) {
            Some(Chosen::Entry(index)) => self.choose(ctx, index),
            Some(Chosen::Back) => Transition::Pop(1),
            None => Transition::Stay,
        }
    }

    fn draw(&self, ctx: &Context) -> DrawList {
        let mut list = self.list.draw();
        if let Some(problem) = &self.problem {
            list.push(note_below(&self.list, ctx, problem, Role::TextDim));
        }
        list
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}

// ---- the player's own maps ----

#[derive(Clone, Debug, PartialEq, Eq)]
enum MineRow {
    Map(String),
    More,
    Back,
}

pub struct MyMaps {
    maps: Paged,
    rows: Vec<MineRow>,
    list: List,
    dirty: Dirty,
}

impl MyMaps {
    pub fn new(ctx: &Context) -> Self {
        let mut page = Self { maps: Paged::new(map_names(ctx)), rows: Vec::new(), list: List::new("", vec![String::new()], BUTTON_WIDTH_T, ctx.width_px, ctx.height_px), dirty: Dirty::new() };
        page.rebuild(ctx);
        page.list.hover(ctx.cursor);
        page
    }

    fn rebuild(&mut self, ctx: &Context) {
        let mut rows: Vec<MineRow> = self.maps.visible().iter().cloned().map(MineRow::Map).collect();
        if self.maps.has_more() {
            rows.push(MineRow::More);
        }
        rows.push(MineRow::Back);
        let labels = rows
            .iter()
            .map(|r| match r {
                MineRow::Map(name) => name.clone(),
                MineRow::More => self.maps.more_label(),
                MineRow::Back => BACK.to_string(),
            })
            .collect();
        let highlighted = self.list.highlighted().min(rows.len() - 1);
        self.list = List::new("My maps", labels, BUTTON_WIDTH_T, ctx.width_px, ctx.height_px);
        self.list.highlight(highlighted);
        self.rows = rows;
    }

    fn choose(&mut self, ctx: &Context, index: usize) -> Transition {
        self.dirty.mark();
        match self.rows[index].clone() {
            MineRow::Map(name) => Transition::Push(Box::new(MapActions::new(ctx, &name))),
            MineRow::More => {
                self.maps.next_page();
                self.rebuild(ctx);
                Transition::Stay
            }
            MineRow::Back => Transition::Pop(1),
        }
    }
}

impl Page for MyMaps {
    fn resize(&mut self, ctx: &Context) {
        self.rebuild(ctx);
        self.dirty.mark();
    }

    /// A map may have been renamed or deleted.
    fn resumed(&mut self, ctx: &Context) {
        self.maps = Paged::new(map_names(ctx));
        self.rebuild(ctx);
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
            Some(index) => self.choose(ctx, index),
            None => Transition::Stay,
        }
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        match list_key(&mut self.list, key) {
            Some(Chosen::Entry(index)) => self.choose(ctx, index),
            Some(Chosen::Back) => Transition::Pop(1),
            None => Transition::Stay,
        }
    }

    fn draw(&self, ctx: &Context) -> DrawList {
        let mut list = self.list.draw();
        if self.maps.names.is_empty() {
            list.push(note_below(&self.list, ctx, "No maps yet. Make one with Map Creator.", Role::TextDim));
        }
        list
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}

// ---- what to do with one map ----

const ACTIONS: [&str; 4] = ["Play", "Rename", "Delete", "Back"];

pub struct MapActions {
    name: String,
    list: List,
    problem: Option<String>,
    dirty: Dirty,
}

impl MapActions {
    pub fn new(ctx: &Context, name: &str) -> Self {
        let mut list = List::new(name, ACTIONS.iter().map(|a| a.to_string()).collect(), BUTTON_WIDTH_T, ctx.width_px, ctx.height_px);
        list.hover(ctx.cursor);
        Self { name: name.to_string(), list, problem: None, dirty: Dirty::new() }
    }

    fn choose(&mut self, ctx: &Context, index: usize) -> Transition {
        self.dirty.mark();
        match ACTIONS[index] {
            "Play" => match ctx.store.load(&self.name) {
                Ok(world) => Transition::Push(Box::new(Play::new(ctx, world))),
                Err(error) => {
                    self.problem = Some(format!("Cannot open {}: {error}", self.name));
                    Transition::Stay
                }
            },
            "Rename" => Transition::Push(Box::new(NameDialog::rename(ctx, &self.name))),
            "Delete" => Transition::Push(Box::new(Confirm::delete_map(ctx, &self.name))),
            _ => Transition::Pop(1),
        }
    }
}

impl Page for MapActions {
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
            Some(index) => self.choose(ctx, index),
            None => Transition::Stay,
        }
    }

    fn key(&mut self, ctx: &Context, key: Key) -> Transition {
        self.dirty.mark();
        match list_key(&mut self.list, key) {
            Some(Chosen::Entry(index)) => self.choose(ctx, index),
            Some(Chosen::Back) => Transition::Pop(1),
            None => Transition::Stay,
        }
    }

    fn draw(&self, ctx: &Context) -> DrawList {
        let mut list = self.list.draw();
        if let Some(problem) = &self.problem {
            list.push(note_below(&self.list, ctx, problem, Role::TextDim));
        }
        list
    }

    fn take_dirty(&mut self) -> bool {
        self.dirty.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creator::store::MapStore;
    use crate::settings::Settings;
    use crate::world::World;

    struct Temp(std::path::PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn context(name: &str) -> (Temp, Context) {
        let folder = std::env::temp_dir().join(format!("oberbefehlshaber-maps-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        (Temp(folder.clone()), Context { settings: Settings::default(), store: MapStore::new(folder.join("maps")), seed: 3, width_px: 1280.0, height_px: 800.0, cursor: Point::new(1.0, 1.0), fps: 0 })
    }

    fn world() -> World {
        World::new(crate::geom::Bounds::new(0.0, 0.0, 100.0, 100.0))
    }

    fn texts(list: &DrawList) -> Vec<String> {
        list.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect()
    }

    fn click(page: &mut dyn Page, ctx: &mut Context, at: Point) -> Transition {
        ctx.cursor = at;
        page.button(ctx, Button::Left, false, false)
    }

    #[test]
    fn the_picker_offers_a_new_world_the_saved_maps_and_a_way_back() {
        let (_t, ctx) = context("picker");
        ctx.store.save("Beta", &world(), false).unwrap();
        ctx.store.save("Alpha", &world(), false).unwrap();
        let page = MapPicker::new(&ctx, PickerPurpose::Singleplayer);
        assert_eq!(texts(&page.draw(&ctx)), ["Singleplayer", "New random world", "Tokyo (Marunouchi)", "Alpha", "Beta", "Back"]);
        assert_eq!(texts(&MapPicker::new(&ctx, PickerPurpose::Sandbox).draw(&ctx))[0], "Sandbox");
    }

    #[test]
    fn choosing_a_world_or_a_map_starts_the_game() {
        let (_t, mut ctx) = context("start");
        ctx.store.save("Mine", &world(), false).unwrap();
        let mut page = MapPicker::new(&ctx, PickerPurpose::Singleplayer);
        let at = page.list.center_of(0);
        assert!(matches!(click(&mut page, &mut ctx, at), Transition::Push(_)));
        let at = page.list.center_of(1);
        assert!(matches!(click(&mut page, &mut ctx, at), Transition::Push(_)), "the map of Tokyo");
        let at = page.list.center_of(2);
        assert!(matches!(click(&mut page, &mut ctx, at), Transition::Push(_)), "a map of the player");
        let at = page.list.center_of(3);
        assert!(matches!(click(&mut page, &mut ctx, at), Transition::Pop(1)));
        assert!(matches!(page.key(&ctx, Key::Escape), Transition::Pop(1)));
    }

    #[test]
    fn a_map_that_cannot_be_opened_is_reported_and_the_list_goes_on() {
        let (_t, mut ctx) = context("broken");
        ctx.store.save("Fine", &world(), false).unwrap();
        std::fs::write(ctx.store.folder().join("Broken.map"), "not a map").unwrap();
        let mut page = MapPicker::new(&ctx, PickerPurpose::Singleplayer);
        let broken = texts(&page.draw(&ctx)).iter().position(|t| t == "Broken").unwrap() - 1;
        let at = page.list.center_of(broken);
        assert!(matches!(click(&mut page, &mut ctx, at), Transition::Stay));
        assert!(texts(&page.draw(&ctx)).iter().any(|t| t.starts_with("Cannot open Broken")));
    }

    #[test]
    fn many_maps_are_shown_a_page_at_a_time() {
        let (_t, mut ctx) = context("pages");
        for i in 0..8 {
            ctx.store.save(&format!("Map {i}"), &world(), false).unwrap();
        }
        let mut page = MyMaps::new(&ctx);
        let first = texts(&page.draw(&ctx));
        assert!(first.contains(&"Map 0".to_string()) && !first.contains(&"Map 7".to_string()));
        assert!(first.contains(&"More maps (1/2)".to_string()));
        let more = first.iter().position(|t| t == "More maps (1/2)").unwrap() - 1;
        let at = page.list.center_of(more);
        click(&mut page, &mut ctx, at);
        let second = texts(&page.draw(&ctx));
        assert!(second.contains(&"Map 7".to_string()) && !second.contains(&"Map 0".to_string()));
        assert!(second.contains(&"More maps (2/2)".to_string()), "the second page goes round to the first");
    }

    #[test]
    fn the_list_of_my_maps_has_a_hint_when_there_are_none_and_refreshes_when_it_is_shown_again() {
        let (_t, ctx) = context("mine");
        let mut page = MyMaps::new(&ctx);
        assert!(texts(&page.draw(&ctx)).iter().any(|t| t.starts_with("No maps yet")));
        ctx.store.save("Late", &world(), false).unwrap();
        page.resumed(&ctx);
        let t = texts(&page.draw(&ctx));
        assert!(t.contains(&"Late".to_string()) && !t.iter().any(|t| t.starts_with("No maps yet")));
    }

    #[test]
    fn a_map_opens_its_page_of_actions() {
        let (_t, mut ctx) = context("actions");
        ctx.store.save("Town", &world(), false).unwrap();
        let mut mine = MyMaps::new(&ctx);
        let at = mine.list.center_of(0);
        assert!(matches!(click(&mut mine, &mut ctx, at), Transition::Push(_)));
        let page = MapActions::new(&ctx, "Town");
        assert_eq!(texts(&page.draw(&ctx)), ["Town", "Play", "Rename", "Delete", "Back"]);
    }

    #[test]
    fn the_actions_play_rename_delete_and_back() {
        let (_t, mut ctx) = context("do");
        ctx.store.save("Town", &world(), false).unwrap();
        let mut page = MapActions::new(&ctx, "Town");
        for (index, expect_push) in [(0, true), (1, true), (2, true), (3, false)] {
            let at = page.list.center_of(index);
            let t = click(&mut page, &mut ctx, at);
            assert_eq!(matches!(t, Transition::Push(_)), expect_push, "action {index}");
            if !expect_push {
                assert!(matches!(t, Transition::Pop(1)));
            }
        }
    }

    #[test]
    fn playing_a_map_that_vanished_is_reported() {
        let (_t, mut ctx) = context("vanished");
        let mut page = MapActions::new(&ctx, "Ghost");
        let at = page.list.center_of(0);
        assert!(matches!(click(&mut page, &mut ctx, at), Transition::Stay));
        assert!(texts(&page.draw(&ctx)).iter().any(|t| t.starts_with("Cannot open Ghost")));
    }
}
