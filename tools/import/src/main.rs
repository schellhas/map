//! Development tool: cuts a piece out of an OpenStreetMap extract and writes it as a Light map
//! file. The game never reads OSM; it loads the small file this tool makes.
//! See `docs/OSM_IMPORT.md` in the repository root.
//!
//! usage: light-import <extract.osm.pbf> <out.map>

mod areas;
mod buildings;
mod clip;
mod context;
mod evidence;
mod extract;
mod fit;
mod geometry;
mod nature;
mod project;
mod roads;
mod transit;

use context::Context;
use light::world::{format, World};
use project::Area;
use std::path::Path;
use std::process::ExitCode;

/// Marunouchi and Nihonbashi: Tokyo Station, the moat of the palace and the main streets.
const AREA: Area = Area { center_lat: 35.6840, center_lon: 139.7700, width_m: 2000.0, height_m: 1500.0 };

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = &args[..] else {
        eprintln!("usage: light-import <extract.osm.pbf> <out.map>");
        return ExitCode::FAILURE;
    };
    match run(Path::new(input), Path::new(output)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(input: &Path, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let data = extract::read(input, &AREA)?;
    let (world, sources) = build(&data);
    eprintln!(
        "{} districts, {} wards, {} buildings, {} roads, {} junctions, {} rivers, {} lakes, {} rails, {} stations, {} greens",
        world.districts.len(),
        world.wards.len(),
        world.buildings.len(),
        world.roads.len(),
        world.junctions.len(),
        world.rivers.len(),
        world.lakes.len(),
        world.rails.len(),
        world.stations.len(),
        world.greens.len()
    );
    let total: usize = sources.values().sum::<usize>().max(1);
    let share = |s: buildings::Source| 100.0 * sources.get(&s).copied().unwrap_or(0) as f32 / total as f32;
    eprintln!(
        "use of the buildings came from: tags {:.0} %, points inside {:.0} %, land use {:.0} %, height (a guess) {:.0} %",
        share(buildings::Source::Tag),
        share(buildings::Source::Point),
        share(buildings::Source::LandUse),
        share(buildings::Source::Height)
    );
    std::fs::write(output, format::write(&world))?;
    Ok(())
}

/// The order matters: ids are issued one after another, so every list ends up sorted.
fn build(data: &extract::Extract) -> (World, std::collections::HashMap<buildings::Source, usize>) {
    let mut ctx = Context::new(data, &AREA);
    areas::add(&mut ctx);
    let sources = buildings::add(&mut ctx);
    roads::add(&mut ctx);
    nature::add_rivers(&mut ctx);
    nature::add_lakes(&mut ctx);
    transit::add_rails(&mut ctx);
    transit::add_stations(&mut ctx);
    nature::add_greens(&mut ctx);
    areas::classify_districts(&mut ctx.world);
    let report = fit::narrow_roads_around_buildings(&mut ctx.world);
    eprintln!("streets narrowed so that no building touches them: {} of {} (to the minimum width: {}), {:.0} m of width taken in all", report.narrowed, ctx.world.roads.len(), report.at_the_minimum, report.metres_taken);
    (ctx.world, sources)
}
