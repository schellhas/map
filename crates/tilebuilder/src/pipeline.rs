//! The two ways to turn an OSM extract into an archive.
//!
//! In memory: read everything, build the whole pyramid, write. Fast for regional extracts.
//! On disk: stream the extract through a node store into spooled shards and build one shard
//! at a time. Memory stays bounded; see `mapdata::stream` and `maptiles::sharded`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use mapdata::reader::read_pbf;
use mapdata::stream::{Cursor, StreamHost, StreamOptions, StreamUnit, stream_pbf_units};
use mapdata::{Bbox, Feature};
use mapland::LandReader;
use maptiles::{BuildStats, ShardOptions, ShardedBuilder, SpoolState, TileBuilder};

use crate::cli::{BuildSettings, Mode};
use crate::manifest::{Manifest, file_stamp, fingerprint};
use crate::progress::{Progress, format_elapsed, peak_rss_bytes};
use crate::workdir::{MANIFEST_FILE, WorkDir, default_work_dir};

/// Inputs up to this size are built in memory by default (about 8 bytes of RAM per byte).
const IN_MEMORY_MAX_BYTES: u64 = 256 << 20;
/// Input bytes per way group of a disk build. A group needs a node file of roughly
/// 0.11 bytes per input byte (8 bytes for each of the ~5 billion needed planet nodes, in
/// total), so the planet (96 GB) is split into four groups of about 10 GB each.
const BYTES_PER_PARTITION: u64 = 24 << 30;
/// Land pieces between two progress lines (the planet has about 875,000).
const LAND_REPORT_EVERY: usize = 100_000;
const GIB: f64 = (1u64 << 30) as f64;

/// The concrete strategy after resolving [`Mode::Auto`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    InMemory,
    OnDisk,
}

#[must_use]
pub fn choose_strategy(mode: Mode, input_bytes: u64) -> Strategy {
    match mode {
        Mode::InMemory => Strategy::InMemory,
        Mode::Auto if input_bytes <= IN_MEMORY_MAX_BYTES => Strategy::InMemory,
        Mode::Auto | Mode::OnDisk => Strategy::OnDisk,
    }
}

#[must_use]
pub fn choose_partitions(input_bytes: u64) -> usize {
    input_bytes.div_ceil(BYTES_PER_PARTITION).max(1) as usize
}

fn keeps(bbox: Option<Bbox>, feature: &Feature) -> bool {
    bbox.is_none_or(|bbox| feature.bbox().is_some_and(|b| bbox.contains(b.center())))
}

/// Streams the land pieces of `zip` (those inside `bbox`) into `add`.
fn add_land(
    zip: &Path,
    bbox: Option<Bbox>,
    progress: &Progress,
    mut add: impl FnMut(Feature) -> Result<()>,
) -> Result<()> {
    progress.say(&format!("adding land polygons from {}", zip.display()));
    let mut count = 0usize;
    for feature in LandReader::open(zip).with_context(|| format!("opening {}", zip.display()))? {
        let feature = feature.with_context(|| format!("reading {}", zip.display()))?;
        if keeps(bbox, &feature) {
            add(feature)?;
            count += 1;
            if count.is_multiple_of(LAND_REPORT_EVERY) {
                progress.say(&format!("land: {count} pieces so far"));
            }
        }
    }
    progress.say(&format!("added {count} land pieces"));
    Ok(())
}

