//! Colours. Everything that is drawn has a *role*; the theme is the one place that turns roles into
//! colours.

use crate::world::{DistrictKind, GreenKind, RoadClass, Usage};

/// What a drawn thing is, not what colour it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Beyond the edge of the map.
    Ground,
    Green(GreenKind),
    /// The ground of a built-up ward, by what its district is for.
    Ward(DistrictKind),
    /// Rivers, lakes and the sea.
    Water,
    /// The darker edge under every road.
    RoadEdge,
    Road(RoadClass),
    /// Lane lines on wide roads, and the divider between the two directions.
    RoadMarking,
    RoadDivider,
    /// The gravel bed of a rail and the steel tracks on it.
    Rail,
    RailTrack,
    Building(Usage),
    /// The 1 px outline of selected things and the selection box.
    Selection,
    /// The inside of the selection box while it is dragged.
    SelectionBox,
    /// Names on the map and the plate behind them.
    Label,
    LabelPlate,
    /// The info panel and its text.
    Panel,
    PanelText,
    /// The frame rate counter.
    Fps,
    /// The name of the game, and the buttons of the menus (one is highlighted).
    Title,
    Button,
    ButtonActive,
    /// Parts of the controls: the field behind a value, the knob of a slider and dimmed text.
    Track,
    Handle,
    TextDim,
    /// A junction of the street network in the map creator.
    Node,
    /// The graph view of the manual creator: the map area, the grid lines and the edges.
    MapArea,
    GridLine,
    GraphEdge,
    /// The line that is dragged from a node to make an edge.
    GraphDraft,
    /// A dark translucent veil that leaves the real-map preview visible behind the editor overlay.
    MapPreviewDim,
    /// Grid lines drawn over the faded real-map preview.
    MapPreviewGrid,
}

/// Red, green, blue, alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color(r, g, b, 255)
}

/// The default theme: flat colours like the ones a satellite photo shows, no textures.
pub fn color(role: Role) -> Color {
    match role {
        Role::Ground => rgb(10, 14, 22),
        Role::Green(GreenKind::Plain) => rgb(142, 148, 106),
        Role::Green(GreenKind::Meadow) => rgb(112, 142, 80),
        Role::Green(GreenKind::LightForest) => rgb(76, 108, 62),
        Role::Green(GreenKind::DenseForest) => rgb(42, 72, 46),
        Role::Green(GreenKind::Swamp) => rgb(68, 92, 72),
        Role::Green(GreenKind::Farmland) => rgb(176, 162, 104),
        Role::Green(GreenKind::Scrub) => rgb(124, 126, 86),
        Role::Green(GreenKind::Rocky) => rgb(138, 130, 118),
        Role::Green(GreenKind::Park) => rgb(92, 140, 76),
        Role::Ward(DistrictKind::Centre) => rgb(124, 122, 118),
        Role::Ward(DistrictKind::Commerce) => rgb(132, 128, 120),
        Role::Ward(DistrictKind::Government) => rgb(138, 136, 124),
        Role::Ward(DistrictKind::OldTown) => rgb(142, 126, 112),
        Role::Ward(DistrictKind::Housing) => rgb(136, 132, 116),
        Role::Ward(DistrictKind::Industry) => rgb(114, 116, 120),
        Role::Ward(DistrictKind::Suburb) => rgb(120, 136, 98),
        Role::Water => rgb(34, 72, 100),
        Role::RoadEdge => rgb(108, 108, 106),
        Role::Road(RoadClass::Alley) => rgb(140, 140, 138),
        Role::Road(RoadClass::Street) => rgb(160, 160, 158),
        Role::Road(RoadClass::Avenue) => rgb(180, 180, 177),
        Role::Road(RoadClass::Highway) => rgb(116, 118, 122),
        Role::RoadMarking => rgb(226, 226, 220),
        Role::RoadDivider => rgb(196, 196, 190),
        Role::Rail => rgb(150, 142, 128),
        Role::RailTrack => rgb(58, 54, 52),
        Role::Building(Usage::Housing) => rgb(178, 128, 104),
        Role::Building(Usage::Health) => rgb(216, 216, 214),
        Role::Building(Usage::Office) => rgb(112, 124, 140),
        Role::Building(Usage::Education) => rgb(192, 170, 138),
        Role::Building(Usage::Commerce) => rgb(198, 184, 166),
        Role::Building(Usage::Industry) => rgb(148, 151, 156),
        Role::Building(Usage::Culture) => rgb(170, 148, 132),
        Role::Building(Usage::Civic) => rgb(190, 178, 158),
        Role::Selection => rgb(230, 30, 30),
        Role::SelectionBox => Color(230, 30, 30, 40),
        Role::Label => rgb(30, 34, 44),
        Role::LabelPlate => Color(240, 240, 236, 215),
        Role::Panel => Color(20, 24, 32, 235),
        Role::PanelText => rgb(240, 240, 245),
        Role::Fps => rgb(0, 255, 0),
        Role::Title => rgb(236, 226, 200),
        Role::Button => rgb(30, 36, 48),
        Role::ButtonActive => rgb(64, 84, 118),
        Role::Track => rgb(46, 56, 76),
        Role::Handle => rgb(226, 232, 245),
        Role::TextDim => rgb(124, 132, 148),
        Role::Node => rgb(236, 150, 36),
        Role::MapArea => rgb(18, 24, 36),
        Role::GridLine => rgb(34, 44, 62),
        Role::GraphEdge => rgb(150, 172, 206),
        Role::GraphDraft => rgb(236, 226, 120),
        Role::MapPreviewDim => Color(0, 0, 0, 120),
        Role::MapPreviewGrid => Color(190, 205, 225, 210),
    }
}
