use light::backend::{png, window};
use light::settings::{self, FontChoice, Settings};
use light::draw::draw_world;
use light::creator::{self, store::MapStore};
use light::game::Key;
use light::geom::Point;
use light::shell::Shell;
use light::view::View;
use light::{generate, World};
use std::path::Path;
use std::process::ExitCode;

const DEFAULT_SEED: u64 = 42;
const SCREENSHOT_WIDTH_PX: u32 = 1600;
const SCREENSHOT_HEIGHT_PX: u32 = 1200;

const USAGE: &str = "usage: light [seed]                       play
       light [seed] --screenshot <file.png> [x y scale]
                                           paint the map (or a spot of it) into a PNG, no window
       light --screenshot-tokyo <file.png> [x y scale]
                                           paint the map of Tokyo (or a spot of it) into a PNG, no window
       light [seed] --screenshot-manual <file.png> [mono]
                                           paint the manual map creator (graph view) into a PNG
       light [seed] --screenshot-editor <file.png> [buildings] [mono]
                                           paint the automatic map creator (second step with `buildings`) into a PNG
       light [seed] --screenshot-auto <file.png> [streets] [dense] [rich]
                                           paint an automatically made map (streets only, dense, rich) into a PNG
       light --screenshot-menu <file.png> [mono]
                                           paint the main menu (or with `settings`: the settings) into a PNG
       light --screenshot-settings <file.png> [mono] [limited] [open]
                                           paint the settings into a PNG (second font, limit on, list open)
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
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => play(seed),
        ["--summary"] => {
            print_summary(&generate(seed));
            Ok(())
        }
        ["--screenshot-tokyo", file, ref spot @ ..] => match (parse_spot(spot), creator_free_tokyo()) {
            (Some(spot), Ok(world)) => screenshot(&world, Path::new(file), spot),
            (None, _) => {
                eprintln!("{USAGE}");
                return ExitCode::FAILURE;
            }
            (_, Err(error)) => Err(error),
        },
        ["--screenshot-manual", file, ref options @ ..] => manual_screenshot(seed, Path::new(file), options),
        ["--screenshot-editor", file, ref options @ ..] => editor_screenshot(seed, Path::new(file), options),
        ["--screenshot-auto", file, ref options @ ..] => auto_screenshot(seed, Path::new(file), options),
        ["--screenshot-menu", file, ref options @ ..] => menu_screenshot(seed, Path::new(file), options, false),
        ["--screenshot-settings", file, ref options @ ..] => menu_screenshot(seed, Path::new(file), options, true),
        ["--screenshot", file, ref spot @ ..] => match parse_spot(spot) {
            Some(spot) => screenshot(&generate(seed), Path::new(file), spot),
            None => {
                eprintln!("{USAGE}");
                return ExitCode::FAILURE;
            }
        },
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Opens the window with the settings of the player (from the settings file, if there is one).
fn play(seed: u64) -> Result<(), Box<dyn std::error::Error>> {
    let file = settings::default_path();
    let settings = file.as_deref().map(settings::load).unwrap_or_default();
    let (width, height) = settings.resolution;
    let store = MapStore::new(MapStore::default_folder().unwrap_or_else(|| std::path::PathBuf::from("maps")));
    window::run(Shell::new(seed, settings, store, width as f32, height as f32), file)
}

/// Paints a map made by the map creator's automatic mode, with the default settings; `streets`
/// leaves the buildings out, `dense` and `rich` push density and wealth up.
fn auto_screenshot(seed: u64, file: &Path, options: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let network = creator::network::generate(&creator::network::NetworkParams {
        width_m: 2000.0,
        height_m: 1500.0,
        nodes_per_km2: 110.0,
        degree_mix: creator::mix::Mix::new(&[5, 20, 40, 25, 8, 2]),
        right_angle_percent: 40,
        seed,
    });
    let mut fill = creator::fill::FillParams::default();
    if options.contains(&"dense") {
        fill.density = 90;
    }
    if options.contains(&"rich") {
        fill.wealth = 95;
    }
    let world = creator::fill::build_world(&network, (!options.contains(&"streets")).then_some(&fill), seed);
    screenshot(&world, file, None)
}

