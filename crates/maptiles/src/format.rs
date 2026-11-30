//! On-disk records of the `.mtiles` archive (all little-endian).
//!
//! ```text
//! header (64 bytes): magic, index_offset u64, tile_count u64, dataset bbox 4 x i32, zero padding
//! tile payloads, back to back
//! index (44 bytes per tile): level u8, 3 pad, x u32, y u32, offset u64,
//!                            stored_len u32, feature_count u32, tight bbox 4 x i32
//! ```

use mapdata::feature::Bbox;

use crate::TileId;
use crate::archive::TileEntry;
use crate::bytes::ByteReader;
use crate::error::ArchiveError;
use crate::quant::{dequantize_bbox, quantize_bbox_outward};

pub const MAGIC: &[u8; 8] = b"MTILES02";
pub const HEADER_LEN: usize = 64;
pub const RECORD_LEN: usize = 44;

const RECORD_PADDING: usize = 3;
const MAX_LON: f64 = 180.0;
const MAX_LAT: f64 = 90.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Header {
    pub index_offset: u64,
    pub tile_count: u64,
    pub bounds: Bbox,
}

impl Header {
    pub fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.index_offset.to_le_bytes());
        out.extend_from_slice(&self.tile_count.to_le_bytes());
        write_bbox(&mut out, &self.bounds);
        out.resize(HEADER_LEN, 0);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ArchiveError> {
        let mut reader = ByteReader::new(bytes);
        let magic: Vec<u8> = (0..MAGIC.len())
            .map(|_| reader.u8())
            .collect::<Result<_, _>>()?;
        if magic != MAGIC {
            return Err(ArchiveError::BadMagic);
        }
        let index_offset = reader.u64_le()?;
        let tile_count = reader.u64_le()?;
        let bounds = read_bbox(&mut reader)?;
        if !is_valid_bbox(&bounds) {
            return Err(ArchiveError::Corrupt("dataset bounds out of range"));
        }
        Ok(Self {
            index_offset,
            tile_count,
            bounds,
        })
    }
}

/// One index entry: where a tile's payload lives and what it contains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IndexRecord {
    pub id: TileId,
    pub offset: u64,
    pub entry: TileEntry,
}

impl IndexRecord {
    pub fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(RECORD_LEN);
        out.push(self.id.level);
        out.extend_from_slice(&[0; RECORD_PADDING]);
        out.extend_from_slice(&self.id.x.to_le_bytes());
        out.extend_from_slice(&self.id.y.to_le_bytes());
        out.extend_from_slice(&self.offset.to_le_bytes());
        out.extend_from_slice(&self.entry.stored_len.to_le_bytes());
        out.extend_from_slice(&self.entry.feature_count.to_le_bytes());
        write_bbox(&mut out, &self.entry.bounds);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ArchiveError> {
        let mut reader = ByteReader::new(bytes);
        let level = reader.u8()?;
        reader.skip(RECORD_PADDING)?;
        let id = TileId {
            level,
            x: reader.u32_le()?,
            y: reader.u32_le()?,
        };
        if !id.is_valid() {
            return Err(ArchiveError::Corrupt("tile id out of range"));
        }
        let offset = reader.u64_le()?;
        let stored_len = reader.u32_le()?;
        let feature_count = reader.u32_le()?;
        let bounds = read_bbox(&mut reader)?;
        if !is_valid_bbox(&bounds) {
            return Err(ArchiveError::Corrupt("tile bounds out of range"));
        }
        Ok(Self {
            id,
            offset,
            entry: TileEntry {
                bounds,
                feature_count,
                stored_len,
            },
        })
    }
}

fn write_bbox(out: &mut Vec<u8>, bounds: &Bbox) {
    for value in quantize_bbox_outward(bounds) {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

fn read_bbox(reader: &mut ByteReader) -> Result<Bbox, ArchiveError> {
    let mut values = [0i32; 4];
    for value in &mut values {
        *value = reader.i32_le()?;
    }
    Ok(dequantize_bbox(values))
}

fn is_valid_bbox(b: &Bbox) -> bool {
    b.min_lon <= b.max_lon
        && b.min_lat <= b.max_lat
        && b.min_lon >= -MAX_LON
        && b.max_lon <= MAX_LON
        && b.min_lat >= -MAX_LAT
        && b.max_lat <= MAX_LAT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Bbox {
        Bbox {
            min_lon: -10.5,
            min_lat: 20.25,
            max_lon: 30.0,
            max_lat: 40.125,
        }
    }

    #[test]
    fn header_round_trips_and_has_fixed_size() {
        let header = Header {
            index_offset: 12_345,
            tile_count: 7,
            bounds: bounds(),
        };
        let bytes = header.to_bytes();
        assert_eq!(bytes.len(), HEADER_LEN);
        assert_eq!(&bytes[..8], MAGIC);
        assert_eq!(Header::from_bytes(&bytes).unwrap(), header);
    }

    #[test]
    fn header_rejects_bad_magic_and_bounds() {
        let mut bytes = Header {
            index_offset: 64,
            tile_count: 0,
            bounds: bounds(),
        }
        .to_bytes();
        bytes[0] = b'X';
        assert!(matches!(
            Header::from_bytes(&bytes),
            Err(ArchiveError::BadMagic)
        ));

        let inverted = Bbox {
            min_lon: 5.0,
            min_lat: 0.0,
            max_lon: 1.0,
            max_lat: 1.0,
        };
        let bytes = Header {
            index_offset: 64,
            tile_count: 0,
            bounds: inverted,
        }
        .to_bytes();
        assert!(matches!(
            Header::from_bytes(&bytes),
            Err(ArchiveError::Corrupt(_))
        ));
        assert!(Header::from_bytes(&bytes[..10]).is_err());
    }

    #[test]
    fn record_round_trips_with_44_bytes() {
        let record = IndexRecord {
            id: TileId {
                level: 9,
                x: 700,
                y: 300,
            },
            offset: 1 << 40,
            entry: TileEntry {
                bounds: bounds(),
                feature_count: 17,
                stored_len: 4096,
            },
        };
        let bytes = record.to_bytes();
        assert_eq!(bytes.len(), RECORD_LEN);
        assert_eq!(IndexRecord::from_bytes(&bytes).unwrap(), record);
    }

    #[test]
    fn record_rejects_invalid_ids() {
        let record = IndexRecord {
            id: TileId {
                level: 2,
                x: 99,
                y: 0,
            },
            offset: 64,
            entry: TileEntry {
                bounds: bounds(),
                feature_count: 1,
                stored_len: 1,
            },
        };
        assert!(matches!(
            IndexRecord::from_bytes(&record.to_bytes()),
            Err(ArchiveError::Corrupt(_))
        ));
    }
}
