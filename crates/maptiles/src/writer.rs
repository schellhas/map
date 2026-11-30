//! Writing an `.mtiles` archive.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use mapdata::durable::truncate_to;
use mapdata::feature::{Bbox, Feature};

use crate::archive::TileEntry;
use crate::error::ArchiveError;
use crate::format::{HEADER_LEN, Header, IndexRecord, RECORD_LEN};
use crate::{TileId, codec};

/// Summary of a written archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildStats {
    pub tiles: usize,
    pub features_stored: usize,
    pub bytes: u64,
}

/// A tile that is serialised and ready to be appended to an archive.
///
/// Encoding is the expensive part of writing, so it is a separate step that worker threads
/// can run before handing the result to the single [`ArchiveWriter`].
pub struct EncodedTile {
    id: TileId,
    payload: Vec<u8>,
    entry: TileEntry,
}

impl EncodedTile {
    /// Serialise `features` as the content of tile `id`.
    ///
    /// # Errors
    /// [`ArchiveError::TileTooLarge`] if the payload or the feature count exceeds the format.
    pub fn encode(id: TileId, features: &[Feature]) -> Result<Self, ArchiveError> {
        let payload = codec::encode_tile(id, features);
        let stored_len =
            u32::try_from(payload.len()).map_err(|_| ArchiveError::TileTooLarge(payload.len()))?;
        let feature_count = u32::try_from(features.len())
            .map_err(|_| ArchiveError::TileTooLarge(features.len()))?;
        Ok(Self {
            id,
            payload,
            entry: TileEntry {
                bounds: tight_bounds(features).unwrap_or_else(|| id.bounds()),
                feature_count,
                stored_len,
            },
        })
    }

    #[must_use]
    pub fn id(&self) -> TileId {
        self.id
    }
}

/// Appends tiles to a new archive, in any order, and finishes it with index and header.
pub struct ArchiveWriter {
    out: BufWriter<File>,
    offset: u64,
    records: Vec<IndexRecord>,
    features_stored: usize,
}

impl ArchiveWriter {
    /// Create (or truncate) the archive at `path` and reserve room for the header.
    ///
    /// # Errors
    /// I/O failures.
    pub fn create(path: &Path) -> Result<Self, ArchiveError> {
        let mut out = BufWriter::new(File::create(path)?);
        out.write_all(&[0; HEADER_LEN])?;
        Ok(Self {
            out,
            offset: HEADER_LEN as u64,
            records: Vec::new(),
            features_stored: 0,
        })
    }

    /// Continue an archive that was cut at a checkpoint: the file is truncated to `data_len`
    /// (header and tile payloads written until then) and `records` are the index entries of
    /// the tiles it holds.
    ///
    /// # Errors
    /// I/O failures, or an archive shorter than `data_len`.
    pub fn resume(
        path: &Path,
        data_len: u64,
        records: Vec<IndexRecord>,
    ) -> Result<Self, ArchiveError> {
        truncate_to(path, data_len)?;
        let mut file = OpenOptions::new().write(true).open(path)?;
        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            out: BufWriter::new(file),
            offset: data_len,
            features_stored: records.iter().map(|r| r.entry.feature_count as usize).sum(),
            records,
        })
    }

    /// Append one tile; returns the index record that describes it.
    ///
    /// # Errors
    /// I/O failures.
    pub fn push(&mut self, tile: &EncodedTile) -> Result<IndexRecord, ArchiveError> {
        self.out.write_all(&tile.payload)?;
        let record = IndexRecord {
            id: tile.id,
            offset: self.offset,
            entry: tile.entry,
        };
        self.records.push(record);
        self.offset += u64::from(tile.entry.stored_len);
        self.features_stored += tile.entry.feature_count as usize;
        Ok(record)
    }

    /// Writes buffered tiles to the file and makes them durable.
    ///
    /// # Errors
    /// I/O failures.
    pub fn sync(&mut self) -> Result<(), ArchiveError> {
        self.out.flush()?;
        Ok(self.out.get_ref().sync_all()?)
    }

    /// Bytes of header and tile payloads pushed so far (the length [`resume`](Self::resume)
    /// needs after a [`sync`](Self::sync)).
    #[must_use]
    pub fn data_len(&self) -> u64 {
        self.offset
    }

    /// Number of tiles written so far.
    #[must_use]
    pub fn tile_count(&self) -> usize {
        self.records.len()
    }

    /// Write the index (sorted by tile id) and the final header.
    ///
    /// # Errors
    /// I/O failures, or [`ArchiveError::Corrupt`] if a tile id was pushed twice.
    pub fn finish(mut self, bounds: Bbox) -> Result<BuildStats, ArchiveError> {
        self.records.sort_unstable_by_key(|record| record.id);
        if self.records.windows(2).any(|pair| pair[0].id == pair[1].id) {
            return Err(ArchiveError::Corrupt("tile written twice"));
        }
        for record in &self.records {
            self.out.write_all(&record.to_bytes())?;
        }
        let header = Header {
            index_offset: self.offset,
            tile_count: self.records.len() as u64,
            bounds,
        };
        self.out.seek(SeekFrom::Start(0))?;
        self.out.write_all(&header.to_bytes())?;
        self.out.flush()?;
        Ok(BuildStats {
            tiles: self.records.len(),
            features_stored: self.features_stored,
            bytes: self.offset + (self.records.len() * RECORD_LEN) as u64,
        })
    }
}

