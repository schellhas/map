//! Colour themes. A theme maps every mesh [`Role`] to a colour and defines the background, the
//! grid and the interface colours. All values are display-space sRGB.

use mapmesh::Role;

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeId {
    /// Intelligence-agency command room: pure black, greys, cool blues.
    #[default]
    Command,
    /// Like Command, but not pure black: dark grey and gentler colours, easier on the eyes.
    Soft,
    /// Familiar map colours on a soft background; easy on the eyes.
    Atlas,
    /// Light, quiet, print-like.
    Paper,
    /// The colours of a satellite photo: dark green nature, grey roads, deep blue water; flat
    /// colours, no textures.
    Satellite,
}

impl ThemeId {
    pub const ALL: [Self; 5] = [
        Self::Command,
        Self::Soft,
        Self::Atlas,
        Self::Paper,
        Self::Satellite,
    ];

    #[must_use]
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|&id| id == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    /// The theme called `name` (any letter case).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|id| id.theme().name.eq_ignore_ascii_case(name))
    }

    #[must_use]
    pub fn theme(self) -> &'static Theme {
        match self {
            Self::Command => &COMMAND,
            Self::Soft => &SOFT,
            Self::Atlas => &ATLAS,
            Self::Paper => &PAPER,
            Self::Satellite => &SATELLITE,
        }
    }
}

/// Colours of the interface drawn over the map.
#[derive(Clone, Copy, Debug)]
pub struct UiColors {
    pub panel: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub accent: Rgb,
}

#[derive(Debug)]
pub struct Theme {
    pub name: &'static str,
    /// Space around the globe and the area outside the flat map.
    pub background: Rgb,
    pub grid: Rgb,
    pub ui: UiColors,
    colors: fn(Role) -> Rgb,
}

impl Theme {
    #[must_use]
    pub fn color(&self, role: Role) -> Rgb {
        (self.colors)(role)
    }
}

const fn grey(level: u8) -> Rgb {
    [level, level, level]
}

fn command_colors(role: Role) -> Rgb {
    match role {
        Role::Land => [12, 14, 18],
        Role::Water => [16, 44, 76],
        Role::WaterLine => [52, 112, 176],
        Role::Green => [14, 42, 28],
        Role::Roof => [120, 128, 140],
        Role::Wall => [78, 84, 96],
        Role::BoundaryCountry => [150, 160, 184],
        Role::BoundaryRegion => [104, 114, 138],
        Role::BoundaryDistrict => [72, 80, 100],
        Role::BoundaryLocal => [48, 54, 70],
        Role::RoadMotorway => grey(240),
        Role::RoadTrunk => grey(225),
        Role::RoadPrimary => grey(205),
        Role::RoadSecondary => grey(175),
        Role::RoadTertiary => grey(145),
        Role::RoadResidential => grey(112),
        Role::RoadService => grey(82),
        Role::RoadPath => grey(58),
        Role::Highlight => [255, 32, 32],
    }
}

fn soft_colors(role: Role) -> Rgb {
    match role {
        Role::Land => [26, 27, 30],
        Role::Water => [30, 50, 72],
        Role::WaterLine => [70, 110, 150],
        Role::Green => [30, 48, 38],
        Role::Roof => [112, 116, 124],
        Role::Wall => [76, 80, 90],
        Role::BoundaryCountry => [140, 148, 166],
        Role::BoundaryRegion => [100, 108, 126],
        Role::BoundaryDistrict => [74, 80, 96],
        Role::BoundaryLocal => [54, 58, 70],
        Role::RoadMotorway => grey(220),
        Role::RoadTrunk => grey(205),
        Role::RoadPrimary => grey(188),
        Role::RoadSecondary => grey(160),
        Role::RoadTertiary => grey(132),
        Role::RoadResidential => grey(102),
        Role::RoadService => grey(76),
        Role::RoadPath => grey(56),
        Role::Highlight => [255, 64, 64],
    }
}

fn satellite_colors(role: Role) -> Rgb {
    match role {
        Role::Land => [96, 94, 90],
        Role::Water => [22, 46, 70],
        Role::WaterLine => [36, 70, 104],
        Role::Green => [38, 60, 36],
        Role::Roof => [150, 146, 140],
        Role::Wall => [112, 108, 102],
        Role::BoundaryCountry => [214, 210, 190],
        Role::BoundaryRegion => [180, 176, 160],
        Role::BoundaryDistrict => [150, 146, 132],
        Role::BoundaryLocal => [124, 120, 108],
        Role::RoadMotorway => grey(196),
        Role::RoadTrunk => grey(184),
        Role::RoadPrimary => grey(168),
        Role::RoadSecondary => grey(150),
        Role::RoadTertiary => grey(132),
        Role::RoadResidential => grey(116),
        Role::RoadService => grey(104),
        Role::RoadPath => [112, 104, 92],
        Role::Highlight => [255, 40, 40],
    }
}

fn atlas_colors(role: Role) -> Rgb {
    match role {
        Role::Land => [235, 231, 220],
        Role::Water => [165, 203, 232],
        Role::WaterLine => [104, 158, 208],
        Role::Green => [190, 219, 170],
        Role::Roof => [214, 205, 192],
        Role::Wall => [186, 176, 162],
        Role::BoundaryCountry => [140, 84, 150],
        Role::BoundaryRegion => [166, 120, 172],
        Role::BoundaryDistrict => [190, 156, 194],
        Role::BoundaryLocal => [210, 188, 212],
        Role::RoadMotorway => [222, 106, 62],
        Role::RoadTrunk => [232, 138, 74],
        Role::RoadPrimary => [238, 170, 82],
        Role::RoadSecondary => [226, 190, 96],
        Role::RoadTertiary => [128, 122, 114],
        Role::RoadResidential => [156, 150, 142],
        Role::RoadService => [182, 176, 168],
        Role::RoadPath => [198, 146, 128],
        Role::Highlight => [214, 30, 30],
    }
}

