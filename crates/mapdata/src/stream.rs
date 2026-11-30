//! Reads an OSM `.pbf` file into [`Feature`]s with bounded memory.
//!
//! Where [`crate::reader::read_pbf`] keeps every node in a hash map, this reader keeps node
//! coordinates in a file ([`NodeStore`]) and hands finished features to a sink one by one.
//!
//! 1. One scan finds the multipolygon relations and indexes which blocks hold which elements.
//! 2. The ways are split into `partitions` groups (by way id). For each group: mark the nodes
//!    its ways need (bitmap), copy exactly those nodes from the node blocks into a node store
//!    file, then read the ways again and resolve them against the store.
//! 3. The member ways of the relations are resolved the same way, as one more group.
//!
//! Memory: the node bitmap (about 2 bits per id of the group's id range, only where nodes are
//! needed), the relation list and the member ways' node lists. Disk: 8 bytes per node of the
//! largest group. More partitions mean smaller node files but more passes over the file.
//!
//! Long units can be resumed in the middle: the copy of the node positions and the resolving
//! of ways and relations work in chunks, and between chunks the host is asked to checkpoint
//! (see [`StreamHost::checkpoint`]). The node store files stay on disk until their unit is
//! finished. A resumed unit repeats only the cheap marking pass.
//!
//! Every pass runs on all workers; blocks are processed in no fixed order, so the order of
//! features differs from [`crate::reader::read_pbf`], but the set of features is the same.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use osmpbf::{Element, PrimitiveBlock};

use crate::assemble::{
    RawRelation, RawWay, assemble_relation, assemble_way, classify_relation, classify_way,
};
use crate::blocks::{BlockIndex, BlockKinds, Blocks, par_blocks, scan_and_index};
use crate::durable::write_atomic;
use crate::feature::Feature;
use crate::meter::Meter;
use crate::node_set::{NodeSet, NodeSetBuilder};
use crate::node_store::{FixedPoint, NodeStore, RECORD_LEN};
use crate::places::place_feature;
use crate::reader::ReadError;
use crate::sweep::{Pacer, Sweep, Tracker, par_chunks};

/// Receives one progress line per step.
pub type Log<'a> = dyn Fn(&str) + Sync + 'a;

/// Blocks per chunk of a resumable pass: a few minutes of work on the planet.
const DEFAULT_CHUNK_BLOCKS: usize = 256;
/// Relations assembled per chunk.
const RELATIONS_PER_CHUNK: usize = 20_000;
/// Time between two checkpoints inside a unit.
const DEFAULT_CHECKPOINT_EVERY: Duration = Duration::from_mins(15);

/// How finely and how often a long unit saves its progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    /// Blocks per chunk; a checkpoint can only happen between chunks.
    pub chunk_blocks: usize,
    /// Minimum time between checkpoints inside a unit.
    pub checkpoint_every: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            chunk_blocks: DEFAULT_CHUNK_BLOCKS,
            checkpoint_every: DEFAULT_CHECKPOINT_EVERY,
        }
    }
}

pub struct StreamOptions<'a> {
    /// Directory for the node store files; must exist.
    pub work_dir: &'a Path,
    /// Threads decoding blocks.
    pub workers: usize,
    /// Number of way groups (at least 1); see the module documentation.
    pub partitions: usize,
    /// Where to keep the block index between runs: loaded if present, else created by the
    /// first scan. `None` scans every time.
    pub block_index_file: Option<&'a Path>,
    pub tuning: Tuning,
    pub log: &'a Log<'a>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    pub features: u64,
    /// Ways and relations dropped because they were degenerate, unclosed or had unknown nodes.
    pub skipped: u64,
}

/// A step of [`stream_pbf_units`] that is complete once all its features were handed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamUnit {
    /// Every pass over the ways whose id falls into this group.
    WayGroup(usize),
    /// The multipolygon relations.
    Relations,
}

impl StreamUnit {
    /// Stable name, usable in checkpoint files.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::WayGroup(group) => format!("ways-{group}"),
            Self::Relations => "relations".to_owned(),
        }
    }
}

