//! Development tool: cuts a piece out of an OpenStreetMap extract and writes it as a Light map
//! file. The game never reads OSM; it loads the small file this tool makes.
//! See `docs/OSM_IMPORT.md` in the repository root.
//!
//! usage: light-import <extract.osm.pbf> <out.map>

mod buildings;
mod clip;
mod context;
mod extract;
mod geometry;
mod project;
mod roads;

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

fn run(input: &Path, _output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let data = extract::read(input, &AREA)?;
    eprintln!("{} nodes, {} ways, {} relations, {} stations", data.nodes.len(), data.ways.len(), data.relations.len(), data.stations.len());
    Ok(())
}