/// Builds `output` from `input`, printing progress.
///
/// # Errors
/// Unreadable input, unusable work directory, or a failed write.
pub fn build(
    input: &Path,
    output: &Path,
    bbox: Option<Bbox>,
    settings: &BuildSettings,
    progress: &Progress,
) -> Result<BuildStats> {
    let input_bytes = std::fs::metadata(input)
        .with_context(|| format!("cannot read {}", input.display()))?
        .len();
    let strategy = choose_strategy(settings.mode, input_bytes);
    progress.say(&format!(
        "building {} ({:.2} GB) with the {} builder",
        input.display(),
        input_bytes as f64 / 1e9,
        if strategy == Strategy::InMemory {
            "in-memory"
        } else {
            "disk-based"
        }
    ));
    let stats = match strategy {
        Strategy::InMemory => build_in_memory(input, output, bbox, settings, progress)?,
        Strategy::OnDisk => build_on_disk(input, output, bbox, input_bytes, settings, progress)?,
    };
    let peak = peak_rss_bytes().map_or_else(String::new, |b| {
        format!(", peak memory {:.2} GB", b as f64 / GIB)
    });
    progress.say(&format!(
        "wrote {}: {} tiles, {} stored features, {:.1} MB in {}{peak}",
        output.display(),
        stats.tiles,
        stats.features_stored,
        stats.bytes as f64 / 1e6,
        format_elapsed(progress.elapsed())
    ));
    Ok(stats)
}

fn build_in_memory(
    input: &Path,
    output: &Path,
    bbox: Option<Bbox>,
    settings: &BuildSettings,
    progress: &Progress,
) -> Result<BuildStats> {
    let dataset = read_pbf(input).with_context(|| format!("reading {}", input.display()))?;
    progress.say(&format!(
        "read {} features ({} skipped)",
        dataset.features.len(),
        dataset.skipped_ways
    ));
    let mut builder = TileBuilder::new();
    dataset
        .features
        .into_iter()
        .filter(|f| keeps(bbox, f))
        .for_each(|f| builder.add(f));
    if let Some(zip) = &settings.land {
        add_land(zip, bbox, progress, |f| {
            builder.add(f);
            Ok(())
        })?;
    }
    builder
        .write(output)
        .with_context(|| format!("writing {}", output.display()))
}

/// The build stopped on purpose after a checkpoint (see `BuildSettings::stop_after_units`).
#[derive(Debug)]
pub struct Interrupted;

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("build interrupted after a checkpoint")
    }
}

impl std::error::Error for Interrupted {}

const BLOCK_INDEX_FILE: &str = "blocks.index";
const LAND_UNIT: &str = "land";

/// The manifest and the rules for saving it: one save per finished unit.
struct Checkpoints<'a> {
    path: PathBuf,
    manifest: Manifest,
    saved: usize,
    stop_after: Option<usize>,
    progress: &'a Progress,
}

impl Checkpoints<'_> {
    /// Persists the manifest; fails with [`Interrupted`] once `stop_after` saves happened.
    fn save(&mut self) -> Result<()> {
        self.manifest.save(&self.path)?;
        self.saved += 1;
        if self.stop_after == Some(self.saved) {
            return Err(Interrupted.into());
        }
        Ok(())
    }

    fn is_done(&self, unit: &str) -> bool {
        self.manifest.units_done.contains(unit)
    }

    /// Where an earlier run stopped inside `unit`.
    fn cursor(&self, unit: &str) -> Cursor {
        self.manifest.cursors.get(unit).copied().unwrap_or_default()
    }

    /// Records where `unit` stands, with the spool state that contains the features before it.
    fn progress(
        &mut self,
        unit: &str,
        cursor: Cursor,
        total: usize,
        spool: SpoolState,
    ) -> Result<()> {
        self.manifest.spool = spool;
        self.manifest.cursors.insert(unit.to_owned(), cursor);
        let percent = if total == 0 {
            100.0
        } else {
            cursor.done as f64 * 100.0 / total as f64
        };
        self.progress.say(&format!(
            "checkpoint saved: {unit}, {} phase, {percent:.1} % ({} of {total})",
            cursor.phase.name(),
            cursor.done
        ));
        self.save()
    }

    /// Records `unit` as finished, with the spool state that contains all its features.
    fn complete(&mut self, unit: &str, spool: SpoolState, total: usize) -> Result<()> {
        self.manifest.spool = spool;
        self.manifest.cursors.remove(unit);
        self.manifest.units_done.insert(unit.to_owned());
        let done = self.manifest.units_done.len();
        self.progress.say(&format!(
            "unit {done}/{total} done ({unit}), checkpoint saved"
        ));
        self.save()
    }
}

