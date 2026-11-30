use anyhow::{Context, Result};
use mapdata::reader::read_pbf;
use tilebuilder::cli::{self, Command};
use tilebuilder::{pipeline, progress::Progress, stats};

fn main() -> Result<()> {
    match cli::parse(std::env::args().skip(1))? {
        Command::Stats { input } => {
            let dataset =
                read_pbf(&input).with_context(|| format!("reading {}", input.display()))?;
            println!(
                "read {} features ({} skipped)",
                dataset.features.len(),
                dataset.skipped_ways
            );
            stats::print(&dataset.features);
            Ok(())
        }
        Command::Build {
            input,
            output,
            bbox,
            settings,
        } => pipeline::build(&input, &output, bbox, &settings, &Progress::start()).map(drop),
    }
}