/// Write `tiles` to `path`: placeholder header, payloads, index, final header.
pub fn write_archive(
    path: &Path,
    bounds: Bbox,
    tiles: &BTreeMap<TileId, Vec<Feature>>,
) -> Result<BuildStats, ArchiveError> {
    let mut writer = ArchiveWriter::create(path)?;
    for (&id, features) in tiles {
        writer.push(&EncodedTile::encode(id, features)?)?;
    }
    writer.finish(bounds)
}

fn tight_bounds(features: &[Feature]) -> Option<Bbox> {
    features
        .iter()
        .filter_map(Feature::bbox)
        .reduce(|a, b| a.union(&b))
}

#[cfg(test)]
mod tests {
    use mapdata::feature::{Geometry, Kind, LonLat};

    use super::*;
    use crate::Archive;

    fn line(a: (f64, f64), b: (f64, f64)) -> Feature {
        Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(vec![
                LonLat { lon: a.0, lat: a.1 },
                LonLat { lon: b.0, lat: b.1 },
            ]),
            names: None,
        }
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn tile(level: u8, x: u32, y: u32) -> TileId {
        TileId { level, x, y }
    }

    #[test]
    fn tight_bounds_unions_feature_boxes() {
        let bounds =
            tight_bounds(&[line((0.0, 1.0), (2.0, 3.0)), line((-1.0, 0.0), (1.0, 5.0))]).unwrap();
        assert_eq!(
            (
                bounds.min_lon,
                bounds.min_lat,
                bounds.max_lon,
                bounds.max_lat
            ),
            (-1.0, 0.0, 2.0, 5.0)
        );
        assert_eq!(tight_bounds(&[]), None);
    }

    #[test]
    fn tiles_pushed_out_of_order_end_up_sorted_and_readable() {
        let path = temp_path("writer-unordered.mtiles");
        let ids = [tile(3, 5, 2), tile(1, 0, 1), tile(3, 1, 1), tile(0, 1, 0)];
        let mut writer = ArchiveWriter::create(&path).unwrap();
        for id in ids {
            let center = id.center();
            let feature = line((center.lon, center.lat), (center.lon + 0.1, center.lat));
            writer
                .push(&EncodedTile::encode(id, &[feature]).unwrap())
                .unwrap();
        }
        assert_eq!(writer.tile_count(), 4);
        let stats = writer.finish(tile(0, 0, 0).bounds()).unwrap();
        assert_eq!((stats.tiles, stats.features_stored), (4, 4));

        let archive = Archive::open(&path).unwrap();
        assert_eq!(archive.tile_count(), 4);
        for id in ids {
            assert_eq!(archive.read_tile(id).unwrap().len(), 1, "{id:?}");
        }
        assert_eq!(std::fs::metadata(&path).unwrap().len(), stats.bytes);
    }

    #[test]
    fn a_synced_archive_resumes_after_garbage_and_finishes_like_an_uninterrupted_one() {
        let ids = [tile(3, 5, 2), tile(1, 0, 1), tile(3, 1, 1), tile(0, 1, 0)];
        let encode = |id: TileId| {
            let c = id.center();
            EncodedTile::encode(id, &[line((c.lon, c.lat), (c.lon + 0.1, c.lat))]).unwrap()
        };
        let reference = temp_path("writer-reference.mtiles");
        let mut whole = ArchiveWriter::create(&reference).unwrap();
        for &id in &ids {
            whole.push(&encode(id)).unwrap();
        }
        whole.finish(tile(0, 0, 0).bounds()).unwrap();

        let path = temp_path("writer-resume.mtiles");
        let mut writer = ArchiveWriter::create(&path).unwrap();
        let kept: Vec<_> = ids[..2]
            .iter()
            .map(|&id| writer.push(&encode(id)).unwrap())
            .collect();
        writer.sync().unwrap();
        let checkpoint = writer.data_len();
        // an unfinished unit: more payload, then a torn write
        writer.push(&encode(ids[2])).unwrap();
        writer.sync().unwrap();
        drop(writer);
        let tail = OpenOptions::new().append(true).open(&path).unwrap();
        (&tail).write_all(b"torn").unwrap();

        let mut resumed = ArchiveWriter::resume(&path, checkpoint, kept).unwrap();
        ids[2..]
            .iter()
            .for_each(|&id| _ = resumed.push(&encode(id)).unwrap());
        resumed.finish(tile(0, 0, 0).bounds()).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            std::fs::read(&reference).unwrap(),
            "same tiles in the same order give the same bytes"
        );
    }

    #[test]
    fn resuming_an_archive_shorter_than_the_checkpoint_is_an_error() {
        let path = temp_path("writer-resume-short.mtiles");
        let writer = ArchiveWriter::create(&path).unwrap();
        let len = writer.data_len();
        drop(writer);
        assert!(ArchiveWriter::resume(&path, len + 1, Vec::new()).is_err());
    }

    #[test]
    fn writing_a_tile_twice_is_rejected() {
        let path = temp_path("writer-duplicate.mtiles");
        let mut writer = ArchiveWriter::create(&path).unwrap();
        for _ in 0..2 {
            let encoded = EncodedTile::encode(tile(2, 1, 1), &[line((0.0, 0.0), (1.0, 1.0))]);
            writer.push(&encoded.unwrap()).unwrap();
        }
        let result = writer.finish(tile(0, 0, 0).bounds());
        assert!(matches!(result, Err(ArchiveError::Corrupt(_))));
    }

    #[test]
    fn an_empty_archive_is_valid() {
        let path = temp_path("writer-empty.mtiles");
        let stats = ArchiveWriter::create(&path)
            .unwrap()
            .finish(tile(0, 0, 0).bounds())
            .unwrap();
        assert_eq!(stats.tiles, 0);
        assert_eq!(Archive::open(&path).unwrap().tile_count(), 0);
    }
}
