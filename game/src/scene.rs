//! What is shown, independent of how it gets to the screen: camera, settings and streamed tiles.
//! The window loop and the headless screenshot both drive a [`Scene`].

use std::sync::mpsc::{self, Receiver};
use std::thread;

use anyhow::Result;
use glam::Vec2;
use mapcore::camera::{Camera, CameraView};
use mapdata::LonLat;
use mapmesh::{Chunk, Label, LabelKind, highlight_chunk};
use maptiles::TileId;

use crate::cli::Options;
use crate::labels::paint::paint;
use crate::labels::placement::{Plate, place, project};
use crate::labels::selection::{Selection, SelectionSet};
use crate::labels::store::LabelStore;
use crate::search::index::{Entry, NameIndex};
use crate::search::paint::{Matches, paint as paint_search_box};
use crate::search::{MAX_RESULTS, SearchBox, fly_altitude_m};
use crate::settings::Settings;
use crate::text::atlas::GlyphCache;
use crate::text::batch::TextBatch;
use crate::text::font::Font;
use crate::tiles::{StreamUpdate, TileStreamer};
use crate::ui::canvas::Rect;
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

/// A box selection takes at most this many things.
const MAX_BOX_SELECTION: usize = 500;

/// A name on the screen that a click can select.
struct Pickable {
    plate: Plate,
    selection: Selection,
}

/// The names for searching: read from the archive on a background thread.
#[derive(Default)]
enum NamesState {
    #[default]
    None,
    Reading(Receiver<NameIndex>),
    Ready(NameIndex),
}

