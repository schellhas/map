//! Builds the heads-up display's input from the scene (shared by the window and screenshots).

use mapcore::camera::CameraView;

use crate::scene::Scene;
use crate::ui::canvas::Rect;
use crate::ui::hud::Hud;
use crate::ui::menu::{Action, MenuState};
use crate::ui::scale_bar::ground_meters_per_pixel;
use mapmesh::Role;

/// What the interface needs to know about `scene` as seen through `view`.
#[must_use]
pub fn of(
    scene: &Scene,
    view: &CameraView,
    menu_open: bool,
    hover: Option<Action>,
    scale: f32,
    drag_box: Option<Rect>,
) -> Hud {
    Hud {
        menu: MenuState {
            settings: scene.settings,
            map_mode: scene.camera.is_map_mode(),
        },
        menu_open,
        hover,
        meters_per_pixel: ground_meters_per_pixel(view),
        scale,
        drag_box,
        highlight: scene.settings.theme.theme().color(Role::Highlight),
    }
}
