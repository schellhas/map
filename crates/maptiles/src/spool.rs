//! Append-only feature buckets on disk.
//!
//! Features are collected per bucket (a tile id) and appended to one file per bucket in
//! frames: a little-endian `u32` length followed by the tile codec's payload for a batch of
//! features. The codec is lossless on the archive's 1e-7 degree grid, so spooling does not
//! change what ends up in the archive. Memory is bounded by `flush_vertices`: when the
//! buffered vertices exceed it, every bucket is flushed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use mapdata::durable::{sync_dir, truncate_to};
use mapdata::feature::Feature;

use crate::error::ArchiveError;
use crate::{TileId, codec};

const FRAME_LEN_BYTES: usize = 4;
/// Counted per feature on top of its vertices, for the bookkeeping around them.
const FEATURE_OVERHEAD_VERTICES: usize = 4;

const FILE_PREFIX: &str = "bucket-";
const FILE_SUFFIX: &str = ".spool";

#[must_use]
pub fn spool_path(dir: &Path, bucket: TileId) -> PathBuf {
    dir.join(format!(
        "{FILE_PREFIX}{}-{}-{}{FILE_SUFFIX}",
        bucket.level, bucket.x, bucket.y
    ))
}

pub struct SpoolWriter {
    dir: PathBuf,
    flush_vertices: usize,
    pending: HashMap<TileId, Vec<Feature>>,
    pending_vertices: usize,
    /// Bytes appended per bucket.
    sizes: BTreeMap<TileId, u64>,
    /// Buckets appended to since the last [`checkpoint`](SpoolWriter::checkpoint).
    unsynced: BTreeSet<TileId>,
}

impl SpoolWriter {
    #[must_use]
    pub fn new(dir: &Path, flush_vertices: usize) -> Self {
        Self {
            dir: dir.to_path_buf(),
            flush_vertices,
            pending: HashMap::new(),
            pending_vertices: 0,
            sizes: BTreeMap::new(),
            unsynced: BTreeSet::new(),
        }
    }

    /// Continues a spool that was checkpointed with the given `sizes`: every bucket file is
    /// cut back to its recorded length (undoing appends of an interrupted unit) and files the
    /// checkpoint does not know are deleted.
    ///
    /// # Errors
    /// I/O failures, or a bucket file shorter than recorded.
    pub fn resume(
        dir: &Path,
        flush_vertices: usize,
        sizes: BTreeMap<TileId, u64>,
    ) -> Result<Self, ArchiveError> {
        let known: BTreeSet<PathBuf> = sizes.keys().map(|&id| spool_path(dir, id)).collect();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let is_spool = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(FILE_PREFIX) && name.ends_with(FILE_SUFFIX));
            if is_spool && !known.contains(&path) {
                fs::remove_file(path)?;
            }
        }
        for (&bucket, &len) in &sizes {
            truncate_to(&spool_path(dir, bucket), len)?;
        }
        Ok(Self::with_sizes(dir, flush_vertices, sizes))
    }

    /// A writer that knows the bucket lengths `sizes` without touching any file.
    #[must_use]
    pub fn with_sizes(dir: &Path, flush_vertices: usize, sizes: BTreeMap<TileId, u64>) -> Self {
        Self {
            sizes,
            ..Self::new(dir, flush_vertices)
        }
    }

    /// Queue `feature` for `bucket`.
    ///
    /// # Errors
    /// I/O failures while flushing.
    pub fn push(&mut self, bucket: TileId, feature: Feature) -> Result<(), ArchiveError> {
        self.pending_vertices += feature.geometry.vertex_count() + FEATURE_OVERHEAD_VERTICES;
        self.pending.entry(bucket).or_default().push(feature);
        if self.pending_vertices >= self.flush_vertices {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), ArchiveError> {
        for (bucket, batch) in self.pending.drain() {
            let payload = codec::encode_tile(bucket, &batch);
            let len = u32::try_from(payload.len())
                .map_err(|_| ArchiveError::TileTooLarge(payload.len()))?;
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(spool_path(&self.dir, bucket))?;
            file.write_all(&len.to_le_bytes())?;
            file.write_all(&payload)?;
            *self.sizes.entry(bucket).or_default() += (FRAME_LEN_BYTES + payload.len()) as u64;
            self.unsynced.insert(bucket);
        }
        self.pending_vertices = 0;
        Ok(())
    }

    /// Flushes everything and makes it durable; returns the bytes spooled per bucket, which
    /// is what [`SpoolWriter::resume`] needs to continue from this point.
    ///
    /// # Errors
    /// I/O failures.
    pub fn checkpoint(&mut self) -> Result<&BTreeMap<TileId, u64>, ArchiveError> {
        self.flush()?;
        for bucket in std::mem::take(&mut self.unsynced) {
            File::open(spool_path(&self.dir, bucket))?.sync_all()?;
        }
        sync_dir(&self.dir)?;
        Ok(&self.sizes)
    }

    /// Flushes everything; returns the bytes spooled per bucket.
    ///
    /// # Errors
    /// I/O failures.
    pub fn finish(mut self) -> Result<BTreeMap<TileId, u64>, ArchiveError> {
        self.checkpoint()?;
        Ok(self.sizes)
    }
}

