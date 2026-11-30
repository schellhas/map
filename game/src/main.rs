mod app;
mod cli;
mod hud_state;
mod input;
mod labels;
mod png;
mod renderer;
mod scene;
mod screenshot;
mod search;
mod settings;
mod text;
mod theme;
mod tiles;
mod ui;
mod uniforms;

use std::path::PathBuf;

use anyhow::Context;

/// Map data shown when no path is given on the command line.
const DEFAULT_DATA: &str = "data/kanto.mtiles";

fn main() -> anyhow::Result<()> {
    let mut options = cli::Options::parse(std::env::args().skip(1)).with_context(|| cli::USAGE)?;
    options.data = options
        .data
        .take()
        .or_else(|| Some(PathBuf::from(DEFAULT_DATA)).filter(|p| p.exists()));
    match &options.screenshot {
        Some(shot) => screenshot::run(&options, shot),
        None => app::run(&options),
    }
}
