use light::backend::{png, window};
use light::draw::draw_world;
use light::game::Game;
use light::view::View;
use light::{generate, World};
use std::path::Path;
use std::process::ExitCode;

const SEED: u64 = 42;
const SCREENSHOT_WIDTH_PX: u32 = 1600;
const SCREENSHOT_HEIGHT_PX: u32 = 1200;

const WINDOW_SIZE: (f32, f32) = (1280.0, 800.0);

const USAGE: &str = "usage: light                      play
       light --screenshot <file.png>  paint the whole map into a PNG, no window
       light --summary                count the objects of the world";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let world = generate(SEED);
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {
            if let Err(error) = window::run(Game::new(world, WINDOW_SIZE.0, WINDOW_SIZE.1)) {
                eprintln!("error: {error}");
                return ExitCode::FAILURE;
            }
        }
        ["--summary"] => print_summary(&world),
        ["--screenshot", file] => {
            if let Err(error) = screenshot(&world, Path::new(file)) {
                eprintln!("error: {error}");
                return ExitCode::FAILURE;
            }
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// Paints the whole map into a PNG file, without opening a window.
fn screenshot(world: &World, file: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let view = View::fit(world.bounds, SCREENSHOT_WIDTH_PX as f32, SCREENSHOT_HEIGHT_PX as f32);
    png::save(&draw_world(world, &view), SCREENSHOT_WIDTH_PX, SCREENSHOT_HEIGHT_PX, file)
}

fn print_summary(world: &World) {
    println!("Light world (seed {SEED})");
    println!("  cities     {}", world.cities.len());
    println!("  districts  {}", world.districts.len());
    println!("  wards      {}", world.wards.len());
    println!("  buildings  {}", world.buildings.len());
    println!("  roads      {}", world.roads.len());
    println!("  rivers     {}", world.rivers.len());
    println!("  rails      {} ({} stations)", world.rails.len(), world.stations.len());
    println!("  greens     {}", world.greens.len());
}