/// The two long stages of a unit that can be resumed in the middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// Copying node positions into the node store.
    #[default]
    Fill,
    /// Reading the ways (or assembling the relations) and emitting features.
    Resolve,
}

impl Phase {
    /// Stable name, usable in checkpoint files.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Resolve => "resolve",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "fill" => Some(Self::Fill),
            "resolve" => Some(Self::Resolve),
            _ => None,
        }
    }
}

/// How far a unit got: a resumed run continues in `phase` after the first `done` blocks
/// (relations in the resolve phase of the relation unit). The default is the very start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub phase: Phase,
    pub done: usize,
}

/// Receiver of the features, and the place to make finished units durable.
pub trait StreamHost<E> {
    /// One finished feature.
    ///
    /// # Errors
    /// Whatever stops the stream.
    fn accept(&mut self, feature: Feature) -> Result<(), E>;

    /// Whether `unit` was completed by an earlier run and must be skipped.
    fn is_done(&self, _unit: StreamUnit) -> bool {
        false
    }

    /// Where an earlier run stopped inside `unit` (the start if it did not get that far).
    fn cursor(&self, _unit: StreamUnit) -> Cursor {
        Cursor::default()
    }

    /// Called inside a unit every few minutes, with every feature handed out so far belonging
    /// to the work before `cursor`. Make them durable and remember `cursor`; `total` is the
    /// number of items of the cursor's phase, for progress messages.
    ///
    /// # Errors
    /// Whatever stops the stream, e.g. a failed checkpoint write.
    fn checkpoint(&mut self, _unit: StreamUnit, _cursor: Cursor, _total: usize) -> Result<(), E> {
        Ok(())
    }

    /// Called after the last feature of `unit`.
    ///
    /// # Errors
    /// Whatever stops the stream, e.g. a failed checkpoint write.
    fn unit_done(&mut self, _unit: StreamUnit) -> Result<(), E> {
        Ok(())
    }
}

/// Adapts a plain closure for callers that do not checkpoint.
struct ClosureHost<F>(F);

impl<E, F: FnMut(Feature) -> Result<(), E>> StreamHost<E> for ClosureHost<F> {
    fn accept(&mut self, feature: Feature) -> Result<(), E> {
        (self.0)(feature)
    }
}

/// A group of ways: those whose id leaves `index` modulo `count`.
#[derive(Clone, Copy)]
struct Partition {
    index: u64,
    count: u64,
}

impl Partition {
    fn owns(self, way_id: i64) -> bool {
        way_id.unsigned_abs() % self.count == self.index
    }
}

fn io_error<E: From<ReadError>>(error: std::io::Error) -> E {
    E::from(ReadError::from(error))
}

/// Streams all roads, buildings, green areas, water and borders of `path` into `sink`.
///
/// # Errors
/// Read failures, scratch file failures, or the first error returned by `sink`.
pub fn stream_pbf<E>(
    path: &Path,
    options: &StreamOptions<'_>,
    sink: impl FnMut(Feature) -> Result<(), E>,
) -> Result<StreamStats, E>
where
    E: From<ReadError> + Send,
{
    stream_pbf_units(path, options, &mut ClosureHost(sink))
}

/// Like [`stream_pbf`], but unit by unit: units the host reports as done are skipped, units
/// it reports a [`Cursor`] for continue there, and the host is told about progress inside
/// units and about finished units so it can checkpoint.
///
/// # Errors
/// Read failures, scratch file failures, or the first error returned by `host`.
pub fn stream_pbf_units<E>(
    path: &Path,
    options: &StreamOptions<'_>,
    host: &mut impl StreamHost<E>,
) -> Result<StreamStats, E>
where
    E: From<ReadError> + Send,
{
    let log = options.log;
    let count = options.partitions.max(1);
    let units: Vec<StreamUnit> = (0..count)
        .map(StreamUnit::WayGroup)
        .chain([StreamUnit::Relations])
        .collect();
    if units.iter().all(|&unit| host.is_done(unit)) {
        log("all read units were completed by an earlier run");
        return Ok(StreamStats::default());
    }

    let index = load_or_scan_index(path, options)?;
    let relations = collect_relations(path, &index, options)?;
    log(&format!(
        "{} blocks, {} multipolygon relations",
        index.len(),
        relations.len()
    ));
    let member_ids: HashSet<i64> = relations
        .iter()
        .flat_map(|r| r.outer.iter().chain(&r.inner))
        .copied()
        .collect();

    let mut session = Session {
        path,
        index: &index,
        options,
        host,
        stats: StreamStats::default(),
        pacer: Pacer::new(options.tuning.checkpoint_every),
    };
    for part in 0..count {
        let unit = StreamUnit::WayGroup(part);
        if session.host.is_done(unit) {
            log(&format!(
                "way group {}/{count}: done earlier, skipped",
                part + 1
            ));
            continue;
        }
        let group = Partition {
            index: part as u64,
            count: count as u64,
        };
        session.way_group(
            unit,
            &format!("way group {}/{count}", part + 1),
            group,
            &member_ids,
        )?;
    }
    if session.host.is_done(StreamUnit::Relations) {
        log("relations: done earlier, skipped");
    } else {
        session.relations(&relations, &member_ids)?;
    }
    Ok(session.stats)
}

