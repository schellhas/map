//! Synthetic shapefiles and zip archives for tests.

use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::PathBuf;

use shapefile::record::EsriShape;
use shapefile::{Point, PolygonRing, ShapeWriter};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub fn point(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// Axis-aligned square ring given by its lower-left corner.
pub fn square(x: f64, y: f64, size: f64) -> Vec<Point> {
    vec![
        point(x, y),
        point(x, y + size),
        point(x + size, y + size),
        point(x + size, y),
    ]
}

pub fn polygon(rings: Vec<PolygonRing<Point>>) -> shapefile::Polygon {
    shapefile::Polygon::with_rings(rings)
}

/// The `.shp` bytes holding `shapes`.
pub fn shp_bytes<S: EsriShape>(shapes: &[S]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    let mut writer = ShapeWriter::new(&mut cursor);
    for shape in shapes {
        writer.write_shape(shape).expect("write shape");
    }
    writer.finalize().expect("finalize");
    drop(writer);
    cursor.into_inner()
}

/// Writes a zip with the given `(name, bytes)` entries and returns its path.
pub fn write_zip(test: &str, method: CompressionMethod, entries: &[(&str, &[u8])]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/mapland");
    fs::create_dir_all(&dir).expect("create test dir");
    let path = dir.join(format!("{test}.zip"));
    let mut zip = ZipWriter::new(File::create(&path).expect("create zip"));
    let options = SimpleFileOptions::default().compression_method(method);
    for (name, bytes) in entries {
        zip.start_file(*name, options).expect("start entry");
        zip.write_all(bytes).expect("write entry");
    }
    zip.finish().expect("finish zip");
    path
}

/// A zip holding one deflated `land.shp` with `bytes`, plus a sibling file.
pub fn zip_with_shp(test: &str, bytes: &[u8]) -> PathBuf {
    write_zip(
        test,
        CompressionMethod::Deflated,
        &[("land.dbf", b"unused"), ("land.shp", bytes)],
    )
}
