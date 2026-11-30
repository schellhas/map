//! Read access to an `.mtiles` archive.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use mapdata::feature::{Bbox, Feature};

use crate::error::ArchiveError;
use crate::format::{HEADER_LEN, Header, IndexRecord, RECORD_LEN};
use crate::positional::read_exact_at;
use crate::{TileId, codec};

/// What the index knows about a tile without reading it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileEntry {
    /// Tight bounds of the tile's data (not the nominal cell).
    pub bounds: Bbox,
    pub feature_count: u32,
    pub stored_len: u32,
}

/// An opened archive. Reads are positional, so it can be shared across threads.
pub struct Archive {
    file: File,
    bounds: Bbox,
    index: HashMap<TileId, (u64, TileEntry)>,
}

impl Archive {
    /// Open `path` and load its index.
    ///
    /// # Errors
    /// I/O failures, a wrong magic, or an inconsistent header or index.
    pub fn open(path: &Path) -> Result<Archive, ArchiveError> {
        let file = File::open(path)?;
        let file_len = file.metadata()?.len();
        if file_len < HEADER_LEN as u64 {
            return Err(ArchiveError::Corrupt("file shorter than the header"));
        }
        let mut header_bytes = vec![0; HEADER_LEN];
        read_exact_at(&file, &mut header_bytes, 0)?;
        let header = Header::from_bytes(&header_bytes)?;
        let index = read_index(&file, &header, file_len)?;
        Ok(Archive {
            file,
            bounds: header.bounds,
            index,
        })
    }

    /// Bounds of the whole dataset.
    #[must_use]
    pub fn bounds(&self) -> Bbox {
        self.bounds
    }

    #[must_use]
    pub fn tile_count(&self) -> usize {
        self.index.len()
    }

    /// Ids of all tiles in the archive, in no particular order.
    pub fn tile_ids(&self) -> impl Iterator<Item = TileId> + '_ {
        self.index.keys().copied()
    }

    #[must_use]
    pub fn entry(&self, id: TileId) -> Option<&TileEntry> {
        self.index.get(&id).map(|(_, entry)| entry)
    }

    /// Read and decode all features of one tile.
    ///
    /// # Errors
    /// The tile is not in the archive, the read fails, or the payload is corrupt.
    pub fn read_tile(&self, id: TileId) -> Result<Vec<Feature>, ArchiveError> {
        let &(offset, entry) = self.index.get(&id).ok_or(ArchiveError::MissingTile(id))?;
        let mut payload = vec![0; entry.stored_len as usize];
        read_exact_at(&self.file, &mut payload, offset)?;
        let features = codec::decode_tile(id, &payload)?;
        if features.len() != entry.feature_count as usize {
            return Err(ArchiveError::Corrupt(
                "feature count differs from the index",
            ));
        }
        Ok(features)
    }
}

fn read_index(
    file: &File,
    header: &Header,
    file_len: u64,
) -> Result<HashMap<TileId, (u64, TileEntry)>, ArchiveError> {
    let corrupt = ArchiveError::Corrupt("index lies outside the file");
    let index_len = header
        .tile_count
        .checked_mul(RECORD_LEN as u64)
        .ok_or(ArchiveError::Corrupt("tile count overflow"))?;
    let index_end = header
        .index_offset
        .checked_add(index_len)
        .ok_or(ArchiveError::Corrupt("index offset overflow"))?;
    if header.index_offset < HEADER_LEN as u64 || index_end > file_len {
        return Err(corrupt);
    }
    // The bounds check above keeps this allocation within the file size.
    let mut raw = vec![0; index_len as usize];
    read_exact_at(file, &mut raw, header.index_offset)?;

    let mut index = HashMap::with_capacity(raw.len() / RECORD_LEN);
    for chunk in raw.as_chunks::<RECORD_LEN>().0 {
        let record = IndexRecord::from_bytes(chunk.as_slice())?;
        let payload_end = record
            .offset
            .checked_add(u64::from(record.entry.stored_len));
        if record.offset < HEADER_LEN as u64
            || payload_end.is_none_or(|end| end > header.index_offset)
        {
            return Err(ArchiveError::Corrupt(
                "tile payload lies outside the data region",
            ));
        }
        if index
            .insert(record.id, (record.offset, record.entry))
            .is_some()
        {
            return Err(ArchiveError::Corrupt("duplicate tile in index"));
        }
    }
    Ok(index)
}
