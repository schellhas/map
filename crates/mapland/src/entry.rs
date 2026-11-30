//! Streams the `.shp` entry out of a zip archive without extracting it.
//!
//! The `zip` crate's entry reader borrows the archive, so it cannot be stored in an
//! iterator. The archive is therefore used only to locate the entry; its raw bytes
//! are then read from the file again and inflated here.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Take};
use std::path::Path;

use flate2::read::DeflateDecoder;
use zip::CompressionMethod;
use zip::ZipArchive;

use crate::LandError;

const SHAPEFILE_EXTENSION: &str = ".shp";

/// Decompressed bytes of an archive entry.
pub enum EntryReader {
    Stored(Take<File>),
    Deflated(DeflateDecoder<Take<File>>),
}

impl Read for EntryReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Stored(raw) => raw.read(buf),
            Self::Deflated(inflater) => inflater.read(buf),
        }
    }
}

/// Buffered reader over the first `.shp` entry of the zip file at `path`.
///
/// # Errors
/// I/O or zip failures, [`LandError::MissingShapefile`] without a `.shp` entry, and a zip
/// error for compression methods other than stored and deflate.
pub fn open_shapefile(path: &Path) -> Result<BufReader<EntryReader>, LandError> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(path)?))?;
    let index = find_shapefile(&archive).ok_or(LandError::MissingShapefile)?;
    let (data_start, compressed_size, method) = {
        let entry = archive.by_index_raw(index)?;
        (
            entry.data_start(),
            entry.compressed_size(),
            entry.compression(),
        )
    };
    let mut file = archive.into_inner().into_inner();
    file.seek(SeekFrom::Start(data_start))?;
    let raw = file.take(compressed_size);
    let reader = match method {
        CompressionMethod::Stored => EntryReader::Stored(raw),
        CompressionMethod::Deflated => EntryReader::Deflated(DeflateDecoder::new(raw)),
        _ => return Err(zip::result::ZipError::UnsupportedArchive("compression method").into()),
    };
    Ok(BufReader::with_capacity(1 << 20, reader))
}

fn find_shapefile<R: Read + Seek>(archive: &ZipArchive<R>) -> Option<usize> {
    archive.file_names().position(|name| {
        name.get(name.len().saturating_sub(SHAPEFILE_EXTENSION.len())..)
            .is_some_and(|ext| ext.eq_ignore_ascii_case(SHAPEFILE_EXTENSION))
    })
}
