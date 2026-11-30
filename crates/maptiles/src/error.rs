//! Error types of the codec and the archive.

use std::io;

use thiserror::Error;

use crate::TileId;

/// A tile payload could not be decoded.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CodecError {
    #[error("unexpected end of data")]
    Truncated,
    #[error("varint does not fit in 64 bits")]
    VarintOverflow,
    #[error("unknown {what} code {value}")]
    UnknownCode { what: &'static str, value: u64 },
    #[error("value out of range: {0}")]
    OutOfRange(&'static str),
    #[error("a name is not valid UTF-8")]
    InvalidText,
    #[error("decompressed size {0} exceeds the limit")]
    TooLarge(usize),
    #[error("lz4 decompression failed: {0}")]
    Decompress(String),
    #[error("{0} trailing bytes after the last feature")]
    TrailingBytes(usize),
}

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("i/o error: {0}")]
    Io(#[from] io::Error),
    #[error("not an mtiles archive (bad magic)")]
    BadMagic,
    #[error("corrupt archive: {0}")]
    Corrupt(&'static str),
    #[error("corrupt tile: {0}")]
    Codec(#[from] CodecError),
    #[error("tile {0:?} is not in the archive")]
    MissingTile(TileId),
    #[error("tile payload of {0} bytes does not fit the archive format")]
    TileTooLarge(usize),
}
