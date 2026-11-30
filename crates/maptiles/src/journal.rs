//! Append-only log of finished units of the tile phase.
//!
//! Each entry names the unit (a shard, or the coarse bucket) and lists the index records of
//! the tiles it contributed to the archive. After a crash the log, cut back to the length of
//! the last checkpoint, says which units are done and what the archive's index must contain,
//! without ever rewriting the (potentially huge) list.
//!
//! Entry layout (little-endian): unit level `u8`, x `u32`, y `u32`, record count `u32`,
//! then that many index records.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use mapdata::durable::truncate_to;

use crate::TileId;
use crate::error::ArchiveError;
use crate::format::{IndexRecord, RECORD_LEN};

const UNIT_LEN: usize = 9;
const ENTRY_HEADER_LEN: usize = UNIT_LEN + 4;

/// A finished unit and the tiles it wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct JournalEntry {
    pub unit: TileId,
    pub records: Vec<IndexRecord>,
}

pub struct Journal {
    file: File,
    len: u64,
}

impl Journal {
    /// Starts an empty journal, replacing any file at `path`.
    pub fn create(path: &Path) -> Result<Self, ArchiveError> {
        Ok(Self {
            file: File::create(path)?,
            len: 0,
        })
    }

    /// Reopens the journal for appending after cutting it back to `len` bytes, and returns
    /// the entries up to there.
    pub fn resume(path: &Path, len: u64) -> Result<(Self, Vec<JournalEntry>), ArchiveError> {
        truncate_to(path, len)?;
        let mut bytes = Vec::new();
        File::open(path)?.read_to_end(&mut bytes)?;
        let entries = parse(&bytes)?;
        let file = OpenOptions::new().append(true).open(path)?;
        Ok((Self { file, len }, entries))
    }

    /// Bytes written so far.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn append(&mut self, entry: &JournalEntry) -> Result<(), ArchiveError> {
        let count = u32::try_from(entry.records.len())
            .map_err(|_| ArchiveError::TileTooLarge(entry.records.len()))?;
        let mut bytes = Vec::with_capacity(ENTRY_HEADER_LEN + entry.records.len() * RECORD_LEN);
        bytes.push(entry.unit.level);
        bytes.extend_from_slice(&entry.unit.x.to_le_bytes());
        bytes.extend_from_slice(&entry.unit.y.to_le_bytes());
        bytes.extend_from_slice(&count.to_le_bytes());
        for record in &entry.records {
            bytes.extend_from_slice(&record.to_bytes());
        }
        self.file.write_all(&bytes)?;
        self.len += bytes.len() as u64;
        Ok(())
    }

    /// Makes everything appended so far durable.
    pub fn sync(&mut self) -> Result<(), ArchiveError> {
        Ok(self.file.sync_all()?)
    }
}

fn parse(mut bytes: &[u8]) -> Result<Vec<JournalEntry>, ArchiveError> {
    let corrupt = || ArchiveError::Corrupt("tile journal is damaged");
    let mut entries = Vec::new();
    while !bytes.is_empty() {
        let header = bytes.get(..ENTRY_HEADER_LEN).ok_or_else(corrupt)?;
        let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().expect("4 bytes"));
        let unit = TileId {
            level: header[0],
            x: word(1),
            y: word(5),
        };
        let count = word(UNIT_LEN) as usize;
        let body_end = count
            .checked_mul(RECORD_LEN)
            .and_then(|n| n.checked_add(ENTRY_HEADER_LEN))
            .ok_or_else(corrupt)?;
        let body = bytes.get(ENTRY_HEADER_LEN..body_end).ok_or_else(corrupt)?;
        let records = body
            .as_chunks::<RECORD_LEN>()
            .0
            .iter()
            .map(|chunk| IndexRecord::from_bytes(chunk.as_slice()))
            .collect::<Result<_, _>>()?;
        entries.push(JournalEntry { unit, records });
        bytes = &bytes[body_end..];
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use mapdata::feature::Bbox;

    use super::*;
    use crate::archive::TileEntry;

    fn path(name: &str) -> std::path::PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/journal");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn record(x: u32) -> IndexRecord {
        IndexRecord {
            id: TileId { level: 9, x, y: 3 },
            offset: 100 + u64::from(x),
            entry: TileEntry {
                bounds: Bbox {
                    min_lon: 1.0,
                    min_lat: 2.0,
                    max_lon: 3.0,
                    max_lat: 4.0,
                },
                feature_count: 5,
                stored_len: 6,
            },
        }
    }

    fn entry(unit_x: u32, records: u32) -> JournalEntry {
        JournalEntry {
            unit: TileId {
                level: 7,
                x: unit_x,
                y: 1,
            },
            records: (0..records).map(record).collect(),
        }
    }

    #[test]
    fn entries_survive_a_reopen_including_empty_ones() {
        let file = path("round-trip");
        let mut journal = Journal::create(&file).unwrap();
        let entries = [entry(1, 3), entry(2, 0), entry(3, 1)];
        for e in &entries {
            journal.append(e).unwrap();
        }
        journal.sync().unwrap();
        let (reopened, loaded) = Journal::resume(&file, journal.len()).unwrap();
        assert_eq!(loaded, entries);
        assert_eq!(reopened.len(), journal.len());
    }

    #[test]
    fn resume_cuts_off_entries_written_after_the_checkpoint() {
        let file = path("tail");
        let mut journal = Journal::create(&file).unwrap();
        journal.append(&entry(1, 2)).unwrap();
        let checkpoint = journal.len();
        journal.append(&entry(2, 2)).unwrap();
        let (mut reopened, loaded) = Journal::resume(&file, checkpoint).unwrap();
        assert_eq!(loaded, [entry(1, 2)]);
        reopened.append(&entry(9, 1)).unwrap();
        let (_, again) = Journal::resume(&file, reopened.len()).unwrap();
        assert_eq!(again, [entry(1, 2), entry(9, 1)]);
    }

    #[test]
    fn a_checkpoint_inside_an_entry_or_beyond_the_file_is_an_error() {
        let file = path("bad");
        let mut journal = Journal::create(&file).unwrap();
        journal.append(&entry(1, 2)).unwrap();
        assert!(Journal::resume(&file, journal.len() + 1).is_err());
        assert!(Journal::resume(&file, journal.len() - 1).is_err());
        assert!(Journal::resume(&file, 5).is_err());
    }
}