/// Calls `visit` for every feature of the bucket, in the order they were pushed per flush.
///
/// # Errors
/// I/O failures or a corrupt frame.
pub fn read_spool(
    dir: &Path,
    bucket: TileId,
    mut visit: impl FnMut(Feature),
) -> Result<(), ArchiveError> {
    let mut file = BufReader::new(File::open(spool_path(dir, bucket))?);
    let mut len_bytes = [0; FRAME_LEN_BYTES];
    loop {
        match file.read_exact(&mut len_bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e.into()),
        }
        let mut payload = vec![0; u32::from_le_bytes(len_bytes) as usize];
        file.read_exact(&mut payload)?;
        codec::decode_tile(bucket, &payload)?
            .into_iter()
            .for_each(&mut visit);
    }
}

/// Deletes the bucket's file; a bucket that was never written is fine.
///
/// # Errors
/// I/O failures other than "not found".
pub fn remove_spool(dir: &Path, bucket: TileId) -> io::Result<()> {
    match fs::remove_file(spool_path(dir, bucket)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use mapdata::feature::{Geometry, Kind, LonLat};

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn feature(i: u32) -> Feature {
        // grid-aligned, so the codec returns exactly these coordinates
        let degrees = |units: u32| f64::from(units) / 1e7;
        Feature {
            kind: Kind::Boundary { admin_level: 4 },
            geometry: Geometry::Line(vec![
                LonLat {
                    lon: degrees(80_000_000 + i * 10_000),
                    lat: 53.0,
                },
                LonLat {
                    lon: degrees(80_005_000 + i * 10_000),
                    lat: degrees(530_005_000),
                },
            ]),
            names: None,
        }
    }

    fn bucket(x: u32) -> TileId {
        TileId { level: 5, x, y: 1 }
    }

    #[test]
    fn features_round_trip_per_bucket_across_several_flushes() {
        let dir = scratch("spool-round-trip");
        // a tiny flush limit forces many frames per file
        let mut writer = SpoolWriter::new(&dir, 20);
        for i in 0..40 {
            writer.push(bucket(i % 2), feature(i)).unwrap();
        }
        let sizes = writer.finish().unwrap();
        assert_eq!(sizes.len(), 2);
        for x in 0..2 {
            let mut got = Vec::new();
            read_spool(&dir, bucket(x), |f| got.push(f)).unwrap();
            assert_eq!(got.len(), 20);
            let on_disk = fs::metadata(spool_path(&dir, bucket(x))).unwrap().len();
            assert_eq!(on_disk, sizes[&bucket(x)]);
            // every feature comes back unchanged (they sit on the 1e-7 grid)
            let expected: Vec<_> = (0..40).filter(|i| i % 2 == x).map(feature).collect();
            for f in &got {
                assert!(expected.contains(f));
            }
        }
    }

    #[test]
    fn missing_buckets_and_truncated_frames_are_errors_or_noops() {
        let dir = scratch("spool-errors");
        assert!(read_spool(&dir, bucket(0), |_| {}).is_err());
        remove_spool(&dir, bucket(0)).unwrap();

        let mut writer = SpoolWriter::new(&dir, 1);
        writer.push(bucket(0), feature(0)).unwrap();
        writer.finish().unwrap();
        let path = spool_path(&dir, bucket(0));
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 2]).unwrap();
        assert!(read_spool(&dir, bucket(0), |_| {}).is_err());
        remove_spool(&dir, bucket(0)).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn resume_undoes_appends_after_the_checkpoint_and_drops_unknown_files() {
        let dir = scratch("spool-resume");
        let mut writer = SpoolWriter::new(&dir, 1_000_000);
        for i in 0..6 {
            writer.push(bucket(i % 2), feature(i)).unwrap();
        }
        let sizes = writer.checkpoint().unwrap().clone();
        // work after the checkpoint: more frames for a known bucket, a new bucket, torn bytes
        for i in 6..12 {
            writer.push(bucket(i % 3), feature(i)).unwrap();
        }
        writer.checkpoint().unwrap();
        let torn = OpenOptions::new()
            .append(true)
            .open(spool_path(&dir, bucket(0)))
            .unwrap();
        (&torn).write_all(b"half a fra").unwrap();
        drop(writer);

        let mut resumed = SpoolWriter::resume(&dir, 1_000_000, sizes.clone()).unwrap();
        assert!(
            !spool_path(&dir, bucket(2)).exists(),
            "unknown bucket removed"
        );
        for (&id, &len) in &sizes {
            assert_eq!(fs::metadata(spool_path(&dir, id)).unwrap().len(), len);
        }
        resumed.push(bucket(0), feature(100)).unwrap();
        let total = resumed.finish().unwrap();
        let mut count = 0;
        read_spool(&dir, bucket(0), |_| count += 1).unwrap();
        assert_eq!(count, 3 + 1);
        assert!(total[&bucket(0)] > sizes[&bucket(0)]);
    }

    #[test]
    fn resume_reports_a_bucket_that_is_shorter_than_the_checkpoint() {
        let dir = scratch("spool-resume-short");
        let mut writer = SpoolWriter::new(&dir, 1_000_000);
        writer.push(bucket(0), feature(0)).unwrap();
        let mut sizes = writer.checkpoint().unwrap().clone();
        *sizes.get_mut(&bucket(0)).unwrap() += 1;
        assert!(SpoolWriter::resume(&dir, 1, sizes).is_err());
    }
}