/// The matches of the last search, so that they are only worked out when the text changes.
struct CachedSearch {
    query: String,
    entries: Vec<Entry>,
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
    /// Everything the user selected.
    selection: SelectionSet,
    names: NamesState,
    last_search: Option<CachedSearch>,
    /// The camera view and the tiles drawn in the last frame (what a box selection looks at).
    frame: Option<(CameraView, Vec<TileId>)>,
    /// The names of the last frame, most important first.
    pickables: Vec<Pickable>,
    /// What the highlight on the GPU currently shows: the selection and the tiles it was made from.
    highlighted: Option<(SelectionSet, Vec<TileId>, u64)>,
    /// An outline shown for the selection although its tiles may not be loaded (the outline of a
    /// search result), and a counter that changes when it does.
    pinned: Vec<Vec<LonLat>>,
    pinned_version: u64,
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
        let names = streamer.as_ref().map_or(NamesState::None, |streamer| {
            let archive = streamer.archive();
            let (sender, receiver) = mpsc::channel();
            thread::spawn(move || {
                let _ = sender.send(NameIndex::build(&archive));
            });
            NamesState::Reading(receiver)
        });
        let mut scene = Self {
            home: streamer.as_ref().map(TileStreamer::dataset_center),
            streamer,
            glyphs,
            names,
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
            // Opening the search box is the window's business (it needs the keyboard).
            Action::OpenSearch => {}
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
        self.frame = Some((*view, draw.to_vec()));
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
            &self.selection,
            glyphs,
            text,
            self.settings.theme.theme(),
        );
    }

    /// A click at `at` (window pixels). On a name: selects it (with `additive`, toggles it in the
    /// selection instead). On nothing: clears the selection (unless `additive`).
    pub fn click(&mut self, at: Vec2, additive: bool) {
        let hit = self
            .pickables
            .iter()
            .find(|pickable| pickable.plate.contains(at))
            .map(|pickable| pickable.selection.clone());
        self.set_pinned(Vec::new());
        match (hit, additive) {
            (Some(selection), true) => self.selection.toggle(selection),
            (Some(selection), false) => self.selection.replace(selection),
            (None, false) => self.selection.clear(),
            (None, true) => {}
        }
    }

    /// Selects everything named whose position is inside `area` (window pixels) in the last drawn
    /// frame; with `additive` it is added to the selection, otherwise it replaces it. Returns how
    /// many things are selected afterwards.
    pub fn select_in_area(&mut self, area: Rect, additive: bool) -> usize {
        let Some((view, draw)) = &self.frame else {
            return self.selection.len();
        };
        let mut found = Vec::new();
        for label in self.labels.of_tiles(draw) {
            let inside = label
                .anchor
                .and_then(|anchor| project(view, anchor))
                .is_some_and(|at| area.contains(at));
            if inside && label.kind != LabelKind::Boundary {
                found.push(Selection::of(label));
            }
        }
        self.set_pinned(Vec::new());
        if !additive {
            self.selection.clear();
        }
        for selection in found.into_iter().take(MAX_BOX_SELECTION) {
            self.selection.add(selection);
        }
        self.selection.len()
    }

    /// Makes `selection` the only selection.
    pub fn select(&mut self, selection: Selection) {
        self.selection.replace(selection);
    }

    fn set_pinned(&mut self, outlines: Vec<Vec<LonLat>>) {
        if !(outlines.is_empty() && self.pinned.is_empty()) {
            self.pinned = outlines;
            self.pinned_version += 1;
        }
    }

    /// Picks up the name index once the background thread has finished it.
    fn poll_names(&mut self) {
        if let NamesState::Reading(receiver) = &self.names {
            match receiver.try_recv() {
                Ok(index) => self.names = NamesState::Ready(index),
                Err(mpsc::TryRecvError::Disconnected) => self.names = NamesState::None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    /// Waits until the names are read (for screenshots, which cannot come back later).
    pub fn wait_for_names(&mut self) {
        if let NamesState::Reading(receiver) = &self.names {
            self.names = receiver.recv().map_or(NamesState::None, NamesState::Ready);
        }
    }

    /// The best matches for `query` and whether the names are still being read.
    pub fn search(&mut self, query: &str) -> (bool, Vec<Entry>) {
        self.poll_names();
        match &self.names {
            NamesState::Reading(_) => (true, Vec::new()),
            NamesState::None => (false, Vec::new()),
            NamesState::Ready(index) => {
                let cached = self.last_search.as_ref().filter(|last| last.query == query);
                let entries = cached.map_or_else(
                    || {
                        index
                            .search(query, MAX_RESULTS)
                            .into_iter()
                            .cloned()
                            .collect()
                    },
                    |last| last.entries.clone(),
                );
                self.last_search = Some(CachedSearch {
                    query: query.to_owned(),
                    entries: entries.clone(),
                });
                (false, entries)
            }
        }
    }

    /// Flies to `entry` and selects it.
    pub fn go_to(&mut self, entry: &Entry) {
        self.camera.look_at(
            entry.position.lat.to_radians(),
            entry.position.lon.to_radians(),
            fly_altitude_m(entry),
        );
        self.select(Selection {
            kind: entry.kind,
            names: entry.names.clone(),
        });
        let outlines = match &self.names {
            NamesState::Ready(index) => index.outlines_for(entry),
            _ => Vec::new(),
        };
        self.set_pinned(outlines);
    }

    /// Paints the search box (when open) into `text`.
    pub fn paint_search(
        &mut self,
        search: &SearchBox,
        viewport: Vec2,
        scale: f32,
        text: &mut TextBatch,
    ) {
        if !search.open {
            return;
        }
        let (indexing, entries) = self.search(&search.query);
        if let Some(glyphs) = &mut self.glyphs {
            let matches = Matches {
                indexing,
                entries: &entries,
            };
            paint_search_box(
                search,
                &matches,
                glyphs,
                text,
                viewport,
                scale,
                self.settings.theme.theme(),
            );
        }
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
        self.set_pinned(Vec::new());
        if let Some(selection) = found {
            self.selection.replace(selection);
        } else {
            self.selection.clear();
        }
        selected
    }

    /// The outline of the selection among the tiles in `draw`, if it changed since the last call.
    pub fn refresh_highlight(&mut self, draw: &[TileId]) -> HighlightUpdate {
        let state = (self.selection.clone(), draw.to_vec(), self.pinned_version);
        if self.highlighted.as_ref() == Some(&state) {
            return HighlightUpdate::Unchanged;
        }
        let chunk = if self.selection.is_empty() && self.pinned.is_empty() {
            None
        } else {
            let labels: Vec<&Label> = self.labels.of_tiles(draw).collect();
            let mut outlines = self.selection.outlines(&labels);
            outlines.extend(self.pinned.iter().cloned());
            highlight_chunk(&outlines)
        };
        self.highlighted = Some(state);
        chunk.map_or(HighlightUpdate::Clear, |chunk| {
            HighlightUpdate::Show(Box::new(chunk))
        })
    }
}
