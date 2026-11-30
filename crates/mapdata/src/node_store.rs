//! Disk-backed node coordinates, addressed by the rank of the id in a [`NodeSet`].
//!
//! The file holds one 8-byte record per set member, in id order, so a lookup is a rank
//! computation plus one positional read. Records are written independently of each other
//! (any thread, any order); a record that was never written reads as "missing".

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::feature::LonLat;
use crate::node_set::NodeSet;
use crate::positional::{read_exact_at, write_all_at};

pub(crate) const RECORD_LEN: usize = 8;
const UNITS_PER_DEGREE: f64 = 1e7;
/// Shifts latitude (>= -90e7) to a positive number, so a zero-filled record means "missing".
const LAT_OFFSET: i64 = 900_000_001;
/// Records per cached read, and number of cache slots per reader.
const CACHE_RECORDS: u64 = 1024;
const CACHE_SLOTS: usize = 64;

/// Coordinates of a stored node, in 1e-7 degree units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedPoint {
    pub lon: i32,
    pub lat: i32,
}

impl FixedPoint {
    pub(crate) fn encode(self) -> [u8; RECORD_LEN] {
        let lat = u32::try_from(i64::from(self.lat) + LAT_OFFSET).unwrap_or(0);
        let mut out = [0; RECORD_LEN];
        out[..4].copy_from_slice(&self.lon.to_le_bytes());
        out[4..].copy_from_slice(&lat.to_le_bytes());
        out
    }

    fn decode(record: &[u8]) -> Option<Self> {
        let lon = i32::from_le_bytes(record[..4].try_into().ok()?);
        let lat = u32::from_le_bytes(record[4..8].try_into().ok()?);
        (lat != 0).then(|| Self {
            lon,
            lat: (i64::from(lat) - LAT_OFFSET) as i32,
        })
    }

    #[must_use]
    pub fn to_lonlat(self) -> LonLat {
        LonLat {
            lon: f64::from(self.lon) / UNITS_PER_DEGREE,
            lat: f64::from(self.lat) / UNITS_PER_DEGREE,
        }
    }
}

/// Node coordinates on disk. The file stays until [`discard`](NodeStore::discard) is called,
/// so an interrupted build can continue with it.
pub struct NodeStore {
    set: NodeSet,
    file: File,
    path: PathBuf,
}

impl NodeStore {
    /// Creates the (sparse, zero-filled) file for every member of `set`.
    ///
    /// # Errors
    /// The file cannot be created or sized.
    pub fn create(path: &Path, set: NodeSet) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        file.set_len(set.len() * RECORD_LEN as u64)?;
        Ok(Self {
            set,
            file,
            path: path.to_path_buf(),
        })
    }

    /// Reopens the file of an earlier run for the same `set`, keeping what was written.
    ///
    /// # Errors
    /// The file is missing or does not have the size the set implies.
    pub fn open(path: &Path, set: NodeSet) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let expected = set.len() * RECORD_LEN as u64;
        let actual = file.metadata()?.len();
        if actual != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} has {actual} bytes but {expected} were expected",
                    path.display()
                ),
            ));
        }
        Ok(Self {
            set,
            file,
            path: path.to_path_buf(),
        })
    }

    /// Makes everything written so far durable.
    ///
    /// # Errors
    /// Write-back failures.
    pub fn sync(&self) -> io::Result<()> {
        self.file.sync_data()
    }

    /// Deletes the file; call it once the store is no longer needed.
    ///
    /// # Errors
    /// The file cannot be removed.
    pub fn discard(self) -> io::Result<()> {
        fs::remove_file(&self.path)
    }

    #[must_use]
    pub fn set(&self) -> &NodeSet {
        &self.set
    }

    /// Size of the file in bytes.
    #[must_use]
    pub fn file_len(&self) -> u64 {
        self.set.len() * RECORD_LEN as u64
    }

    /// Stores the position of `id`. Returns `false` if `id` is not in the set.
    ///
    /// # Errors
    /// Write failures.
    pub fn put(&self, id: i64, point: FixedPoint) -> io::Result<bool> {
        let Some(rank) = self.set.rank(id) else {
            return Ok(false);
        };
        self.put_run(rank, &point.encode())?;
        Ok(true)
    }

    /// Writes already encoded records for consecutive ranks starting at `first_rank`.
    pub(crate) fn put_run(&self, first_rank: u64, records: &[u8]) -> io::Result<()> {
        write_all_at(&self.file, records, first_rank * RECORD_LEN as u64)
    }

    /// A lookup handle with its own read cache; create one per thread.
    #[must_use]
    pub fn reader(&self) -> NodeReader<'_> {
        NodeReader {
            store: self,
            slots: (0..CACHE_SLOTS).map(|_| CacheSlot::empty()).collect(),
            error: None,
        }
    }
}

struct CacheSlot {
    first_record: u64,
    bytes: Vec<u8>,
}

impl CacheSlot {
    fn empty() -> Self {
        Self {
            first_record: u64::MAX,
            bytes: Vec::new(),
        }
    }
}

/// Cached random access to a [`NodeStore`]. Not shared between threads.
pub struct NodeReader<'a> {
    store: &'a NodeStore,
    slots: Vec<CacheSlot>,
    error: Option<io::Error>,
}

