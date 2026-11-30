//! Streaming reader of the land-polygon shapefile inside its zip archive.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;

use mapdata::feature::Feature;
use shapefile::header::Header;
use shapefile::{ReadableShape, Shape, ShapeType};

use crate::LandError;
use crate::entry::{EntryReader, open_shapefile};
use crate::rings::land_features;

/// Size of a record header: record number and content length, both big endian `i32`.
const RECORD_HEADER_BYTES: u64 = 8;
const SHAPEFILE_HEADER_BYTES: u64 = 100;
/// Content lengths are counted in 16-bit words.
const BYTES_PER_WORD: u64 = 2;

type Source = std::io::BufReader<EntryReader>;

/// Iterates over the land pieces of `land-polygons-split-4326.zip` in file order.
///
/// Records are decoded one at a time straight from the compressed archive, so memory use
/// stays constant regardless of the dataset size. After the first error the iterator ends.
pub struct LandReader {
    source: Source,
    unread_bytes: u64,
    pending: VecDeque<Feature>,
    failed: bool,
}

impl LandReader {
    /// Opens the zip archive at `zip_path` and validates the shapefile header.
    ///
    /// # Errors
    /// I/O, zip or shapefile failures, [`LandError::MissingShapefile`] when the archive has no
    /// `.shp` entry and [`LandError::UnexpectedShape`] when it does not hold polygons.
    pub fn open(zip_path: &Path) -> Result<Self, LandError> {
        let mut source = open_shapefile(zip_path)?;
        let header = Header::read_from(&mut source)?;
        // A file without any record declares itself as a null shapefile.
        if !matches!(header.shape_type, ShapeType::Polygon | ShapeType::NullShape) {
            return Err(LandError::UnexpectedShape(header.shape_type));
        }
        let file_bytes = u64::try_from(header.file_length).unwrap_or(0) * BYTES_PER_WORD;
        Ok(Self {
            source,
            unread_bytes: file_bytes.saturating_sub(SHAPEFILE_HEADER_BYTES),
            pending: VecDeque::new(),
            failed: false,
        })
    }

    /// Reads the next record and queues its features; `false` at the end of the file.
    fn read_record(&mut self) -> Result<bool, LandError> {
        if self.unread_bytes == 0 {
            return Ok(false);
        }
        let content_bytes = self.read_record_header()?;
        match Shape::read_from(&mut self.source, content_bytes)? {
            Shape::Polygon(record) => self.pending.extend(land_features(&record)),
            Shape::NullShape => {}
            other => return Err(LandError::UnexpectedShape(other.shapetype())),
        }
        Ok(true)
    }

    /// Consumes a record header and returns the content size in bytes.
    fn read_record_header(&mut self) -> Result<i32, LandError> {
        let mut header = [0_u8; RECORD_HEADER_BYTES as usize];
        self.source.read_exact(&mut header)?;
        let words = i32::from_be_bytes([header[4], header[5], header[6], header[7]]);
        let content_bytes = u64::try_from(words)
            .ok()
            .and_then(|words| words.checked_mul(BYTES_PER_WORD))
            .and_then(|bytes| i32::try_from(bytes).ok())
            .ok_or(shapefile::Error::InvalidShapeRecordSize)?;
        let record_bytes = RECORD_HEADER_BYTES + u64::from(content_bytes.unsigned_abs());
        self.unread_bytes = self
            .unread_bytes
            .checked_sub(record_bytes)
            .ok_or(shapefile::Error::InvalidShapeRecordSize)?;
        Ok(content_bytes)
    }
}

impl Iterator for LandReader {
    type Item = Result<Feature, LandError>;

    fn next(&mut self) -> Option<Self::Item> {
        while self.pending.is_empty() && !self.failed {
            match self.read_record() {
                Ok(true) => {}
                Ok(false) => return None,
                Err(error) => {
                    self.failed = true;
                    return Some(Err(error));
                }
            }
        }
        self.pending.pop_front().map(Ok)
    }
}

#[cfg(test)]
mod tests {
    use mapdata::feature::{Geometry, Kind, LonLat, Polygon};
    use shapefile::{PolygonRing, Polyline};
    use zip::CompressionMethod;

    use super::*;
    use crate::fixtures::{point, polygon, shp_bytes, square, write_zip, zip_with_shp};

    fn read_all(path: &Path) -> Vec<Polygon> {
        LandReader::open(path)
            .expect("open")
            .map(|feature| {
                let feature = feature.expect("record");
                assert_eq!(feature.kind, Kind::Land);
                match feature.geometry {
                    Geometry::Area(polygon) => polygon,
                    Geometry::Line(_) | Geometry::Point(_) => panic!("land must be an area"),
                }
            })
            .collect()
    }

    fn first_error(path: &Path) -> LandError {
        let mut reader = match LandReader::open(path) {
            Ok(reader) => reader,
            Err(error) => return error,
        };
        reader
            .find_map(Result::err)
            .expect("the archive should fail")
    }

