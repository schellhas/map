//! Parallel, order-independent processing of the blocks of a PBF file.
//!
//! A PBF file is a sequence of independently compressed blocks. One thread reads them, worker
//! threads decompress and process them, and the calling thread folds the results together in
//! whatever order they finish. [`BlockIndex`] remembers which blocks hold nodes, ways or
//! relations, so later passes can seek straight to the blocks they need.

use std::io;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use osmpbf::{Blob, BlobReader, BlobType, ByteOffset, PrimitiveBlock};

use crate::reader::ReadError;

const INDEX_ENTRY_LEN: usize = 9;

/// Which element types a block contains (a set, since mixed blocks exist).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockKinds(u8);

impl BlockKinds {
    pub const NODES: Self = Self(1);
    pub const WAYS: Self = Self(2);
    pub const RELATIONS: Self = Self(4);

    #[must_use]
    pub fn bits(self) -> u8 {
        self.0
    }

    #[must_use]
    pub fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// The element types present in `block`.
    #[must_use]
    pub fn of(block: &PrimitiveBlock) -> Self {
        block.groups().fold(Self::default(), |kinds, group| {
            let mut kinds = kinds;
            if group.nodes().next().is_some() || group.dense_nodes().len() > 0 {
                kinds = kinds.union(Self::NODES);
            }
            if group.ways().next().is_some() {
                kinds = kinds.union(Self::WAYS);
            }
            if group.relations().next().is_some() {
                kinds = kinds.union(Self::RELATIONS);
            }
            kinds
        })
    }
}

/// Byte offsets of the data blocks of a file, with their contents.
#[derive(Clone, Debug, Default)]
pub struct BlockIndex {
    blocks: Vec<(u64, BlockKinds)>,
}

impl BlockIndex {
    pub fn push(&mut self, offset: u64, kinds: BlockKinds) {
        self.blocks.push((offset, kinds));
    }

    /// Offsets of the blocks that contain any of `wanted`, in file order.
    #[must_use]
    pub fn offsets(&self, wanted: BlockKinds) -> Vec<u64> {
        let mut blocks: Vec<_> = self
            .blocks
            .iter()
            .filter(|(_, kinds)| kinds.intersects(wanted))
            .map(|&(offset, _)| offset)
            .collect();
        blocks.sort_unstable();
        blocks
    }

    /// Serialised form: block count, then `offset u64, kinds u8` per block (little-endian).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.blocks.len() * INDEX_ENTRY_LEN);
        out.extend_from_slice(&(self.blocks.len() as u64).to_le_bytes());
        for &(offset, kinds) in &self.blocks {
            out.extend_from_slice(&offset.to_le_bytes());
            out.push(kinds.bits());
        }
        out
    }

    /// Parses [`to_bytes`](Self::to_bytes) output.
    ///
    /// # Errors
    /// [`io::ErrorKind::InvalidData`] if the length does not match the block count.
    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        let corrupt = || io::Error::new(io::ErrorKind::InvalidData, "corrupt block index");
        let (count, rest) = bytes.split_at_checked(8).ok_or_else(corrupt)?;
        let count = usize::try_from(u64::from_le_bytes(count.try_into().map_err(|_| corrupt())?))
            .map_err(|_| corrupt())?;
        if rest.len() != count.checked_mul(INDEX_ENTRY_LEN).ok_or_else(corrupt)? {
            return Err(corrupt());
        }
        let blocks = rest
            .as_chunks::<INDEX_ENTRY_LEN>()
            .0
            .iter()
            .map(|&[a, b, c, d, e, f, g, h, kinds]| {
                (
                    u64::from_le_bytes([a, b, c, d, e, f, g, h]),
                    BlockKinds::from_bits(kinds),
                )
            })
            .collect();
        Ok(Self { blocks })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

/// Which blocks of the file to visit.
#[derive(Clone, Copy, Debug)]
pub enum Blocks<'a> {
    /// Every data block, in file order.
    All,
    /// The blocks at these offsets (see [`BlockIndex::offsets`]).
    At(&'a [u64]),
}

