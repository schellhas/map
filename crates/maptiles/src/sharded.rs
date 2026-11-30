//! Building a planet-sized archive without holding the pyramid in memory.
//!
//! A tile of level `L` holds every feature with `min_level <= L`, anchored by the centre of
//! the feature's bbox. So a feature only ever touches tiles below one tile of the *shard
//! level* `S`, the one containing its centre, plus (if it is shown at coarse levels) tiles
//! above it. That makes the work separable:
//!
//! 1. Every feature is spooled to disk into the bucket of its shard tile; features with
//!    `min_level < S` are also spooled into the *coarse* bucket.
//! 2. The coarse bucket builds the tiles of levels `0..S` (few, small tiles).
//! 3. Each shard builds the tiles of levels `S..=MAX_LEVEL` below it, using the ordinary
//!    [`TileBuilder`], on a pool of threads that reserve memory in proportion to the size of
//!    their shard before they start.
//!
//! Tiles are appended to the archive as shards finish, in no particular order; the index is
//! sorted when the archive is finished, so the result is identical to the in-memory build.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread;

use mapdata::feature::{Bbox, Feature};

use crate::budget::MemoryBudget;
use crate::error::ArchiveError;
use crate::journal::{Journal, JournalEntry};
use crate::spool::{SpoolWriter, read_spool, remove_spool};
use crate::writer::{ArchiveWriter, BuildStats, EncodedTile};
use crate::{MAX_LEVEL, TileBuilder, TileId, lod};

/// Bucket of the features shown above the shard level (the level-0 root is never a shard).
const COARSE_BUCKET: TileId = TileId {
    level: 0,
    x: 0,
    y: 0,
};

/// Memory a shard needs while it is built, per byte of its spool file: decoded features
/// (about 16 bytes per vertex against about 2 spooled) plus the simplified copies per level.
const MEMORY_PER_SPOOL_BYTE: usize = 24;
/// Buffered vertices (about 30 bytes each with their features) before the spool flushes.
const SPOOL_FLUSH_VERTICES: usize = 24_000_000;

/// Where a feature has to be spooled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    /// The tile at the shard level containing the feature's bbox centre.
    pub shard: TileId,
    /// Whether the feature also appears in levels above the shard level.
    pub coarse: bool,
}

/// The shard level and the routing it implies.
#[derive(Clone, Copy, Debug)]
pub struct ShardPlan {
    level: u8,
}

impl ShardPlan {
    /// # Panics
    /// If `level` is 0 (the coarse bucket needs the root tile) or above [`MAX_LEVEL`].
    #[must_use]
    pub fn new(level: u8) -> Self {
        assert!(
            (1..=MAX_LEVEL).contains(&level),
            "shard level must be in 1..={MAX_LEVEL}"
        );
        Self { level }
    }

    #[must_use]
    pub fn level(self) -> u8 {
        self.level
    }