    #[test]
    fn outer_ring_without_closing_point() {
        let record = polygon(vec![PolygonRing::Outer(square(10.0, 50.0, 1.0))]);
        let path = zip_with_shp("outer_only", &shp_bytes(&[record]));
        let polygons = read_all(&path);
        assert_eq!(polygons.len(), 1);
        assert_eq!(polygons[0].outer.len(), 4);
        assert_eq!(polygons[0].holes, Vec::<Vec<LonLat>>::new());
        assert!(polygons[0].outer.contains(&LonLat {
            lon: 11.0,
            lat: 51.0
        }));
    }

    #[test]
    fn hole_belongs_to_its_outer_ring() {
        let record = polygon(vec![
            PolygonRing::Outer(square(0.0, 0.0, 10.0)),
            PolygonRing::Inner(square(4.0, 4.0, 2.0)),
        ]);
        let path = zip_with_shp("with_hole", &shp_bytes(&[record]));
        let polygons = read_all(&path);
        assert_eq!(polygons.len(), 1);
        assert_eq!(polygons[0].holes.len(), 1);
        assert_eq!(polygons[0].holes[0].len(), 4);
    }

    #[test]
    fn multi_part_record_yields_one_feature_per_outer_ring() {
        let record = polygon(vec![
            PolygonRing::Outer(square(0.0, 0.0, 1.0)),
            PolygonRing::Outer(square(20.0, 0.0, 10.0)),
            PolygonRing::Inner(square(24.0, 4.0, 2.0)),
        ]);
        let next = polygon(vec![PolygonRing::Outer(square(-50.0, -20.0, 3.0))]);
        let path = zip_with_shp("multi_part", &shp_bytes(&[record, next]));
        let polygons = read_all(&path);
        let holes: Vec<_> = polygons.iter().map(|p| p.holes.len()).collect();
        assert_eq!(polygons.len(), 3);
        assert_eq!(holes.iter().sum::<usize>(), 1);
        assert_eq!(
            polygons[2].outer[0],
            LonLat {
                lon: -50.0,
                lat: -20.0
            }
        );
    }

    #[test]
    fn degenerate_rings_are_skipped() {
        let sliver = vec![point(0.0, 0.0), point(1.0, 1.0)];
        let records = [
            polygon(vec![PolygonRing::Outer(sliver.clone())]),
            polygon(vec![
                PolygonRing::Outer(square(0.0, 0.0, 10.0)),
                PolygonRing::Inner(sliver),
            ]),
        ];
        let path = zip_with_shp("degenerate", &shp_bytes(&records));
        let polygons = read_all(&path);
        assert_eq!(polygons.len(), 1);
        assert_eq!(polygons[0].holes, Vec::<Vec<LonLat>>::new());
    }

    #[test]
    fn stored_entries_are_supported() {
        let record = polygon(vec![PolygonRing::Outer(square(0.0, 0.0, 1.0))]);
        let bytes = shp_bytes(&[record]);
        let path = write_zip(
            "stored",
            CompressionMethod::Stored,
            &[("a/b/land.SHP", &bytes)],
        );
        assert_eq!(read_all(&path).len(), 1);
    }

    #[test]
    fn empty_shapefile_yields_nothing() {
        let path = zip_with_shp("empty", &shp_bytes::<shapefile::Polygon>(&[]));
        assert_eq!(read_all(&path), Vec::<Polygon>::new());
    }

    #[test]
    fn non_polygon_shapefile_is_rejected() {
        let line = Polyline::new(vec![point(0.0, 0.0), point(1.0, 1.0)]);
        let path = zip_with_shp("polyline", &shp_bytes(&[line]));
        let error = first_error(&path);
        assert!(matches!(
            error,
            LandError::UnexpectedShape(ShapeType::Polyline)
        ));
    }

    #[test]
    fn archive_without_shapefile_is_rejected() {
        let path = write_zip(
            "no_shp",
            CompressionMethod::Deflated,
            &[("land.dbf", b"x"), ("shp/", b"")],
        );
        assert!(matches!(first_error(&path), LandError::MissingShapefile));
    }

    #[test]
    fn truncated_shapefile_ends_with_an_error() {
        let records: Vec<_> = (0..5)
            .map(|i| polygon(vec![PolygonRing::Outer(square(f64::from(i), 0.0, 0.5))]))
            .collect();
        let bytes = shp_bytes(&records);
        let path = zip_with_shp("truncated", &bytes[..bytes.len() - 30]);
        let mut reader = LandReader::open(&path).expect("header is intact");
        let results: Vec<_> = reader.by_ref().collect();
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 4);
        assert!(matches!(results.last(), Some(Err(_))));
        assert!(reader.next().is_none(), "the iterator ends after an error");
    }

    #[test]
    fn truncated_header_is_an_error() {
        let path = zip_with_shp("short_header", &[0_u8; 20]);
        assert!(matches!(first_error(&path), LandError::Shapefile(_)));
    }

    #[test]
    fn missing_and_invalid_archives_are_errors() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("does-not-exist.zip");
        assert!(matches!(LandReader::open(&missing), Err(LandError::Io(_))));
        let path = write_zip("garbage", CompressionMethod::Stored, &[("x.txt", b"x")]);
        let mut bytes = std::fs::read(&path).expect("read zip");
        bytes.truncate(10);
        std::fs::write(&path, bytes).expect("write garbage");
        assert!(matches!(LandReader::open(&path), Err(LandError::Zip(_))));
    }
}
