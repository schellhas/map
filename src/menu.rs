//! The entries of the main menu: the name of the game at the top and the list below it.

use crate::list::List;

pub const TITLE: &str = "Oberbefehlshaber";

/// The buttons of the main menu are this wide, in text scales.
const BUTTON_WIDTH_T: f32 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Singleplayer,
    Multiplayer,
    Sandbox,
    MapCreator,
    Settings,
    Quit,
}

impl Entry {
    /// In the order they are shown.
    pub const ALL: [Entry; 6] = [Self::Singleplayer, Self::Multiplayer, Self::Sandbox, Self::MapCreator, Self::Settings, Self::Quit];

    pub fn label(self) -> &'static str {
        match self {
            Self::Singleplayer => "Singleplayer",
            Self::Multiplayer => "Multiplayer",
            Self::Sandbox => "Sandbox",
            Self::MapCreator => "Map Creator",
            Self::Settings => "Settings",
            Self::Quit => "Quit",
        }
    }
}

/// The main menu as a list screen.
pub fn main_menu(width_px: f32, height_px: f32) -> List {
    List::new(TITLE, Entry::ALL.iter().map(|e| e.label().to_string()).collect(), BUTTON_WIDTH_T, width_px, height_px)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Item;

    #[test]
    fn the_menu_has_these_entries_in_this_order() {
        let labels: Vec<_> = Entry::ALL.iter().map(|e| e.label()).collect();
        assert_eq!(labels, ["Singleplayer", "Multiplayer", "Sandbox", "Map Creator", "Settings", "Quit"]);
        assert_eq!(TITLE, "Oberbefehlshaber");
    }

    #[test]
    fn the_main_menu_shows_the_title_and_the_entries() {
        let picture = main_menu(1280.0, 800.0).draw();
        let texts: Vec<&str> = picture.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect();
        assert_eq!(texts, ["Oberbefehlshaber", "Singleplayer", "Multiplayer", "Sandbox", "Map Creator", "Settings", "Quit"]);
    }
}