impl NodeReader<'_> {
    /// Position of `id`, `None` if it is not in the store or its record was never written.
    ///
    /// # Errors
    /// Read failures.
    pub fn get(&mut self, id: i64) -> io::Result<Option<FixedPoint>> {
        let Some(rank) = self.store.set.rank(id) else {
            return Ok(None);
        };
        let block = rank / CACHE_RECORDS;
        let slot = &mut self.slots[(block % CACHE_SLOTS as u64) as usize];
        if slot.first_record != block * CACHE_RECORDS {
            let first = block * CACHE_RECORDS;
            let records = CACHE_RECORDS.min(self.store.set.len() - first);
            slot.bytes.resize(records as usize * RECORD_LEN, 0);
            read_exact_at(&self.store.file, &mut slot.bytes, first * RECORD_LEN as u64)?;
            slot.first_record = first;
        }
        let start = (rank - slot.first_record) as usize * RECORD_LEN;
        Ok(FixedPoint::decode(&slot.bytes[start..start + RECORD_LEN]))
    }

    /// The first read error seen by [`crate::assemble::NodeLookup::node`], if any.
    ///
    /// # Errors
    /// Returns (and clears) the latched error.
    pub fn check(&mut self) -> io::Result<()> {
        self.error.take().map_or(Ok(()), Err)
    }

    pub(crate) fn latch(&mut self, error: io::Error) {
        self.error.get_or_insert(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn point(lon: i32, lat: i32) -> FixedPoint {
        FixedPoint { lon, lat }
    }

    #[test]
    fn stored_points_are_read_back_including_extremes() {
        let ids = [5, 6, 9_000_000_000, 13_500_000_000];
        let store =
            NodeStore::create(&temp_path("store-basic.bin"), NodeSet::from_ids(ids)).unwrap();
        let points = [
            point(0, 0),
            point(-1_800_000_000, -900_000_000),
            point(1_800_000_000, 900_000_000),
            point(81_234_567, 535_000_001),
        ];
        for (id, p) in ids.iter().zip(points) {
            assert!(store.put(*id, p).unwrap());
        }
        let mut reader = store.reader();
        for (id, p) in ids.iter().zip(points) {
            assert_eq!(reader.get(*id).unwrap(), Some(p), "id {id}");
        }
    }

    #[test]
    fn unknown_unwritten_and_negative_ids_are_missing() {
        let store = NodeStore::create(
            &temp_path("store-missing.bin"),
            NodeSet::from_ids([1, 2, 3]),
        )
        .unwrap();
        assert!(!store.put(99, point(1, 1)).unwrap());
        store.put(2, point(7, 8)).unwrap();
        let mut reader = store.reader();
        assert_eq!(reader.get(1).unwrap(), None, "in the set but never written");
        assert_eq!(reader.get(2).unwrap(), Some(point(7, 8)));
        assert_eq!(reader.get(99).unwrap(), None);
        assert_eq!(reader.get(-4).unwrap(), None);
    }

    #[test]
    fn lookups_across_many_cache_blocks_stay_correct() {
        let ids: Vec<i64> = (0..50_000).map(|i| i * 3).collect();
        let store = NodeStore::create(&temp_path("store-many.bin"), NodeSet::from_ids(ids.clone()))
            .unwrap();
        for &id in &ids {
            store.put(id, point(id as i32, -(id as i32))).unwrap();
        }
        let mut reader = store.reader();
        for &id in ids.iter().rev().step_by(7).chain(ids.iter().step_by(11)) {
            assert_eq!(
                reader.get(id).unwrap(),
                Some(point(id as i32, -(id as i32)))
            );
        }
        assert_eq!(store.file_len(), 50_000 * 8);
    }

    #[test]
    fn discarding_the_store_removes_its_file_and_dropping_keeps_it() {
        let path = temp_path("store-discard.bin");
        drop(NodeStore::create(&path, NodeSet::from_ids([1])).unwrap());
        assert!(path.exists());
        NodeStore::open(&path, NodeSet::from_ids([1]))
            .unwrap()
            .discard()
            .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_reopened_store_keeps_its_records_and_rejects_a_different_set() {
        let path = temp_path("store-reopen.bin");
        let ids = [4, 8, 15];
        let store = NodeStore::create(&path, NodeSet::from_ids(ids)).unwrap();
        store.put(8, point(1, 2)).unwrap();
        store.sync().unwrap();
        drop(store);
        let again = NodeStore::open(&path, NodeSet::from_ids(ids)).unwrap();
        assert_eq!(again.reader().get(8).unwrap(), Some(point(1, 2)));
        assert!(NodeStore::open(&path, NodeSet::from_ids([1, 2])).is_err());
        assert!(NodeStore::open(&temp_path("store-absent.bin"), NodeSet::from_ids(ids)).is_err());
        again.discard().unwrap();
    }

    #[test]
    fn fixed_points_convert_to_degrees() {
        let p = point(81_234_567, -535_000_000).to_lonlat();
        assert!((p.lon - 8.123_456_7).abs() < 1e-12 && (p.lat + 53.5).abs() < 1e-12);
    }
}