    /// `None` for features without geometry, which no tile stores either.
    #[must_use]
    pub fn route(self, feature: &Feature) -> Option<Route> {
        let center = feature.bbox()?.center();
        Some(Route {
            shard: TileId::at(self.level, center),
            coarse: lod::min_level(feature)? < self.level,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ShardOptions {
    /// Level whose tiles are the unit of work; about 1.4 degrees at level 7.
    pub shard_level: u8,
    /// Threads building shards.
    pub threads: usize,
    /// Memory the concurrently built shards may use together, in bytes (an estimate).
    pub memory_bytes: usize,
}

/// Durable state of the spooling phase: everything needed to continue adding features.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpoolState {
    /// Union of the bounds of all spooled features.
    pub bounds: Option<Bbox>,
    /// Bytes of every bucket file at the checkpoint.
    pub buckets: BTreeMap<TileId, u64>,
}

/// Durable state of the tile phase: lengths of its append-only files at a checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileState {
    /// Header and tile payloads in the archive.
    pub archive_len: u64,
    /// Entries of the journal of finished units.
    pub journal_len: u64,
}

/// Collects features on disk and writes the archive.
///
/// A build can be interrupted at any time and continued: [`checkpoint`](Self::checkpoint)
/// (spooling phase) and the callback of [`write_checkpointed`](Self::write_checkpointed)
/// (tile phase) report states that make the files they describe durable, and the `resume_*`
/// constructors cut the files back to such a state.
pub struct ShardedBuilder {
    plan: ShardPlan,
    options: ShardOptions,
    dir: PathBuf,
    spool: SpoolWriter,
    bounds: Option<Bbox>,
}

impl ShardedBuilder {
    /// `work_dir` must exist; the spool files live there and are removed as they are used.
    #[must_use]
    pub fn new(work_dir: &Path, options: ShardOptions) -> Self {
        Self {
            plan: ShardPlan::new(options.shard_level),
            options,
            dir: work_dir.to_path_buf(),
            spool: SpoolWriter::new(work_dir, SPOOL_FLUSH_VERTICES),
            bounds: None,
        }
    }

    /// Continues the spooling phase from a [`checkpoint`](Self::checkpoint): bucket files are
    /// cut back to the recorded lengths and unknown ones deleted.
    ///
    /// # Errors
    /// I/O failures, or a bucket file shorter than recorded.
    pub fn resume_spooling(
        work_dir: &Path,
        options: ShardOptions,
        state: SpoolState,
    ) -> Result<Self, ArchiveError> {
        Ok(Self {
            spool: SpoolWriter::resume(work_dir, SPOOL_FLUSH_VERTICES, state.buckets)?,
            bounds: state.bounds,
            ..Self::new(work_dir, options)
        })
    }

    /// Prepares the tile phase to continue from a state reported by
    /// [`write_checkpointed`](Self::write_checkpointed). The spool is complete and untouched
    /// here; shards that were finished already have their bucket files removed.
    #[must_use]
    pub fn resume_tiling(work_dir: &Path, options: ShardOptions, state: SpoolState) -> Self {
        Self {
            spool: SpoolWriter::with_sizes(work_dir, SPOOL_FLUSH_VERTICES, state.buckets),
            bounds: state.bounds,
            ..Self::new(work_dir, options)
        }
    }

    /// Queue `feature` for the tiles it belongs to. Features without geometry are ignored.
    ///
    /// # Errors
    /// I/O failures while spooling.
    pub fn add(&mut self, feature: Feature) -> Result<(), ArchiveError> {
        let (Some(route), Some(bbox)) = (self.plan.route(&feature), feature.bbox()) else {
            return Ok(());
        };
        self.bounds = Some(self.bounds.map_or(bbox, |known| known.union(&bbox)));
        if route.coarse {
            self.spool.push(COARSE_BUCKET, feature.clone())?;
        }
        self.spool.push(route.shard, feature)
    }

    /// Makes everything added so far durable and returns the state to resume from.
    ///
    /// # Errors
    /// I/O failures.
    pub fn checkpoint(&mut self) -> Result<SpoolState, ArchiveError> {
        Ok(SpoolState {
            bounds: self.bounds,
            buckets: self.spool.checkpoint()?.clone(),
        })
    }

    /// Build all tiles and write the archive to `path`. `log` receives progress lines.
    ///
    /// # Errors
    /// I/O failures, or a tile too large for the format.
    pub fn write(
        self,
        path: &Path,
        log: &(dyn Fn(&str) + Sync),
    ) -> Result<BuildStats, ArchiveError> {
        self.write_checkpointed(path, None, &mut |_| Ok(()), log)
    }

    /// Like [`write`](Self::write), but resumable. `resume_from` is the last state passed to
    /// `checkpoint` (`None` starts the archive from scratch). `checkpoint` is called with a
    /// new state after every finished unit (the coarse levels, then each shard) once its
    /// tiles are durable; an error from it stops the build with everything up to there kept.
    ///
    /// # Errors
    /// I/O failures, a tile too large for the format, or an error from `checkpoint`.
    pub fn write_checkpointed<E: From<ArchiveError>>(
        self,
        path: &Path,
        resume_from: Option<TileState>,
        checkpoint: &mut impl FnMut(TileState) -> Result<(), E>,
        log: &(dyn Fn(&str) + Sync),
    ) -> Result<BuildStats, E> {
        let Self {
            plan,
            options,
            dir,
            spool,
            bounds,
        } = self;
        let buckets = spool.finish()?;
        log(&format!(
            "spooled {:.3} GB into {} buckets",
            buckets.values().sum::<u64>() as f64 / 1e9,
            buckets.len()
        ));
        let journal_path = dir.join(JOURNAL_FILE);
        let (mut sink, done) = match resume_from {
            None => (TileSink::create(path, &journal_path)?, HashSet::new()),
            Some(state) => TileSink::resume(path, &journal_path, state)?,
        };
        for &unit in &done {
            remove_spool(&dir, unit).map_err(ArchiveError::from)?;
        }
        if !done.is_empty() {
            log(&format!(
                "{} units were finished earlier, skipped",
                done.len()
            ));
        }

        if buckets.contains_key(&COARSE_BUCKET) && !done.contains(&COARSE_BUCKET) {
            let tiles = build_coarse(&dir, plan)?;
            log(&format!("coarse levels: {} tiles", tiles.len()));
            checkpoint(sink.commit(COARSE_BUCKET, &tiles)?)?;
            remove_spool(&dir, COARSE_BUCKET).map_err(ArchiveError::from)?;
        }

        let mut shards: Vec<(TileId, u64)> = buckets
            .into_iter()
            .filter(|(bucket, _)| *bucket != COARSE_BUCKET && !done.contains(bucket))
            .collect();
        // Big shards first: they wait longest for memory and finish last otherwise.
        shards.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
        log(&format!("building {} shards", shards.len()));
        write_shards(&dir, plan, &options, &shards, &mut sink, checkpoint, log)?;

        Ok(sink.finish(bounds.unwrap_or(ZERO_BOUNDS))?)
    }
}

const JOURNAL_FILE: &str = "tiles.journal";

const ZERO_BOUNDS: Bbox = Bbox {
    min_lon: 0.0,
    min_lat: 0.0,
    max_lon: 0.0,
    max_lat: 0.0,
};

/// The archive and the journal of finished units, which are made durable together.
struct TileSink {
    writer: ArchiveWriter,
    journal: Journal,
}

impl TileSink {
    fn create(archive: &Path, journal: &Path) -> Result<Self, ArchiveError> {
        Ok(Self {
            writer: ArchiveWriter::create(archive)?,
            journal: Journal::create(journal)?,
        })
    }

    /// Cuts both files back to `state`; also returns the units the journal lists as done.
    fn resume(
        archive: &Path,
        journal: &Path,
        state: TileState,
    ) -> Result<(Self, HashSet<TileId>), ArchiveError> {
        let (journal, entries) = Journal::resume(journal, state.journal_len)?;
        let done = entries.iter().map(|entry| entry.unit).collect();
        let records = entries
            .into_iter()
            .flat_map(|entry| entry.records)
            .collect();
        let writer = ArchiveWriter::resume(archive, state.archive_len, records)?;
        Ok((Self { writer, journal }, done))
    }

    /// Appends the tiles of a finished `unit` and makes them durable. Payloads first, then
    /// the journal entry that vouches for them.
    fn commit(&mut self, unit: TileId, tiles: &[EncodedTile]) -> Result<TileState, ArchiveError> {
        let records = tiles
            .iter()
            .map(|tile| self.writer.push(tile))
            .collect::<Result<Vec<_>, _>>()?;
        self.writer.sync()?;
        self.journal.append(&JournalEntry { unit, records })?;
        self.journal.sync()?;
        Ok(TileState {
            archive_len: self.writer.data_len(),
            journal_len: self.journal.len(),
        })
    }

    fn finish(self, bounds: Bbox) -> Result<BuildStats, ArchiveError> {
        self.writer.finish(bounds)
    }
}

/// Tiles of the levels above the shard level.
fn build_coarse(dir: &Path, plan: ShardPlan) -> Result<Vec<EncodedTile>, ArchiveError> {
    let mut builder = TileBuilder::new();
    read_spool(dir, COARSE_BUCKET, |feature| {
        builder.add_levels(feature, 0..=plan.level - 1);
    })?;
    encode_all(builder)
}

/// Tiles of the shard level and below under `shard`. The bucket file stays until the shard
/// is checkpointed.
fn build_shard(
    dir: &Path,
    plan: ShardPlan,
    shard: TileId,
) -> Result<Vec<EncodedTile>, ArchiveError> {
    let mut builder = TileBuilder::new();
    read_spool(dir, shard, |feature| {
        builder.add_levels(feature, plan.level..=MAX_LEVEL);
    })?;
    encode_all(builder)
}

fn encode_all(builder: TileBuilder) -> Result<Vec<EncodedTile>, ArchiveError> {
    builder
        .into_tiles()
        .into_iter()
        .map(|(id, features)| EncodedTile::encode(id, &features))
        .collect()
}

/// Builds the shards on `options.threads` threads and commits their tiles as they finish.
fn write_shards<E: From<ArchiveError>>(
    dir: &Path,
    plan: ShardPlan,
    options: &ShardOptions,
    shards: &[(TileId, u64)],
    sink: &mut TileSink,
    checkpoint: &mut impl FnMut(TileState) -> Result<(), E>,
    log: &(dyn Fn(&str) + Sync),
) -> Result<(), E> {
    let budget = MemoryBudget::new(options.memory_bytes);
    let next = AtomicUsize::new(0);
    let threads = options.threads.max(1);
    let (tx, rx) = sync_channel::<(TileId, Result<Vec<EncodedTile>, ArchiveError>)>(threads);

    thread::scope(|scope| {
        for _ in 0..threads {
            let tx = tx.clone();
            let (budget, next) = (&budget, &next);
            scope.spawn(move || {
                while let Some(&(shard, bytes)) = shards.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let tiles = {
                        let _reservation =
                            budget.reserve((bytes as usize).saturating_mul(MEMORY_PER_SPOOL_BYTE));
                        build_shard(dir, plan, shard)
                    };
                    if tx.send((shard, tiles)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);

        // Owned by this closure, so an early error drops it and releases blocked workers.
        let rx = rx;
        let mut done = 0;
        for (shard, tiles) in &rx {
            checkpoint(sink.commit(shard, &tiles?)?)?;
            remove_spool(dir, shard).map_err(ArchiveError::from)?;
            done += 1;
            if done % 100 == 0 || done == shards.len() {
                log(&format!("shards {done}/{}: checkpoint saved", shards.len()));
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use mapdata::feature::{Geometry, Kind, LonLat, Polygon, RoadClass};

    use super::*;
    use crate::Archive;

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Points on the 1e-7 grid, like real OSM data: the spool stores exactly that grid.
    fn p(lon: f64, lat: f64) -> LonLat {
        let snap = |degrees: f64| (degrees * 1e7).round() / 1e7;
        LonLat {
            lon: snap(lon),
            lat: snap(lat),
        }
    }

    fn line(kind: Kind, points: &[(f64, f64)]) -> Feature {
        Feature {
            kind,
            geometry: Geometry::Line(points.iter().map(|&(lon, lat)| p(lon, lat)).collect()),
            names: None,
        }
    }

    fn square(kind: Kind, lon: f64, lat: f64, size: f64) -> Feature {
        let outer = vec![
            p(lon, lat),
            p(lon + size, lat),
            p(lon + size, lat + size),
            p(lon, lat + size),
        ];
        Feature {
            kind,
            geometry: Geometry::Area(Polygon::simple(outer)),
            names: None,
        }
    }

    fn road(class: RoadClass, lon: f64, lat: f64) -> Feature {
        let kind = Kind::Road {
            class,
            width_m: None,
        };
        line(
            kind,
            &[(lon, lat), (lon + 0.004, lat + 0.003), (lon + 0.009, lat)],
        )
    }

    /// Features of every kind and size, spread over several shards and hemispheres.
    fn sample() -> Vec<Feature> {
        let mut features = vec![
            square(Kind::Boundary { admin_level: 2 }, 5.0, 45.0, 12.0),
            square(Kind::Water, -110.0, 35.0, 20.0),
            square(Kind::Green, 8.0, 53.0, 0.4),
            square(Kind::Water, 8.7, 53.1, 0.002),
            square(Kind::Land, 100.0, -30.0, 15.0),
            line(Kind::Water, &[]),
        ];
        for i in 0..40 {
            let (lon, lat) = (-170.0 + f64::from(i) * 8.3, -60.0 + f64::from(i) * 3.1);
            features.push(road(RoadClass::Motorway, lon, lat));
            features.push(road(RoadClass::Primary, lon + 0.5, lat));
            features.push(road(RoadClass::Residential, lon, lat + 0.2));
            features.push(square(
                Kind::Building {
                    height_m: Some(9.0),
                },
                lon,
                lat,
                0.0003,
            ));
        }
        features
    }

    fn sorted_debug(mut features: Vec<Feature>) -> Vec<String> {
        features.sort_by_key(|f| format!("{f:?}"));
        features.iter().map(|f| format!("{f:?}")).collect()
    }

    #[test]
    fn routing_follows_the_shard_level_and_minimum_level() {
        let plan = ShardPlan::new(7);
        let motorway = road(RoadClass::Motorway, 8.0, 53.0);
        let building = square(Kind::Building { height_m: None }, 8.0, 53.0, 0.0003);
        let center = motorway.bbox().unwrap().center();
        assert_eq!(
            plan.route(&motorway),
            Some(Route {
                shard: TileId::at(7, center),
                coarse: true
            })
        );
        assert!(!plan.route(&building).unwrap().coarse);
        assert!(
            !ShardPlan::new(3).route(&motorway).unwrap().coarse,
            "min level 3 is not above 3"
        );
        assert_eq!(plan.route(&line(Kind::Water, &[])), None);
    }

    #[test]
    fn shard_tiles_are_ancestors_of_every_tile_a_feature_lands_in() {
        let plan = ShardPlan::new(4);
        for feature in sample() {
            let Some(route) = plan.route(&feature) else {
                continue;
            };
            let center = feature.bbox().unwrap().center();
            for level in 4..=MAX_LEVEL {
                let mut tile = TileId::at(level, center);
                while tile.level > 4 {
                    tile = tile.parent().unwrap();
                }
                assert_eq!(tile, route.shard);
            }
        }
    }

    #[test]
    #[should_panic(expected = "shard level")]
    fn shard_level_zero_is_rejected() {
        let _ = ShardPlan::new(0);
    }

    fn assert_same_archive(a: &Path, b: &Path) {
        let (a, b) = (Archive::open(a).unwrap(), Archive::open(b).unwrap());
        let mut ids: Vec<_> = a.tile_ids().collect();
        let mut other: Vec<_> = b.tile_ids().collect();
        ids.sort();
        other.sort();
        assert_eq!(ids, other, "tile sets differ");
        for id in ids {
            assert_eq!(a.entry(id), b.entry(id), "{id:?} index entry");
            assert_eq!(
                sorted_debug(a.read_tile(id).unwrap()),
                sorted_debug(b.read_tile(id).unwrap()),
                "{id:?} content"
            );
        }
        assert_eq!(a.bounds(), b.bounds());
    }

    #[test]
    fn sharded_build_equals_in_memory_build_for_several_shard_levels_and_threads() {
        let dir = scratch("sharded-equivalence");
        let expected_path = dir.join("expected.mtiles");
        let mut reference = TileBuilder::new();
        for feature in sample() {
            reference.add(feature);
        }
        let expected = reference.write(&expected_path).unwrap();

        for (level, threads, memory) in [
            (1, 1, usize::MAX),
            (4, 3, 1),
            (7, 4, 1 << 30),
            (14, 2, 1 << 20),
        ] {
            let work = dir.join(format!("work-{level}"));
            std::fs::create_dir_all(&work).unwrap();
            let mut builder = ShardedBuilder::new(
                &work,
                ShardOptions {
                    shard_level: level,
                    threads,
                    memory_bytes: memory,
                },
            );
            for feature in sample() {
                builder.add(feature).unwrap();
            }
            let out = dir.join(format!("out-{level}.mtiles"));
            let stats = builder.write(&out, &|_| {}).unwrap();
            assert_eq!(stats.tiles, expected.tiles, "level {level}");
            assert_eq!(
                stats.features_stored, expected.features_stored,
                "level {level}"
            );
            assert_same_archive(&expected_path, &out);
            assert_eq!(
                std::fs::read_dir(&work).unwrap().count(),
                1,
                "only the journal may be left over, no spool files"
            );
        }
    }

    #[test]
    fn an_empty_build_writes_a_valid_empty_archive() {
        let dir = scratch("sharded-empty");
        let mut builder = ShardedBuilder::new(
            &dir,
            ShardOptions {
                shard_level: 6,
                threads: 2,
                memory_bytes: 1 << 20,
            },
        );
        builder.add(line(Kind::Water, &[])).unwrap();
        let out = dir.join("empty.mtiles");
        assert_eq!(builder.write(&out, &|_| {}).unwrap().tiles, 0);
        assert_eq!(Archive::open(&out).unwrap().tile_count(), 0);
    }

    #[derive(Debug)]
    struct Stop;

    impl From<ArchiveError> for Stop {
        fn from(_: ArchiveError) -> Self {
            Stop
        }
    }

    fn options(level: u8) -> ShardOptions {
        ShardOptions {
            shard_level: level,
            threads: 3,
            memory_bytes: 1 << 30,
        }
    }

    fn reference(dir: &Path) -> PathBuf {
        let path = dir.join("expected.mtiles");
        let mut builder = TileBuilder::new();
        for feature in sample() {
            builder.add(feature);
        }
        builder.write(&path).unwrap();
        path
    }

    fn append_garbage(path: &Path) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(b"torn write after the checkpoint").unwrap();
    }

    #[test]
    fn an_interrupted_tile_phase_resumes_to_the_same_archive() {
        let dir = scratch("sharded-resume-tiles");
        let expected = reference(&dir);
        let mut interrupted = 0;
        for stop_after in [1, 2, 5, 11, 1000] {
            let work = dir.join(format!("work-{stop_after}"));
            std::fs::create_dir_all(&work).unwrap();
            let out = dir.join(format!("out-{stop_after}.mtiles"));
            let mut builder = ShardedBuilder::new(&work, options(4));
            for feature in sample() {
                builder.add(feature).unwrap();
            }
            let spooled = builder.checkpoint().unwrap();

            let (mut last, mut units) = (None, 0);
            let first = builder.write_checkpointed(
                &out,
                None,
                &mut |state| {
                    last = Some(state);
                    units += 1;
                    if units == stop_after {
                        Err(Stop)
                    } else {
                        Ok(())
                    }
                },
                &|_| {},
            );
            if first.is_ok() {
                continue;
            }
            interrupted += 1;
            append_garbage(&out);
            append_garbage(&work.join(JOURNAL_FILE));

            let resumed = ShardedBuilder::resume_tiling(&work, options(4), spooled);
            resumed
                .write_checkpointed::<ArchiveError>(&out, last, &mut |_| Ok(()), &|_| {})
                .unwrap();
            assert_same_archive(&expected, &out);
            assert_eq!(
                std::fs::read_dir(&work).unwrap().count(),
                1,
                "only the journal is left"
            );
        }
        assert!(interrupted >= 3, "the sample must have enough units");
    }

    #[test]
    fn an_interrupted_spooling_phase_resumes_from_the_last_checkpoint() {
        let dir = scratch("sharded-resume-spool");
        let expected = reference(&dir);
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let features = sample();
        let (first, second) = features.split_at(features.len() / 2);

        let mut builder = ShardedBuilder::new(&work, options(3));
        first.iter().cloned().for_each(|f| builder.add(f).unwrap());
        let state = builder.checkpoint().unwrap();
        // the interrupted unit gets as far as writing to disk, then the process dies
        second.iter().cloned().for_each(|f| builder.add(f).unwrap());
        builder.checkpoint().unwrap();
        drop(builder);

        let mut resumed = ShardedBuilder::resume_spooling(&work, options(3), state).unwrap();
        second.iter().cloned().for_each(|f| resumed.add(f).unwrap());
        let out = dir.join("out.mtiles");
        resumed.write(&out, &|_| {}).unwrap();
        assert_same_archive(&expected, &out);
    }
}
