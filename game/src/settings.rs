//! User-facing settings. The menu and the hotkeys drive the same struct.

use crate::theme::ThemeId;

/// How buildings are drawn, on the globe and on the flat map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuildingView {
    /// Extruded boxes: walls and roofs (on the flat map seen from an angle).
    #[default]
    Extruded,
    /// Strictly orthogonal from above: flat footprints, no walls.
    TopDown,
}

/// Which names of places are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameMode {
    Off,
    /// As written on site: Japanese in Japan, German in Germany, ...
    #[default]
    Local,
    /// The English name where OSM has one, else the local name.
    English,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// `false`: 128 grey grid at 50 % opacity. `true`: opaque grid that inverts
    /// whatever is behind it.
    pub grid_negative: bool,
    pub names: NameMode,
    pub theme: ThemeId,
    pub buildings: BuildingView,
}

impl Settings {
    pub fn toggle_grid_negative(&mut self) {
        self.grid_negative = !self.grid_negative;
    }

    pub fn cycle_names(&mut self) {
        self.names = match self.names {
            NameMode::Off => NameMode::Local,
            NameMode::Local => NameMode::English,
            NameMode::English => NameMode::Off,
        };
    }

    pub fn cycle_theme(&mut self) {
        self.theme = self.theme.next();
    }

    pub fn toggle_buildings(&mut self) {
        self.buildings = match self.buildings {
            BuildingView::Extruded => BuildingView::TopDown,
            BuildingView::TopDown => BuildingView::Extruded,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_command_room_look_with_local_names_and_extruded_buildings() {
        let s = Settings::default();
        assert!(!s.grid_negative);
        assert_eq!(s.names, NameMode::Local);
        assert_eq!(s.theme, ThemeId::Command);
        assert_eq!(s.buildings, BuildingView::Extruded);
    }

    #[test]
    fn toggles_flip_back_and_forth() {
        let mut s = Settings::default();
        s.toggle_grid_negative();
        s.toggle_buildings();
        assert!(s.grid_negative);
        assert_eq!(s.buildings, BuildingView::TopDown);
        s.toggle_grid_negative();
        s.toggle_buildings();
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn names_cycle_through_local_english_and_off() {
        let mut s = Settings::default();
        s.cycle_names();
        assert_eq!(s.names, NameMode::English);
        s.cycle_names();
        assert_eq!(s.names, NameMode::Off);
        s.cycle_names();
        assert_eq!(s.names, NameMode::Local);
    }

    #[test]
    fn cycling_the_theme_visits_all_and_returns() {
        let mut s = Settings::default();
        let first = s.theme;
        let mut seen = vec![first];
        loop {
            s.cycle_theme();
            if s.theme == first {
                break;
            }
            seen.push(s.theme);
        }
        assert_eq!(seen.len(), ThemeId::ALL.len());
    }
}