/// The state shared by the units of one run.
struct Session<'a, H> {
    path: &'a Path,
    index: &'a BlockIndex,
    options: &'a StreamOptions<'a>,
    host: &'a mut H,
    stats: StreamStats,
    pacer: Pacer,
}

fn meter<'l>(
    options: &StreamOptions<'l>,
    label: &str,
    unit: &'static str,
    total: usize,
    from: usize,
) -> Meter<'l> {
    Meter::new(options.log, label, unit, total as u64, from as u64)
}

/// Counts features and hands them to the host.
struct Sink<'a, H> {
    host: &'a mut H,
    stats: &'a mut StreamStats,
}

impl<H> Sink<'_, H> {
    fn emit<E>(&mut self, feature: Feature) -> Result<(), E>
    where
        H: StreamHost<E>,
    {
        self.stats.features += 1;
        self.host.accept(feature)
    }
}

impl<H> Session<'_, H> {
    fn log(&self, message: &str) {
        (self.options.log)(message);
    }

    /// The node store of a unit: created anew at the start of a unit, else reopened as the
    /// earlier run left it.
    fn open_store<E: From<ReadError>>(
        &self,
        file: &str,
        needed: NodeSet,
        cursor: Cursor,
    ) -> Result<NodeStore, E> {
        let path = self.options.work_dir.join(file);
        let store = if cursor == Cursor::default() {
            NodeStore::create(&path, needed)
        } else {
            NodeStore::open(&path, needed)
        };
        store.map_err(io_error)
    }

    /// Copies the positions of the store's nodes from the node blocks, checkpointing along the
    /// way. Returns where the unit continues: the start of the resolve phase.
    ///
    /// With `emit_places` the named places among the nodes are handed out on the way: that is
    /// done in one unit only, so every place appears once.
    fn fill<E>(
        &mut self,
        unit: StreamUnit,
        label: &str,
        store: &NodeStore,
        cursor: Cursor,
        resolve_total: usize,
        emit_places: bool,
    ) -> Result<Cursor, E>
    where
        H: StreamHost<E>,
        E: From<ReadError> + Send,
    {
        if cursor.phase != Phase::Fill {
            return Ok(cursor);
        }
        let node_blocks = self.index.offsets(BlockKinds::NODES);
        let mut tracker = Tracker {
            meter: meter(
                self.options,
                &format!("{label}: copying node positions"),
                "blocks",
                node_blocks.len(),
                cursor.done,
            ),
            pacer: &mut self.pacer,
        };
        let sweep = Sweep {
            path: self.path,
            offsets: &node_blocks,
            from: cursor.done,
            workers: self.options.workers,
            chunk_blocks: self.options.tuning.chunk_blocks,
        };
        let total = node_blocks.len();
        let mut sink = Sink {
            host: &mut *self.host,
            stats: &mut self.stats,
        };
        par_chunks(
            &sweep,
            &mut tracker,
            || (),
            |(), block| {
                store_block_nodes(store, block)?;
                Ok::<_, E>(if emit_places {
                    block_places(block)
                } else {
                    Vec::new()
                })
            },
            &mut sink,
            |sink, places| places.into_iter().try_for_each(|f| sink.emit(f)),
            |sink, done| {
                store.sync().map_err(io_error)?;
                sink.host.checkpoint(
                    unit,
                    Cursor {
                        phase: Phase::Fill,
                        done,
                    },
                    total,
                )
            },
        )?;
        store.sync().map_err(io_error)?;
        let next = Cursor {
            phase: Phase::Resolve,
            done: 0,
        };
        self.host.checkpoint(unit, next, resolve_total)?;
        self.pacer.reset();
        Ok(next)
    }

    /// One group of ways: the nodes they need, then the ways themselves.
    fn way_group<E>(
        &mut self,
        unit: StreamUnit,
        label: &str,
        partition: Partition,
        member_ids: &HashSet<i64>,
    ) -> Result<(), E>
    where
        H: StreamHost<E>,
        E: From<ReadError> + Send,
    {
        let cursor = self.host.cursor(unit);
        if cursor != Cursor::default() {
            self.log(&format!(
                "{label}: continuing in the {} phase after {} blocks",
                cursor.phase.name(),
                cursor.done
            ));
        }
        let way_blocks = self.index.offsets(BlockKinds::WAYS);
        let needed = self.mark_needed_nodes(label, &way_blocks, member_ids, partition)?;
        let store = self.open_store(&format!("nodes-{}.bin", partition.index), needed, cursor)?;
        self.log(&format!(
            "{label}: {} nodes to store ({:.2} GB)",
            store.set().len(),
            store.file_len() as f64 / 1e9
        ));
        let emit_places = partition.index == 0;
        let cursor = self.fill(unit, label, &store, cursor, way_blocks.len(), emit_places)?;

        let mut tracker = Tracker {
            meter: meter(
                self.options,
                &format!("{label}: resolving ways"),
                "blocks",
                way_blocks.len(),
                cursor.done,
            ),
            pacer: &mut self.pacer,
        };
        let sweep = Sweep {
            path: self.path,
            offsets: &way_blocks,
            from: cursor.done,
            workers: self.options.workers,
            chunk_blocks: self.options.tuning.chunk_blocks,
        };
        let total = way_blocks.len();
        let mut sink = Sink {
            host: &mut *self.host,
            stats: &mut self.stats,
        };
        par_chunks(
            &sweep,
            &mut tracker,
            || store.reader(),
            |reader, block| {
                let mut features = Vec::new();
                let mut skipped = 0u64;
                for way in kept_ways(block, member_ids, partition) {
                    match assemble_way(&way, reader) {
                        Some(feature) => features.push(feature),
                        None => skipped += 1,
                    }
                }
                reader.check().map_err(io_error::<E>)?;
                Ok((features, skipped))
            },
            &mut sink,
            |sink, (features, skipped)| {
                sink.stats.skipped += skipped;
                features.into_iter().try_for_each(|f| sink.emit(f))
            },
            |sink, done| {
                let cursor = Cursor {
                    phase: Phase::Resolve,
                    done,
                };
                sink.host.checkpoint(unit, cursor, total)
            },
        )?;
        store.discard().map_err(io_error)?;
        self.log(&format!(
            "{label} resolved: {} features so far",
            self.stats.features
        ));
        self.host.unit_done(unit)
    }

    /// First pass of a way group: which nodes do its ways use?
    fn mark_needed_nodes<E>(
        &self,
        label: &str,
        way_blocks: &[u64],
        member_ids: &HashSet<i64>,
        partition: Partition,
    ) -> Result<NodeSet, E>
    where
        E: From<ReadError> + Send,
    {
        let needed = NodeSetBuilder::new();
        let mut meter = meter(
            self.options,
            &format!("{label}: finding the nodes its ways need"),
            "blocks",
            way_blocks.len(),
            0,
        );
        par_blocks(
            self.path,
            Blocks::At(way_blocks),
            self.options.workers,
            || (),
            |(), block| {
                for way in kept_ways(block, member_ids, partition) {
                    way.refs.iter().for_each(|&id| _ = needed.insert(id));
                }
                Ok::<_, E>(())
            },
            |_, ()| {
                meter.advance(1);
                Ok(())
            },
        )?;
        meter.finish();
        Ok(needed.freeze())
    }

    /// The multipolygon relations: member ways and their nodes, then the assembly.
    fn relations<E>(
        &mut self,
        relations: &[RawRelation],
        member_ids: &HashSet<i64>,
    ) -> Result<(), E>
    where
        H: StreamHost<E>,
        E: From<ReadError> + Send,
    {
        const LABEL: &str = "relations";
        let unit = StreamUnit::Relations;
        let cursor = self.host.cursor(unit);
        let member_refs = self.collect_member_refs(member_ids)?;
        self.log(&format!(
            "collected {} relation member ways",
            member_refs.len()
        ));

        let needed = NodeSetBuilder::new();
        member_refs
            .values()
            .flatten()
            .for_each(|&id| _ = needed.insert(id));
        let store = self.open_store("nodes-relations.bin", needed.freeze(), cursor)?;
        self.log(&format!(
            "relation group: {} nodes to store ({:.2} GB)",
            store.set().len(),
            store.file_len() as f64 / 1e9
        ));
        let cursor = self.fill(unit, LABEL, &store, cursor, relations.len(), false)?;

        let mut meter = meter(
            self.options,
            "relations: assembling",
            "relations",
            relations.len(),
            cursor.done,
        );
        let mut reader = store.reader();
        let mut done = cursor.done.min(relations.len());
        while done < relations.len() {
            let end = (done + RELATIONS_PER_CHUNK).min(relations.len());
            for relation in &relations[done..end] {
                let features = assemble_relation(relation, &member_refs, &mut reader);
                if features.is_empty() {
                    self.stats.skipped += 1;
                }
                for feature in features {
                    self.stats.features += 1;
                    self.host.accept(feature)?;
                }
            }
            reader.check().map_err(io_error::<E>)?;
            meter.advance((end - done) as u64);
            done = end;
            if done < relations.len() && self.pacer.due() {
                let cursor = Cursor {
                    phase: Phase::Resolve,
                    done,
                };
                self.host.checkpoint(unit, cursor, relations.len())?;
            }
        }
        meter.finish();
        drop(reader);
        store.discard().map_err(io_error)?;
        self.log(&format!(
            "relations resolved: {} features, {} skipped",
            self.stats.features, self.stats.skipped
        ));
        self.host.unit_done(unit)
    }

    /// Node lists of the ways that relations use.
    fn collect_member_refs<E>(&self, member_ids: &HashSet<i64>) -> Result<HashMap<i64, Vec<i64>>, E>
    where
        E: From<ReadError> + Send,
    {
        let mut member_refs = HashMap::with_capacity(member_ids.len());
        let way_blocks = self.index.offsets(BlockKinds::WAYS);
        let mut meter = meter(
            self.options,
            "relations: collecting member ways",
            "blocks",
            way_blocks.len(),
            0,
        );
        par_blocks(
            self.path,
            Blocks::At(&way_blocks),
            self.options.workers,
            || (),
            |(), block| {
                Ok::<_, E>(
                    block
                        .groups()
                        .flat_map(|group| group.ways())
                        .filter(|way| member_ids.contains(&way.id()))
                        .map(|way| (way.id(), way.refs().collect::<Vec<_>>()))
                        .collect::<Vec<_>>(),
                )
            },
            |_, found| {
                member_refs.extend(found);
                meter.advance(1);
                Ok(())
            },
        )?;
        meter.finish();
        Ok(member_refs)
    }
}