fn paper_colors(role: Role) -> Rgb {
    match role {
        Role::Land => [250, 250, 248],
        Role::Water => [206, 226, 242],
        Role::WaterLine => [146, 184, 214],
        Role::Green => [224, 238, 218],
        Role::Roof => [226, 226, 230],
        Role::Wall => [194, 196, 204],
        Role::BoundaryCountry => [84, 90, 118],
        Role::BoundaryRegion => [126, 132, 154],
        Role::BoundaryDistrict => [164, 168, 186],
        Role::BoundaryLocal => [196, 198, 210],
        Role::RoadMotorway => grey(40),
        Role::RoadTrunk => grey(62),
        Role::RoadPrimary => grey(84),
        Role::RoadSecondary => grey(108),
        Role::RoadTertiary => grey(132),
        Role::RoadResidential => grey(160),
        Role::RoadService => grey(184),
        Role::RoadPath => grey(204),
        Role::Highlight => [208, 24, 24],
    }
}

static COMMAND: Theme = Theme {
    name: "COMMAND",
    background: [0, 0, 0],
    grid: grey(128),
    ui: UiColors {
        panel: [0, 0, 0],
        text: [214, 220, 230],
        dim: [120, 128, 142],
        accent: [96, 200, 160],
    },
    colors: command_colors,
};

static SOFT: Theme = Theme {
    name: "SOFT",
    background: [16, 16, 16],
    grid: [110, 110, 114],
    ui: UiColors {
        panel: [16, 16, 16],
        text: [204, 208, 214],
        dim: [116, 122, 134],
        accent: [120, 190, 170],
    },
    colors: soft_colors,
};

static SATELLITE: Theme = Theme {
    name: "SATELLITE",
    background: [20, 42, 66],
    grid: [140, 150, 160],
    ui: UiColors {
        panel: [24, 28, 24],
        text: [226, 228, 220],
        dim: [150, 156, 146],
        accent: [214, 190, 96],
    },
    colors: satellite_colors,
};

static ATLAS: Theme = Theme {
    name: "ATLAS",
    background: [52, 64, 82],
    grid: [118, 126, 140],
    ui: UiColors {
        panel: [34, 42, 56],
        text: [236, 238, 242],
        dim: [160, 170, 186],
        accent: [240, 176, 84],
    },
    colors: atlas_colors,
};

static PAPER: Theme = Theme {
    name: "PAPER",
    background: [238, 240, 243],
    grid: [150, 154, 164],
    ui: UiColors {
        panel: [255, 255, 255],
        text: [32, 36, 44],
        dim: [108, 114, 126],
        accent: [30, 110, 200],
    },
    colors: paper_colors,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(c: Rgb) -> u32 {
        u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2])
    }

    #[test]
    fn next_visits_every_theme_once_per_round() {
        let mut id = ThemeId::default();
        let mut seen = Vec::new();
        for _ in 0..ThemeId::ALL.len() {
            seen.push(id);
            id = id.next();
        }
        assert_eq!(id, ThemeId::default());
        seen.sort_by_key(|id| *id as u8);
        seen.dedup();
        assert_eq!(seen.len(), ThemeId::ALL.len());
    }

    #[test]
    fn themes_are_found_by_name_in_any_case() {
        assert_eq!(ThemeId::from_name("atlas"), Some(ThemeId::Atlas));
        assert_eq!(ThemeId::from_name("PAPER"), Some(ThemeId::Paper));
        assert_eq!(ThemeId::from_name("soft"), Some(ThemeId::Soft));
        assert_eq!(ThemeId::from_name("Satellite"), Some(ThemeId::Satellite));
        assert_eq!(ThemeId::from_name("nope"), None);
    }

    #[test]
    fn command_keeps_the_pure_black_background_and_128_grid() {
        let theme = ThemeId::Command.theme();
        assert_eq!(theme.background, [0, 0, 0]);
        assert_eq!(theme.grid, [128, 128, 128]);
    }

    #[test]
    fn only_the_light_theme_has_a_light_background_and_the_others_are_not_pure_black_or_white() {
        assert!(luma(ThemeId::Paper.theme().background) > luma(ThemeId::Atlas.theme().background));
        for id in [
            ThemeId::Soft,
            ThemeId::Atlas,
            ThemeId::Paper,
            ThemeId::Satellite,
        ] {
            let bg = id.theme().background;
            assert!(bg != [0, 0, 0] && bg != [255, 255, 255], "{id:?}");
        }
    }

    #[test]
    fn roads_stand_out_from_the_land_and_bigger_roads_more() {
        for id in ThemeId::ALL {
            let theme = id.theme();
            let land = i64::from(luma(theme.color(Role::Land)));
            let contrast = |role| (i64::from(luma(theme.color(role))) - land).abs();
            assert!(
                contrast(Role::RoadMotorway) > contrast(Role::RoadPath),
                "{id:?}"
            );
            assert!(contrast(Role::RoadMotorway) > 600, "{id:?}");
        }
    }

    #[test]
    fn text_is_readable_on_its_panel() {
        for id in ThemeId::ALL {
            let ui = id.theme().ui;
            let gap = (i64::from(luma(ui.text)) - i64::from(luma(ui.panel))).abs();
            assert!(gap > 1200, "{id:?}: {gap}");
        }
    }
}
