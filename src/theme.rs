//! Colours. Everything that is drawn has a *role*; the theme is the one place that turns roles into
//! colours.

use crate::world::{GreenKind, RoadClass, Usage};

/// What a drawn thing is, not what colour it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Ground,
    Green(GreenKind),
    River,
    Road(RoadClass),
    Rail,
    Building(Usage),
}

/// Red, green, blue, alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color(r, g, b, 255)
}

/// The default theme.
pub fn color(role: Role) -> Color {
    match role {
        Role::Ground => rgb(236, 232, 220),
        Role::Green(GreenKind::Meadow) => rgb(190, 220, 150),
        Role::Green(GreenKind::LightForest) => rgb(150, 195, 120),
        Role::Green(GreenKind::DenseForest) => rgb(100, 155, 95),
        Role::Green(GreenKind::Swamp) => rgb(135, 165, 130),
        Role::Green(GreenKind::Farmland) => rgb(225, 215, 150),
        Role::Green(GreenKind::Scrub) => rgb(180, 190, 130),
        Role::River => rgb(140, 190, 230),
        Role::Road(RoadClass::Alley) => rgb(250, 250, 250),
        Role::Road(RoadClass::Street) => rgb(255, 255, 255),
        Role::Road(RoadClass::Avenue) => rgb(255, 235, 170),
        Role::Road(RoadClass::Highway) => rgb(245, 190, 110),
        Role::Rail => rgb(90, 90, 100),
        Role::Building(Usage::Housing) => rgb(215, 190, 170),
        Role::Building(Usage::Health) => rgb(235, 150, 150),
        Role::Building(Usage::Office) => rgb(170, 180, 205),
        Role::Building(Usage::Education) => rgb(240, 210, 130),
        Role::Building(Usage::Commerce) => rgb(230, 170, 120),
        Role::Building(Usage::Industry) => rgb(170, 165, 175),
        Role::Building(Usage::Culture) => rgb(190, 160, 210),
        Role::Building(Usage::Civic) => rgb(150, 190, 190),
    }
}