/// The block index from `options.block_index_file` if it exists, else from a fresh scan
/// (which is then saved there, atomically).
fn load_or_scan_index(path: &Path, options: &StreamOptions<'_>) -> Result<BlockIndex, ReadError> {
    if let Some(file) = options.block_index_file.filter(|file| file.exists()) {
        (options.log)("loading the block index saved by an earlier run");
        return Ok(BlockIndex::from_bytes(&std::fs::read(file)?)?);
    }
    let file_len = std::fs::metadata(path)?.len();
    let mut meter = Meter::new(options.log, "scanning the file", "bytes", file_len, 0);
    let mut furthest = 0;
    let index = scan_and_index(
        path,
        options.workers,
        |_block| Ok::<_, ReadError>(()),
        |offset, ()| {
            furthest = furthest.max(offset);
            meter.set(furthest);
            Ok(())
        },
    )?;
    meter.finish();
    if let Some(file) = options.block_index_file {
        write_atomic(file, &index.to_bytes())?;
    }
    Ok(index)
}

fn collect_relations(
    path: &Path,
    index: &BlockIndex,
    options: &StreamOptions<'_>,
) -> Result<Vec<RawRelation>, ReadError> {
    let mut relations = Vec::new();
    let blocks = index.offsets(BlockKinds::RELATIONS);
    let mut meter = Meter::new(
        options.log,
        "reading the relations",
        "blocks",
        blocks.len() as u64,
        0,
    );
    par_blocks(
        path,
        Blocks::At(&blocks),
        options.workers,
        || (),
        |(), block| {
            Ok(block
                .elements()
                .filter_map(|element| match element {
                    Element::Relation(rel) => classify_relation(&rel),
                    _ => None,
                })
                .collect::<Vec<_>>())
        },
        |_, found| {
            relations.extend(found);
            meter.advance(1);
            Ok::<_, ReadError>(())
        },
    )?;
    meter.finish();
    Ok(relations)
}

