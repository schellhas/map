//! Command-line parsing.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use mapdata::Bbox;
use mapdata::stream::Tuning;
use maptiles::MAX_LEVEL;

pub const USAGE: &str = "usage:
  tilebuilder stats <input.osm.pbf>
  tilebuilder build <input.osm.pbf> <output.mtiles> [options]

build options:
  --bbox MIN_LON,MIN_LAT,MAX_LON,MAX_LAT  keep only features whose centre lies inside
  --land FILE.zip    add the sea/land layer from land-polygons-split-4326.zip
                     (osmdata.openstreetmap.de), read straight from the zip
  --in-memory | --on-disk   force the builder (default: in memory below 256 MiB of input)
  --work-dir DIR     scratch directory of the disk builder, must be empty or new
                     (default: <output>.work)
  --threads N        worker threads (default: all cores)
  --partitions N     way groups of the disk builder; more means less scratch disk, more passes
                     (default: one per 24 GiB of input)
  --shard-level L    tile level of the disk builder's work units, 1..=14 (default: 7)
  --resume           continue an unfinished disk build found in the work directory
  --checkpoint-minutes N  save progress inside long steps every N minutes (default: 15)
  --memory-gb G      memory the disk builder may use for building shards (default: 6)";

const DEFAULT_SHARD_LEVEL: u8 = 7;
const DEFAULT_MEMORY_GB: f64 = 6.0;

/// Which builder to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// In memory for small inputs, on disk otherwise.
    #[default]
    Auto,
    InMemory,
    OnDisk,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuildSettings {
    pub mode: Mode,
    pub work_dir: Option<PathBuf>,
    /// OSM land-polygon zip to add as the land layer.
    pub land: Option<PathBuf>,
    pub threads: Option<usize>,
    pub partitions: Option<usize>,
    pub shard_level: u8,
    pub memory_gb: f64,
    /// Continue an unfinished disk build found in the work directory.
    pub resume: bool,
    /// Chunk size and checkpoint interval of the long steps of a disk build.
    pub tuning: Tuning,
    /// Test hook: stop with [`crate::pipeline::Interrupted`] after this many checkpoints.
    pub stop_after_units: Option<usize>,
}

impl Default for BuildSettings {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            work_dir: None,
            land: None,
            threads: None,
            partitions: None,
            shard_level: DEFAULT_SHARD_LEVEL,
            memory_gb: DEFAULT_MEMORY_GB,
            resume: false,
            tuning: Tuning::default(),
            stop_after_units: None,
        }
    }
}

impl BuildSettings {
    /// The configured thread count, or one per available core.
    #[must_use]
    pub fn threads(&self) -> usize {
        self.threads
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
    }
}

#[derive(Debug, PartialEq)]
pub enum Command {
    /// Print per-layer statistics of an OSM extract.
    Stats { input: PathBuf },
    /// Build a tile archive; `bbox` keeps only features whose centre lies inside it.
    Build {
        input: PathBuf,
        output: PathBuf,
        bbox: Option<Bbox>,
        settings: BuildSettings,
    },
}

fn parse_bbox(text: &str) -> Result<Bbox> {
    let values: Vec<f64> = text
        .split(',')
        .map(|part| {
            part.trim()
                .parse::<f64>()
                .with_context(|| format!("bad number in --bbox: {part:?}"))
        })
        .collect::<Result<_>>()?;
    let [min_lon, min_lat, max_lon, max_lat] = values[..] else {
        bail!("--bbox needs four numbers: MIN_LON,MIN_LAT,MAX_LON,MAX_LAT");
    };
    if min_lon >= max_lon || min_lat >= max_lat {
        bail!("--bbox minimum must be smaller than maximum");
    }
    Ok(Bbox {
        min_lon,
        min_lat,
        max_lon,
        max_lat,
    })
}

fn parse_number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T> {
    value
        .parse()
        .map_err(|_| anyhow::anyhow!("{flag} needs a number, got {value:?}"))
}

fn parse_positive(flag: &str, value: &str) -> Result<usize> {
    match parse_number::<usize>(flag, value)? {
        0 => bail!("{flag} must be at least 1"),
        n => Ok(n),
    }
}

/// The options after `build <input> <output>`.
fn parse_build_options(
    mut args: impl Iterator<Item = String>,
) -> Result<(Option<Bbox>, BuildSettings)> {
    let mut bbox = None;
    let mut settings = BuildSettings::default();
    while let Some(flag) = args.next() {
        let mut value = || args.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--bbox" => bbox = Some(parse_bbox(&value()?)?),
            "--in-memory" => settings.mode = Mode::InMemory,
            "--on-disk" => settings.mode = Mode::OnDisk,
            "--work-dir" => settings.work_dir = Some(PathBuf::from(value()?)),
            "--resume" => settings.resume = true,
            "--checkpoint-minutes" => {
                let minutes = parse_positive(&flag, &value()?)?;
                settings.tuning.checkpoint_every = Duration::from_secs(60 * minutes as u64);
            }
            "--land" => settings.land = Some(PathBuf::from(value()?)),
            "--threads" => settings.threads = Some(parse_positive(&flag, &value()?)?),
            "--partitions" => settings.partitions = Some(parse_positive(&flag, &value()?)?),
            "--shard-level" => {
                let level = parse_number::<u8>(&flag, &value()?)?;
                if !(1..=MAX_LEVEL).contains(&level) {
                    bail!("--shard-level must be between 1 and {MAX_LEVEL}");
                }
                settings.shard_level = level;
            }
            "--memory-gb" => {
                let gb = parse_number::<f64>(&flag, &value()?)?;
                if !gb.is_finite() || gb <= 0.0 {
                    bail!("--memory-gb must be positive");
                }
                settings.memory_gb = gb;
            }
            other => bail!("unknown option {other:?}"),
        }
    }
    Ok((bbox, settings))
}

