use light::backend::{png, window};
use light::draw::draw_world;
use light::game::Game;
use light::geom::Point;
use light::view::View;
use light::{generate, World};
use std::path::Path;
use std::process::ExitCode;

const DEFAULT_SEED: u64 = 42;
const SCREENSHOT_WIDTH_PX: u32 = 1600;
const SCREENSHOT_HEIGHT_PX: u32 = 1200;

const WINDOW_SIZE: (f32, f32) = (1280.0, 800.0);

const USAGE: &str = "usage: light [seed]                       play
       light [seed] --screenshot <file.png> [x y scale]
                                           paint the map (or a spot of it) into a PNG, no window
       light [seed] --summary              count the objects of the world

The seed (a number) decides how the world looks; the same seed gives the same world.";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let seed = match take_seed(&mut args) {
        Some(seed) => seed,
        None => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let world = generate(seed);
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {
            if let Err(error) = window::run(Game::new(world, WINDOW_SIZE.0, WINDOW_SIZE.1)) {
                eprintln!("error: {error}");
                return ExitCode::FAILURE;
            }
        }
        ["--summary"] => print_summary(&world),
        ["--screenshot", file, ref spot @ ..] => {
            let spot = match parse_spot(spot) {
                Some(spot) => spot,
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::FAILURE;
                }
            };
            if let Err(error) = screenshot(&world, Path::new(file), spot) {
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

/// A leading number is the seed; without one the default seed is used. `None` if it is no number.
fn take_seed(args: &mut Vec<String>) -> Option<u64> {
    match args.first().filter(|a| !a.starts_with("--")) {
        None => Some(DEFAULT_SEED),
        Some(first) => {
            let seed = first.parse().ok()?;
            args.remove(0);
            Some(seed)
        }
    }
}

/// A place on the map to look at: the world point in the middle and the pixels per metre.
type Spot = Option<(Point, f32)>;

/// `[]` is the whole map, `[x, y, scale]` a spot.
fn parse_spot(args: &[&str]) -> Option<Spot> {
    match args {
        [] => Some(None),
        [x, y, scale] => Some(Some((Point::new(x.parse().ok()?, y.parse().ok()?), scale.parse().ok()?))),
        _ => None,
    }
}

/// Paints the map into a PNG file, without opening a window.
fn screenshot(world: &World, file: &Path, spot: Spot) -> Result<(), Box<dyn std::error::Error>> {
    let mut view = View::fit(world.bounds, SCREENSHOT_WIDTH_PX as f32, SCREENSHOT_HEIGHT_PX as f32);
    if let Some((center, scale)) = spot {
        view.center = center;
        view.scale = scale;
    }
    png::save(&draw_world(world, &view), SCREENSHOT_WIDTH_PX, SCREENSHOT_HEIGHT_PX, file)
}

fn print_summary(world: &World) {
    println!("Light world");
    println!("  cities     {}", world.cities.len());
    println!("  districts  {}", world.districts.len());
    println!("  wards      {}", world.wards.len());
    println!("  buildings  {}", world.buildings.len());
    println!("  roads      {}", world.roads.len());
    println!("  rivers     {}", world.rivers.len());
    println!("  rails      {} ({} stations)", world.rails.len(), world.stations.len());
    println!("  greens     {}", world.greens.len());
}