/// The ways of one group that are drawn as features of their own.
fn kept_ways<'a>(
    block: &'a PrimitiveBlock,
    member_ids: &'a HashSet<i64>,
    partition: Partition,
) -> impl Iterator<Item = RawWay> + 'a {
    block
        .groups()
        .flat_map(|group| group.ways())
        .filter(move |way| partition.owns(way.id()))
        .filter_map(move |way| {
            let classified = classify_way(&way, member_ids.contains(&way.id()))?;
            Some(RawWay {
                classified,
                refs: way.refs().collect(),
            })
        })
}

/// The named places among the nodes of one block.
fn block_places(block: &PrimitiveBlock) -> Vec<Feature> {
    let mut places = Vec::new();
    for group in block.groups() {
        for node in group.nodes() {
            let point = FixedPoint {
                lon: node.decimicro_lon(),
                lat: node.decimicro_lat(),
            };
            places.extend(place_feature(node.tags(), point));
        }
        for node in group.dense_nodes() {
            let point = FixedPoint {
                lon: node.decimicro_lon(),
                lat: node.decimicro_lat(),
            };
            places.extend(place_feature(node.tags(), point));
        }
    }
    places
}

/// Writes the needed nodes of one block. Ids ascend inside a block, so their ranks form
/// few consecutive runs, each written with one call.
fn store_block_nodes(store: &NodeStore, block: &PrimitiveBlock) -> Result<(), ReadError> {
    let mut run = Run::default();
    for group in block.groups() {
        for node in group.nodes() {
            let point = FixedPoint {
                lon: node.decimicro_lon(),
                lat: node.decimicro_lat(),
            };
            run.push(store, node.id(), point)?;
        }
        for node in group.dense_nodes() {
            let point = FixedPoint {
                lon: node.decimicro_lon(),
                lat: node.decimicro_lat(),
            };
            run.push(store, node.id(), point)?;
        }
    }
    run.flush(store)?;
    Ok(())
}

/// Encoded records of consecutive ranks, waiting to be written.
#[derive(Default)]
struct Run {
    first_rank: u64,
    bytes: Vec<u8>,
}

impl Run {
    fn push(&mut self, store: &NodeStore, id: i64, point: FixedPoint) -> std::io::Result<()> {
        let Some(rank) = store.set().rank(id) else {
            return Ok(());
        };
        let next_rank = self.first_rank + (self.bytes.len() / RECORD_LEN) as u64;
        if !self.bytes.is_empty() && rank != next_rank {
            self.flush(store)?;
        }
        if self.bytes.is_empty() {
            self.first_rank = rank;
        }
        self.bytes.extend_from_slice(&point.encode());
        Ok(())
    }

    fn flush(&mut self, store: &NodeStore) -> std::io::Result<()> {
        if !self.bytes.is_empty() {
            store.put_run(self.first_rank, &self.bytes)?;
            self.bytes.clear();
        }
        Ok(())
    }
}