/// Parses the arguments after the program name.
///
/// # Errors
/// Unknown commands or options, missing or invalid values; the message explains which.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command> {
    let mut args = args.into_iter();
    match args.next().as_deref() {
        Some("stats") => {
            let input = args
                .next()
                .map(PathBuf::from)
                .context("stats needs an input file")?;
            Ok(Command::Stats { input })
        }
        Some("build") => {
            let input = args
                .next()
                .map(PathBuf::from)
                .context("build needs an input file")?;
            let output = args
                .next()
                .map(PathBuf::from)
                .context("build needs an output file")?;
            let (bbox, settings) = parse_build_options(args)?;
            Ok(Command::Build {
                input,
                output,
                bbox,
                settings,
            })
        }
        _ => bail!("{USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(line: &str) -> Result<Command> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn stats_and_build_are_parsed() {
        assert_eq!(
            parse_str("stats a.pbf").unwrap(),
            Command::Stats {
                input: "a.pbf".into()
            }
        );
        assert_eq!(
            parse_str("build a.pbf out.mtiles").unwrap(),
            Command::Build {
                input: "a.pbf".into(),
                output: "out.mtiles".into(),
                bbox: None,
                settings: BuildSettings::default()
            }
        );
    }

    #[test]
    fn bbox_is_parsed_and_validated() {
        let Command::Build { bbox, .. } =
            parse_str("build a.pbf o.mtiles --bbox 8,53,9,54").unwrap()
        else {
            panic!("expected build");
        };
        assert_eq!(
            bbox,
            Some(Bbox {
                min_lon: 8.0,
                min_lat: 53.0,
                max_lon: 9.0,
                max_lat: 54.0
            })
        );
        assert!(parse_str("build a.pbf o.mtiles --bbox 8,53,9").is_err());
        assert!(parse_str("build a.pbf o.mtiles --bbox 9,53,8,54").is_err());
        assert!(parse_str("build a.pbf o.mtiles --bbox a,b,c,d").is_err());
    }

    #[test]
    fn bad_commands_and_options_are_errors() {
        assert!(parse_str("").is_err());
        assert!(parse_str("frobnicate").is_err());
        assert!(parse_str("stats").is_err());
        assert!(parse_str("build a.pbf").is_err());
        assert!(parse_str("build a.pbf o.mtiles --wat").is_err());
    }

    fn settings_of(line: &str) -> Result<BuildSettings> {
        match parse_str(line)? {
            Command::Build { settings, .. } => Ok(settings),
            Command::Stats { .. } => unreachable!(),
        }
    }

    #[test]
    fn disk_builder_options_are_parsed() {
        let settings = settings_of(
            "build a.pbf o.mtiles --on-disk --work-dir /w --threads 8 --partitions 3 \
             --shard-level 6 --memory-gb 4.5",
        )
        .unwrap();
        assert_eq!(
            settings,
            BuildSettings {
                mode: Mode::OnDisk,
                work_dir: Some("/w".into()),
                land: None,
                threads: Some(8),
                partitions: Some(3),
                shard_level: 6,
                memory_gb: 4.5,
                resume: false,
                tuning: Tuning::default(),
                stop_after_units: None
            }
        );
        assert_eq!(
            settings_of("build a o --in-memory").unwrap().mode,
            Mode::InMemory
        );
        assert_eq!(settings_of("build a o").unwrap(), BuildSettings::default());
    }

    #[test]
    fn the_checkpoint_interval_is_set_in_minutes() {
        assert_eq!(
            settings_of("build a o").unwrap().tuning.checkpoint_every,
            Duration::from_mins(15)
        );
        assert_eq!(
            settings_of("build a o --checkpoint-minutes 5")
                .unwrap()
                .tuning
                .checkpoint_every,
            Duration::from_mins(5)
        );
        assert!(settings_of("build a o --checkpoint-minutes 0").is_err());
    }

    #[test]
    fn land_zip_is_an_optional_build_setting() {
        assert_eq!(
            settings_of("build a o --land land.zip").unwrap().land,
            Some(PathBuf::from("land.zip"))
        );
        assert_eq!(settings_of("build a o").unwrap().land, None);
    }

    #[test]
    fn invalid_disk_builder_options_are_rejected() {
        for bad in [
            "--threads 0",
            "--threads x",
            "--partitions 0",
            "--shard-level 0",
            "--shard-level 15",
            "--memory-gb 0",
            "--memory-gb nan",
            "--work-dir",
            "--land",
        ] {
            assert!(settings_of(&format!("build a o {bad}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn thread_count_defaults_to_the_available_cores() {
        let defaulted = BuildSettings::default().threads();
        assert!(defaulted >= 1);
        let explicit = BuildSettings {
            threads: Some(3),
            ..BuildSettings::default()
        };
        assert_eq!(explicit.threads(), 3);
    }
}
