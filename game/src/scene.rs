//! What is shown, independent of how it gets to the screen: camera, settings and streamed tiles.
//! The window loop and the headless screenshot both drive a [`Scene`].

use anyhow::Result;
use glam::Vec2;
use mapcore::camera::{Camera, CameraView};
use mapmesh::{Chunk, Label, LabelKind, highlight_chunk};
use maptiles::TileId;

use crate::cli::Options;
use crate::labels::paint::paint;
use crate::labels::placement::{Plate, place};
use crate::labels::selection::Selection;
use crate::labels::store::LabelStore;
use crate::settings::Settings;
use crate::text::atlas::GlyphCache;
use crate::text::batch::TextBatch;
use crate::text::font::Font;
use crate::tiles::{StreamUpdate, TileStreamer};
use crate::ui::menu::Action;

/// Altitude of the camera when jumping to the dataset.
const HOME_ALTITUDE_M: f64 = 40_000.0;

/// What the GPU's highlight must do after the selection or the tiles changed.
pub enum HighlightUpdate {
    /// It is up to date.
    Unchanged,
    /// Nothing is selected (or the selection has no outline).
    Clear,
    /// Show this outline.
    Show(Box<Chunk>),
}

impl HighlightUpdate {
    /// Applies the update to `show`, which takes the chunk to display or `None` to clear.
    pub fn apply(self, show: impl FnOnce(Option<&Chunk>)) {
        match self {
            Self::Unchanged => {}
            Self::Clear => show(None),
            Self::Show(chunk) => show(Some(&*chunk)),
        }
    }
}

/// A name on the screen that a click can select.
struct Pickable {
    plate: Plate,
    selection: Selection,
}

#[derive(Default)]
pub struct Scene {
    pub camera: Camera,
    pub settings: Settings,
    streamer: Option<TileStreamer>,
    /// `(lat, lon)` in radians of the dataset's centre.
    home: Option<(f64, f64)>,
    labels: LabelStore,
    /// `None` when the system has no font: then there are no names.
    glyphs: Option<GlyphCache>,
    /// The thing the user clicked on.
    selection: Option<Selection>,
    /// The names of the last frame, most important first.
    pickables: Vec<Pickable>,
    /// What the highlight on the GPU currently shows: the selection and the tiles it was made from.
    highlighted: Option<(Option<Selection>, Vec<TileId>)>,
}

impl Scene {
    /// The scene the command line asks for.
    ///
    /// # Errors
    /// Fails if the tile archive cannot be opened.
    pub fn new(options: &Options) -> Result<Self> {
        let streamer = options
            .data
            .as_deref()
            .map(TileStreamer::open)
            .transpose()?;
        let glyphs = match Font::load_system() {
            Ok(font) => Some(GlyphCache::new(font)),
            Err(error) => {
                eprintln!("names are off: {error:#}");
                None
            }
        };
        let mut scene = Self {
            home: streamer.as_ref().map(TileStreamer::dataset_center),
            streamer,
            glyphs,
            ..Self::default()
        };
        scene.settings = Settings {
            grid_negative: options.negative_grid,
            theme: options.theme,
            names: options.names,
            buildings: options.buildings,
        };
        match options.view {
            Some(view) => scene.camera.look_at(
                view.lat_deg.to_radians(),
                view.lon_deg.to_radians(),
                view.altitude_m,
            ),
            None => scene.go_home(),
        }
        let orientation = |deg: Option<f64>| deg.map_or(0.0, f64::to_radians);
        scene.camera.set_orientation(
            orientation(options.heading_deg),
            orientation(options.tilt_deg),
        );
        scene.camera.set_map_mode(options.map_mode);
        Ok(scene)
    }

    pub fn go_home(&mut self) {
        if let Some((lat, lon)) = self.home {
            self.camera.look_at(lat, lon, HOME_ALTITUDE_M);
        }
    }

    /// Carries out a menu / hotkey action.
    pub fn apply(&mut self, action: Action) {
        match action {
            Action::ToggleMapMode => self.camera.toggle_map_mode(),
            Action::CycleTheme => self.settings.cycle_theme(),
            Action::CycleNames => self.settings.cycle_names(),
            Action::ToggleGrid => self.settings.toggle_grid_negative(),
            Action::ToggleBuildingView => self.settings.toggle_buildings(),
            Action::ResetTilt => self.camera.reset_orientation(),
            Action::Home => self.go_home(),
        }
    }

    /// One streaming step for `view`: which tiles to draw, which to upload or drop.
    pub fn stream(&mut self, view: &CameraView) -> StreamUpdate {
        let update = self
            .streamer
            .as_mut()
            .map(|streamer| streamer.update(view))
            .unwrap_or_default();
        for (id, chunk) in &update.uploads {
            self.labels.insert(*id, &chunk.labels);
        }
        for id in &update.evictions {
            self.labels.remove(*id);
        }
        update
    }

    /// Lays out the names of the tiles in `draw` and paints them into `text`. `scale` is the
    /// interface scale.
    pub fn paint_names(
        &mut self,
        draw: &[TileId],
        view: &CameraView,
        scale: f32,
        text: &mut TextBatch,
    ) {
        let Some(glyphs) = &mut self.glyphs else {
            return;
        };
        glyphs.begin_frame();
        let placed = place(
            self.labels.of_tiles(draw),
            view,
            self.settings.names,
            scale,
            |name, px| glyphs.ink(name, px),
        );
        self.pickables = placed
            .iter()
            .map(|placed| Pickable {
                plate: placed.plate,
                selection: Selection::of(placed.label),
            })
            .collect();
        paint(
            &placed,
            self.selection.as_ref(),
            glyphs,
            text,
            self.settings.theme.theme(),
        );
    }

    /// A click at `at` (window pixels): selects the name under it, or clears the selection when
    /// it is on nothing.
    pub fn click(&mut self, at: Vec2) {
        self.selection = self
            .pickables
            .iter()
            .find(|pickable| pickable.plate.contains(at))
            .map(|pickable| pickable.selection.clone());
    }

    /// Selects the first named thing among the tiles in `draw` that is called `name` (in either
    /// language); `false` if there is none.
    pub fn select_named(&mut self, draw: &[TileId], name: &str) -> bool {
        let found = self
            .labels
            .of_tiles(draw)
            .filter(|label| label.kind != LabelKind::Boundary)
            .find(|label| label.names.local == name || label.names.english.as_deref() == Some(name))
            .map(Selection::of);
        let selected = found.is_some();
        self.selection = found;
        selected
    }

    /// The outline of the selection among the tiles in `draw`, if it changed since the last call.
    pub fn refresh_highlight(&mut self, draw: &[TileId]) -> HighlightUpdate {
        let state = (self.selection.clone(), draw.to_vec());
        if self.highlighted.as_ref() == Some(&state) {
            return HighlightUpdate::Unchanged;
        }
        let chunk = self.selection.as_ref().and_then(|selection| {
            let labels: Vec<&Label> = self.labels.of_tiles(draw).collect();
            highlight_chunk(&selection.outlines(&labels))
        });
        self.highlighted = Some(state);
        chunk.map_or(HighlightUpdate::Clear, |chunk| {
            HighlightUpdate::Show(Box::new(chunk))
        })
    }
}
