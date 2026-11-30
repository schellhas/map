//! A set of OSM node ids that maps every member to its dense rank.
//!
//! Node ids reach ~13 billion, but extracts use only a sparse slice of that range. The id
//! space is cut into chunks of 2^16 ids, and a bitmap is allocated only for chunks that hold
//! at least one member. [`NodeSetBuilder`] is filled concurrently; [`NodeSetBuilder::freeze`]
//! adds the rank directory so [`NodeSet::rank`] runs in constant time.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

const CHUNK_BITS: u32 = 16;
const WORD_BITS: u32 = 6;
const WORDS_PER_CHUNK: usize = 1 << (CHUNK_BITS - WORD_BITS);
/// Words covered by one cumulative count of the rank directory.
const WORDS_PER_BLOCK: usize = 8;
const BLOCKS_PER_CHUNK: usize = WORDS_PER_CHUNK / WORDS_PER_BLOCK;
/// Ids must be below 2^36 (68 billion), five times the current OSM maximum.
const MAX_ID_BITS: u32 = 36;
const CHUNK_SLOTS: usize = 1 << (MAX_ID_BITS - CHUNK_BITS);

/// `(chunk slot, word index in chunk, bit in word)` of `id`, `None` outside the supported range.
fn locate(id: i64) -> Option<(usize, usize, u32)> {
    let id = u64::try_from(id).ok().filter(|id| id >> MAX_ID_BITS == 0)?;
    let slot = (id >> CHUNK_BITS) as usize;
    let word = ((id >> WORD_BITS) as usize) & (WORDS_PER_CHUNK - 1);
    Some((slot, word, (id & ((1 << WORD_BITS) - 1)) as u32))
}

/// Concurrent collector of node ids.
pub struct NodeSetBuilder {
    chunks: Box<[OnceLock<Box<[AtomicU64]>>]>,
}

impl Default for NodeSetBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeSetBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self {
            chunks: (0..CHUNK_SLOTS).map(|_| OnceLock::new()).collect(),
        }
    }

    /// Adds `id`; returns `false` (and ignores it) for ids outside `0..2^36`.
    #[must_use = "false means the id was outside the supported range"]
    pub fn insert(&self, id: i64) -> bool {
        let Some((slot, word, bit)) = locate(id) else {
            return false;
        };
        let words = self.chunks[slot]
            .get_or_init(|| (0..WORDS_PER_CHUNK).map(|_| AtomicU64::new(0)).collect());
        words[word].fetch_or(1 << bit, Ordering::Relaxed);
        true
    }

    /// Ends collection and builds the rank directory.
    #[must_use]
    pub fn freeze(self) -> NodeSet {
        let mut total = 0u64;
        let mut chunk_base = Vec::with_capacity(CHUNK_SLOTS);
        let chunks: Box<[Option<Chunk>]> = self
            .chunks
            .into_vec()
            .into_iter()
            .map(|cell| {
                chunk_base.push(total);
                let words = cell.into_inner()?;
                let chunk = Chunk::new(&words);
                total += chunk.count;
                Some(chunk)
            })
            .collect();
        NodeSet {
            chunks,
            chunk_base: chunk_base.into_boxed_slice(),
            len: total,
        }
    }
}

struct Chunk {
    words: Box<[u64]>,
    /// Members before each block of [`WORDS_PER_BLOCK`] words, within the chunk.
    block_prefix: Box<[u32]>,
    count: u64,
}

impl Chunk {
    fn new(atomic_words: &[AtomicU64]) -> Self {
        let words: Box<[u64]> = atomic_words
            .iter()
            .map(|w| w.load(Ordering::Relaxed))
            .collect();
        let mut running = 0u32;
        let block_prefix = words
            .chunks(WORDS_PER_BLOCK)
            .map(|block| {
                let before = running;
                running += block.iter().map(|w| w.count_ones()).sum::<u32>();
                before
            })
            .collect();
        Self {
            words,
            block_prefix,
            count: u64::from(running),
        }
    }
}

/// An immutable set of node ids with constant-time rank.
pub struct NodeSet {
    chunks: Box<[Option<Chunk>]>,
    chunk_base: Box<[u64]>,
    len: u64,
}

impl NodeSet {
    /// A set of exactly `ids`; mainly for tests and small inputs.
    pub fn from_ids(ids: impl IntoIterator<Item = i64>) -> Self {
        let builder = NodeSetBuilder::new();
        for id in ids {
            _ = builder.insert(id);
        }
        builder.freeze()
    }

    /// Number of members.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.len
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn contains(&self, id: i64) -> bool {
        self.rank(id).is_some()
    }

    /// Number of members smaller than `id` if `id` is a member (`0..len`, in id order).
    #[must_use]
    pub fn rank(&self, id: i64) -> Option<u64> {
        let (slot, word, bit) = locate(id)?;
        let chunk = self.chunks[slot].as_ref()?;
        if (chunk.words[word] >> bit) & 1 == 0 {
            return None;
        }
        let block_start = word - word % WORDS_PER_BLOCK;
        let whole_words: u32 = chunk.words[block_start..word]
            .iter()
            .map(|w| w.count_ones())
            .sum();
        let partial = (chunk.words[word] & ((1u64 << bit) - 1)).count_ones();
        Some(
            self.chunk_base[slot]
                + u64::from(chunk.block_prefix[word / WORDS_PER_BLOCK] + whole_words + partial),
        )
    }
}

const _: () = assert!(BLOCKS_PER_CHUNK * WORDS_PER_BLOCK == WORDS_PER_CHUNK);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_counts_smaller_members_across_chunks_and_blocks() {
        let ids = [3, 4, 70, 5_000, 65_535, 65_536, 1_000_000, 13_000_000_000];
        let set = NodeSet::from_ids(ids);
        assert_eq!(set.len(), ids.len() as u64);
        for (expected, id) in ids.iter().enumerate() {
            assert_eq!(set.rank(*id), Some(expected as u64), "id {id}");
        }
    }

    #[test]
    fn non_members_and_out_of_range_ids_have_no_rank() {
        let set = NodeSet::from_ids([10, 11]);
        for id in [0, 9, 12, 65_536, -5, i64::MAX, 1 << 36] {
            assert_eq!(set.rank(id), None, "id {id}");
            assert!(!set.contains(id));
        }
        assert!(set.contains(11));
    }

    #[test]
    fn largest_supported_id_works_and_larger_is_rejected() {
        let builder = NodeSetBuilder::new();
        assert!(builder.insert((1 << 36) - 1));
        assert!(!builder.insert(1 << 36));
        assert!(!builder.insert(-1));
        let set = builder.freeze();
        assert_eq!(set.rank((1 << 36) - 1), Some(0));
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn duplicates_count_once_and_empty_set_is_empty() {
        let set = NodeSet::from_ids([7, 7, 7]);
        assert_eq!(set.len(), 1);
        assert!(NodeSet::from_ids([]).is_empty());
    }

    #[test]
    fn dense_ranges_have_consecutive_ranks() {
        let set = NodeSet::from_ids(1000..5000);
        assert_eq!(set.rank(1000), Some(0));
        assert_eq!(set.rank(4999), Some(3999));
        assert_eq!(set.rank(3333), Some(2333));
    }

    #[test]
    fn concurrent_inserts_are_all_recorded() {
        let builder = NodeSetBuilder::new();
        std::thread::scope(|scope| {
            for t in 0..4 {
                let builder = &builder;
                scope.spawn(move || (0..1000).for_each(|i| _ = builder.insert(i * 4 + t)));
            }
        });
        assert_eq!(builder.freeze().len(), 4000);
    }
}
