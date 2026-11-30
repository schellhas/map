//! `--screenshot`: renders one frame without a window and writes it as a PNG.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use glam::Vec2;

use crate::cli::{Options, Screenshot};
use crate::hud_state;
use crate::png;
use crate::renderer::{Frame, Headless};
use crate::scene::Scene;
use crate::search::SearchBox;
use crate::text::batch::TextBatch;
use crate::ui::canvas::Canvas;
use crate::ui::hud;

/// Streaming is done when no tile has arrived for this long.
const QUIET_PERIOD: Duration = Duration::from_millis(600);
/// Give up waiting for tiles after this long.
const TIMEOUT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// The picture uses the interface scale of an ordinary display.
const UI_SCALE: f32 = 2.0;

/// Renders the scene of `options` to the file `shot` names.
///
/// # Errors
/// Fails without a GPU, if tiles cannot be streamed or the file cannot be written.
pub fn run(options: &Options, shot: &Screenshot) -> Result<()> {
    let mut scene = Scene::new(options)?;
    if let Some(query) = &options.find {
        scene.wait_for_names();
        let (_, entries) = scene.search(query);
        let Some(entry) = entries.first() else {
            bail!("nothing found for `{query}`");
        };
        scene.go_to(entry);
    }
    let mut renderer = Headless::new(shot.width, shot.height)?;
    let viewport = renderer.viewport();

    // Stream until the tiles of this view have all arrived.
    let started = Instant::now();
    let mut last_arrival = Instant::now();
    let tiles = loop {
        let view = scene.camera.view(viewport);
        let update = scene.stream(&view);
        if !update.uploads.is_empty() {
            last_arrival = Instant::now();
        }
        for (id, chunk) in &update.uploads {
            renderer.upload_tile(*id, chunk);
        }
        for id in &update.evictions {
            renderer.remove_tile(*id);
        }
        if last_arrival.elapsed() >= QUIET_PERIOD || started.elapsed() >= TIMEOUT {
            break update.draw;
        }
        std::thread::sleep(POLL_INTERVAL);
    };

    let view = scene.camera.view(viewport);
    if let Some(name) = &options.select {
        ensure!(
            scene.select_named(&tiles, name),
            "nothing called `{name}` in view"
        );
    }
    scene
        .refresh_highlight(&tiles)
        .apply(|chunk| renderer.set_highlight(chunk));
    let size = Vec2::new(shot.width as f32, shot.height as f32);
    let mut interface = Canvas::new(size);
    let mut names = TextBatch::new(size);
    scene.paint_names(&tiles, &view, UI_SCALE, &mut names);
    let mut search = SearchBox::default();
    if let Some(query) = &options.search {
        scene.wait_for_names();
        search.open();
        search.type_text(query);
    }
    scene.paint_search(&search, size, UI_SCALE, &mut names);
    let state = hud_state::of(&scene, &view, options.menu, None, UI_SCALE, None);
    hud::paint(&mut interface, &state, &scene.settings.theme.theme().ui);
    let pixels = renderer.render(&Frame {
        view: &view,
        settings: scene.settings,
        tiles: &tiles,
        text: &names,
        interface: &interface,
    })?;
    ensure!(!pixels.is_empty(), "the picture is empty");
    std::fs::write(
        &shot.path,
        png::encode_rgba(shot.width, shot.height, &pixels),
    )
    .with_context(|| format!("writing {}", shot.path.display()))?;
    println!("wrote {}", shot.path.display());
    Ok(())
}