/// Paints the unified map creator as the player sees it: Map Creator is the fourth entry of the main
/// menu and opens the editor directly.
fn manual_screenshot(seed: u64, file: &Path, options: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let font = if options.contains(&"mono") { FontChoice::Mono } else { FontChoice::Pixel };
    let (width, height) = (SCREENSHOT_WIDTH_PX as f32, SCREENSHOT_HEIGHT_PX as f32);
    let store = MapStore::new(std::env::temp_dir().join("oberbefehlshaber-screenshots"));
    let mut shell = Shell::new(seed, Settings { font, ..Settings::default() }, store, width, height);
    (0..3).for_each(|_| shell.key(Key::Down));
    shell.key(Key::Enter);
    png::save(&shell.draw(), SCREENSHOT_WIDTH_PX, SCREENSHOT_HEIGHT_PX, font, file)
}

/// Paints the automatic map creator as the player sees it, by pressing the keys that lead there.
fn editor_screenshot(seed: u64, file: &Path, options: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let font = if options.contains(&"mono") { FontChoice::Mono } else { FontChoice::Pixel };
    let (width, height) = (SCREENSHOT_WIDTH_PX as f32, SCREENSHOT_HEIGHT_PX as f32);
    let store = MapStore::new(std::env::temp_dir().join("oberbefehlshaber-screenshots"));
    let mut shell = Shell::new(seed, Settings { font, ..Settings::default() }, store, width, height);
    let press = |shell: &mut Shell, key: Key, times: usize| (0..times).for_each(|_| shell.key(key));
    // Main menu: Map Creator is the fourth entry; there: Auto is the second.
    press(&mut shell, Key::Down, 3);
    press(&mut shell, Key::Enter, 1);
    press(&mut shell, Key::Down, 1);
    press(&mut shell, Key::Enter, 1);
    if options.contains(&"buildings") {
        // Down to the button "Buildings >" (the lines that only show something are skipped), then Enter.
        press(&mut shell, Key::Down, 10);
        press(&mut shell, Key::Enter, 1);
    }
    png::save(&shell.draw(), SCREENSHOT_WIDTH_PX, SCREENSHOT_HEIGHT_PX, font, file)
}

/// Paints the main menu, or the settings, into a PNG file without opening a window. `options` can
/// hold `mono` (the second font) and, for the settings, `limited` (the frame rate limit switched
/// on) and `open` (the list of resolutions open).
fn menu_screenshot(seed: u64, file: &Path, options: &[&str], settings_screen: bool) -> Result<(), Box<dyn std::error::Error>> {
    let font = if options.contains(&"mono") { FontChoice::Mono } else { FontChoice::Pixel };
    let (width, height) = (SCREENSHOT_WIDTH_PX as f32, SCREENSHOT_HEIGHT_PX as f32);
    let mut shell = Shell::new(seed, Settings { font, ..Settings::default() }, MapStore::new(std::env::temp_dir().join("oberbefehlshaber-screenshots")), width, height);
    let press = |shell: &mut Shell, key: Key, times: usize| (0..times).for_each(|_| shell.key(key));
    if settings_screen {
        // Four steps down from Singleplayer is Settings.
        press(&mut shell, Key::Down, 4);
        press(&mut shell, Key::Enter, 1);
        // Rows that are dimmed are skipped by the arrow keys, so these steps go by what is enabled.
        let limited = options.contains(&"limited");
        if limited {
            // Font, Fullscreen, Resolution, (the slider is dimmed), Unlimited FPS.
            press(&mut shell, Key::Down, 3);
            press(&mut shell, Key::Enter, 1);
            press(&mut shell, Key::Up, if options.contains(&"open") { 2 } else { 0 });
        }
        if options.contains(&"open") {
            press(&mut shell, Key::Down, if limited { 0 } else { 2 });
            press(&mut shell, Key::Enter, 1);
        }
    }
    png::save(&shell.draw(), SCREENSHOT_WIDTH_PX, SCREENSHOT_HEIGHT_PX, font, file)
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
    png::save(&draw_world(world, &view), SCREENSHOT_WIDTH_PX, SCREENSHOT_HEIGHT_PX, FontChoice::Pixel, file)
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

/// The map of Tokyo that comes with the program, with the error as a boxed error.
fn creator_free_tokyo() -> Result<World, Box<dyn std::error::Error>> {
    Ok(light::examples::tokyo()?)
}