/// Feeds the streamed features into the builder and checkpoints after each unit.
struct SpoolHost<'a, 'p> {
    builder: &'a mut ShardedBuilder,
    checkpoints: &'a mut Checkpoints<'p>,
    bbox: Option<Bbox>,
    total_units: usize,
}

impl StreamHost<anyhow::Error> for SpoolHost<'_, '_> {
    fn accept(&mut self, feature: Feature) -> Result<()> {
        if keeps(self.bbox, &feature) {
            self.builder.add(feature)?;
        }
        Ok(())
    }

    fn is_done(&self, unit: StreamUnit) -> bool {
        self.checkpoints.is_done(&unit.name())
    }

    fn cursor(&self, unit: StreamUnit) -> Cursor {
        self.checkpoints.cursor(&unit.name())
    }

    fn checkpoint(&mut self, unit: StreamUnit, cursor: Cursor, total: usize) -> Result<()> {
        let spool = self.builder.checkpoint()?;
        self.checkpoints
            .progress(&unit.name(), cursor, total, spool)
    }

    fn unit_done(&mut self, unit: StreamUnit) -> Result<()> {
        let spool = self.builder.checkpoint()?;
        self.checkpoints
            .complete(&unit.name(), spool, self.total_units)
    }
}

fn build_on_disk(
    input: &Path,
    output: &Path,
    bbox: Option<Bbox>,
    input_bytes: u64,
    settings: &BuildSettings,
    progress: &Progress,
) -> Result<BuildStats> {
    let work_path = settings
        .work_dir
        .clone()
        .unwrap_or_else(|| default_work_dir(output));
    let work = WorkDir::open(&work_path, settings.resume)?;
    let result = run_on_disk(input, output, bbox, input_bytes, settings, progress, &work);
    match &result {
        Ok(_) => work.remove()?,
        Err(_) if work.has_manifest() => progress.say(&format!(
            "stopped; the work directory {} is kept, --resume continues from the last checkpoint",
            work.path().display()
        )),
        Err(_) => {}
    }
    result
}

/// Loads the manifest of an unfinished build (checking that it is ours), or starts a new one.
/// Also tells whether this is a resume.
fn open_checkpoints<'a>(
    work: &WorkDir,
    expected: String,
    settings: &BuildSettings,
    progress: &'a Progress,
) -> Result<(Checkpoints<'a>, bool)> {
    let path = work.file(MANIFEST_FILE);
    let resumed = work.has_manifest();
    let manifest = if resumed {
        let manifest = Manifest::load(&path)?;
        manifest.check_fingerprint(&expected)?;
        progress.say(&format!(
            "resuming: {} unit(s) finished earlier{}",
            manifest.units_done.len(),
            if manifest.tiles.is_some() {
                ", tile phase started"
            } else {
                ""
            }
        ));
        manifest
    } else {
        let manifest = Manifest::new(expected);
        manifest.save(&path)?;
        manifest
    };
    let checkpoints = Checkpoints {
        manifest,
        path,
        saved: 0,
        stop_after: settings.stop_after_units,
        progress,
    };
    Ok((checkpoints, resumed))
}