/// Runs `work` on the blocks of `path` with `workers` threads and passes every result,
/// tagged with the block's byte offset, to `consume` on the calling thread.
///
/// Results arrive in no particular order. `make_state` creates one scratch value per worker.
/// The first error from reading, `work` or `consume` stops everything and is returned.
///
/// # Errors
/// Read errors, or the first error of `work` or `consume`.
pub fn par_blocks<S, T, E>(
    path: &std::path::Path,
    blocks: Blocks<'_>,
    workers: usize,
    make_state: impl Fn() -> S + Sync,
    work: impl Fn(&mut S, &PrimitiveBlock) -> Result<T, E> + Sync,
    mut consume: impl FnMut(u64, T) -> Result<(), E>,
) -> Result<(), E>
where
    T: Send,
    E: From<ReadError> + Send,
{
    let workers = workers.max(1);
    let (blob_tx, blob_rx) = sync_channel::<Blob>(workers * 2);
    let blob_rx = Arc::new(Mutex::new(blob_rx));
    let (result_tx, result_rx) = sync_channel::<Result<(u64, T), E>>(workers * 2);

    thread::scope(|scope| {
        let reader = scope.spawn(move || feed_blobs(path, blocks, &blob_tx).map_err(E::from));
        for _ in 0..workers {
            let result_tx = result_tx.clone();
            let blob_rx = Arc::clone(&blob_rx);
            let (make_state, work) = (&make_state, &work);
            scope.spawn(move || {
                let mut state = make_state();
                loop {
                    let received = blob_rx
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .recv();
                    let Ok(blob) = received else { break };
                    let offset = blob.offset().map_or(0, |o| o.0);
                    let result = blob
                        .to_primitiveblock()
                        .map_err(|e| E::from(ReadError::from(e)))
                        .and_then(|block| work(&mut state, &block))
                        .map(|value| (offset, value));
                    if result_tx.send(result).is_err() {
                        break;
                    }
                }
            });
        }
        drop((result_tx, blob_rx));

        let mut outcome = Ok(());
        for result in &result_rx {
            if let Err(error) = result.and_then(|(offset, value)| consume(offset, value)) {
                outcome = Err(error);
                break;
            }
        }
        // Closing the receivers lets blocked workers and the reader finish early.
        drop(result_rx);
        let read = reader
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        outcome.and(read)
    })
}

/// Sends the wanted data blobs to the workers; stops quietly when they hang up.
fn feed_blobs(
    path: &std::path::Path,
    blocks: Blocks<'_>,
    out: &std::sync::mpsc::SyncSender<Blob>,
) -> Result<(), ReadError> {
    let mut reader = BlobReader::seekable_from_path(path)?;
    let send = |blob: Blob| out.send(blob).is_ok();
    match blocks {
        Blocks::All => {
            for blob in reader {
                let blob = blob?;
                if matches!(blob.get_type(), BlobType::OsmData) && !send(blob) {
                    break;
                }
            }
        }
        Blocks::At(offsets) => {
            for &offset in offsets {
                if !send(reader.blob_from_offset(ByteOffset(offset))?) {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Scans the whole file once, letting `work` inspect every block, and records what each
/// block contains. `consume` also learns the byte offset of the block, which tells how far
/// the scan is.
///
/// # Errors
/// Read errors, or the first error of `work` or `consume`.
pub fn scan_and_index<T, E>(
    path: &std::path::Path,
    workers: usize,
    work: impl Fn(&PrimitiveBlock) -> Result<T, E> + Sync,
    mut consume: impl FnMut(u64, T) -> Result<(), E>,
) -> Result<BlockIndex, E>
where
    T: Send,
    E: From<ReadError> + Send,
{
    let mut index = BlockIndex::default();
    par_blocks(
        path,
        Blocks::All,
        workers,
        || (),
        |(), block| work(block).map(|value| (BlockKinds::of(block), value)),
        |offset, (kinds, value)| {
            index.push(offset, kinds);
            consume(offset, value)
        },
    )?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_combine_and_intersect() {
        let both = BlockKinds::NODES.union(BlockKinds::WAYS);
        assert!(both.intersects(BlockKinds::WAYS));
        assert!(!both.intersects(BlockKinds::RELATIONS));
        assert!(!BlockKinds::default().intersects(both));
    }

    #[test]
    fn index_round_trips_and_rejects_damaged_bytes() {
        let mut index = BlockIndex::default();
        index.push(7, BlockKinds::NODES);
        index.push(99, BlockKinds::WAYS.union(BlockKinds::RELATIONS));
        let bytes = index.to_bytes();
        let back = BlockIndex::from_bytes(&bytes).unwrap();
        assert_eq!(back.offsets(BlockKinds::WAYS), [99]);
        assert_eq!(back.offsets(BlockKinds::NODES), [7]);
        assert!(BlockIndex::from_bytes(&bytes[..bytes.len() - 1]).is_err());
        assert!(BlockIndex::from_bytes(&[1, 2]).is_err());
        assert_eq!(
            BlockIndex::from_bytes(&BlockIndex::default().to_bytes())
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn index_selects_blocks_by_kind_in_file_order() {
        let mut index = BlockIndex::default();
        index.push(300, BlockKinds::WAYS);
        index.push(100, BlockKinds::NODES);
        index.push(200, BlockKinds::NODES.union(BlockKinds::WAYS));
        assert_eq!(index.offsets(BlockKinds::WAYS), [200, 300]);
        assert_eq!(index.offsets(BlockKinds::NODES), [100, 200]);
        assert_eq!(index.offsets(BlockKinds::RELATIONS), Vec::<u64>::new());
        assert_eq!(index.len(), 3);
    }
}