fn run_on_disk(
    input: &Path,
    output: &Path,
    bbox: Option<Bbox>,
    input_bytes: u64,
    settings: &BuildSettings,
    progress: &Progress,
    work: &WorkDir,
) -> Result<BuildStats> {
    let threads = settings.threads();
    let partitions = settings
        .partitions
        .unwrap_or_else(|| choose_partitions(input_bytes));
    let land_stamp = settings.land.as_deref().map(file_stamp).transpose()?;
    let expected = fingerprint(
        &file_stamp(input)?,
        land_stamp.as_deref(),
        settings.shard_level,
        partitions,
        bbox,
    );
    progress.say(&format!(
        "work directory {}, {threads} threads, {partitions} way group(s), shard level {}",
        work.path().display(),
        settings.shard_level
    ));

    let (mut checkpoints, resumed) = open_checkpoints(work, expected, settings, progress)?;
    let log = |message: &str| progress.say(message);
    let options = ShardOptions {
        shard_level: settings.shard_level,
        threads,
        memory_bytes: (settings.memory_gb * GIB) as usize,
    };
    let spool = checkpoints.manifest.spool.clone();
    let mut builder = match (resumed, checkpoints.manifest.tiles) {
        (false, _) => ShardedBuilder::new(work.path(), options),
        (true, None) => ShardedBuilder::resume_spooling(work.path(), options, spool)?,
        (true, Some(_)) => ShardedBuilder::resume_tiling(work.path(), options, spool),
    };

    let total_units = partitions + 1 + usize::from(settings.land.is_some());
    let stream_options = StreamOptions {
        work_dir: work.path(),
        workers: threads,
        partitions,
        block_index_file: Some(&work.file(BLOCK_INDEX_FILE)),
        tuning: settings.tuning,
        log: &log,
    };
    let read = stream_pbf_units(
        input,
        &stream_options,
        &mut SpoolHost {
            builder: &mut builder,
            checkpoints: &mut checkpoints,
            bbox,
            total_units,
        },
    )
    .with_context(|| format!("reading {}", input.display()))?;
    progress.say(&format!(
        "read {} features ({} skipped) in this run",
        read.features, read.skipped
    ));

    if let Some(zip) = &settings.land {
        if checkpoints.is_done(LAND_UNIT) {
            progress.say("land: done earlier, skipped");
        } else {
            add_land(zip, bbox, progress, |f| {
                builder.add(f)?;
                Ok(())
            })?;
            let spool = builder.checkpoint()?;
            checkpoints.complete(LAND_UNIT, spool, total_units)?;
        }
    }

    progress.say("building tiles");
    let tiles = checkpoints.manifest.tiles;
    let stats = builder
        .write_checkpointed(
            output,
            tiles,
            &mut |state| {
                checkpoints.manifest.tiles = Some(state);
                checkpoints.save()
            },
            &log,
        )
        .with_context(|| format!("writing {}", output.display()))?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_mode_switches_to_disk_for_large_inputs() {
        assert_eq!(choose_strategy(Mode::Auto, 20 << 20), Strategy::InMemory);
        assert_eq!(choose_strategy(Mode::Auto, 5 << 30), Strategy::OnDisk);
        assert_eq!(choose_strategy(Mode::OnDisk, 1), Strategy::OnDisk);
        assert_eq!(
            choose_strategy(Mode::InMemory, 100 << 30),
            Strategy::InMemory
        );
    }

    #[test]
    fn partitions_grow_with_the_input() {
        assert_eq!(choose_partitions(0), 1);
        assert_eq!(choose_partitions(20 << 20), 1);
        assert_eq!(choose_partitions(5 << 30), 1);
        assert_eq!(choose_partitions(96_000_000_000), 4);
    }

    #[test]
    fn bbox_filter_uses_the_feature_centre() {
        use mapdata::{Geometry, Kind, LonLat};
        let feature = Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(vec![
                LonLat { lon: 0.0, lat: 0.0 },
                LonLat { lon: 2.0, lat: 2.0 },
            ]),
            names: None,
        };
        let around = |a: f64, b: f64| Bbox {
            min_lon: a,
            min_lat: a,
            max_lon: b,
            max_lat: b,
        };
        assert!(keeps(None, &feature));
        assert!(keeps(Some(around(0.5, 1.5)), &feature));
        assert!(!keeps(Some(around(1.5, 3.0)), &feature));
    }
}
