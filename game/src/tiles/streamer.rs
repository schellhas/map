//! Per-frame glue between tile selection, residency and the loader.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use mapcore::camera::CameraView;
use mapmesh::Chunk;
use mapstream::residency::Residency;
use mapstream::select::{ArchiveIndex, select_tiles};
use maptiles::{Archive, TileId};

use super::loader::TileLoader;

/// Tiles kept in memory (CPU-side bookkeeping and GPU buffers) before the least recently used go.
const RESIDENT_TILE_CAPACITY: usize = 4096;

/// What the renderer must do after one streaming step.
#[derive(Default)]
pub struct StreamUpdate {
    /// Tiles to draw this frame (resident ones; missing ones are skipped by the renderer).
    pub draw: Vec<TileId>,
    /// Newly loaded tiles to upload.
    pub uploads: Vec<(TileId, Chunk)>,
    /// Tiles whose GPU data can be released.
    pub evictions: Vec<TileId>,
}

pub struct TileStreamer {
    index: ArchiveIndex,
    residency: Residency,
    loader: TileLoader,
}

impl TileStreamer {
    /// Opens the archive at `path`.
    ///
    /// # Errors
    /// Fails if the file cannot be read or is not a valid tile archive.
    pub fn open(path: &Path) -> Result<Self> {
        let archive =
            Arc::new(Archive::open(path).with_context(|| format!("opening {}", path.display()))?);
        let index = ArchiveIndex::new(archive);
        let loader = TileLoader::spawn(index.archive());
        Ok(Self {
            index,
            residency: Residency::new(RESIDENT_TILE_CAPACITY),
            loader,
        })
    }

    /// The archive being streamed.
    #[must_use]
    pub fn archive(&self) -> Arc<Archive> {
        Arc::clone(self.index.archive())
    }

    /// Centre of the dataset as `(lat, lon)` in radians.
    #[must_use]
    pub fn dataset_center(&self) -> (f64, f64) {
        let center = self.index.archive().bounds().center();
        (center.lat.to_radians(), center.lon.to_radians())
    }

    /// Runs one streaming step for the camera `view`.
    pub fn update(&mut self, view: &CameraView) -> StreamUpdate {
        let wanted = select_tiles(&self.index, view);
        let plan = self.residency.plan(&self.index, &wanted);
        for id in plan.to_load {
            self.loader.request(id);
        }

        let mut uploads = Vec::new();
        for loaded in self.loader.poll() {
            match loaded.result {
                Ok(chunk) => {
                    self.residency.mark_loaded(loaded.id);
                    uploads.extend(chunk.map(|chunk| (loaded.id, chunk)));
                }
                Err(error) => {
                    self.residency.mark_failed(loaded.id);
                    eprintln!("tile {:?} failed: {error:#}", loaded.id);
                }
            }
        }
        StreamUpdate {
            draw: plan.draw,
            uploads,
            evictions: plan.to_evict,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use glam::DVec2;
    use mapcore::camera::Camera;
    use mapdata::{Feature, Geometry, Kind, LonLat, Polygon};
    use maptiles::TileBuilder;

    use super::*;

    const LAT: f64 = 53.07;
    const LON: f64 = 8.8;

    fn archive_path() -> std::path::PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/test-tmp");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("streamer_test.mtiles")
    }

    fn write_archive() -> std::path::PathBuf {
        let at = |dlon: f64, dlat: f64| LonLat {
            lon: LON + dlon,
            lat: LAT + dlat,
        };
        let mut builder = TileBuilder::new();
        builder.add(Feature {
            kind: Kind::Building {
                height_m: Some(12.0),
            },
            geometry: Geometry::Area(Polygon::simple(vec![
                at(0.0, 0.0),
                at(0.0004, 0.0),
                at(0.0004, 0.0003),
                at(0.0, 0.0003),
            ])),
            names: None,
        });
        builder.add(Feature {
            kind: Kind::Water,
            geometry: Geometry::Area(Polygon::simple(vec![
                at(-0.05, -0.05),
                at(0.05, -0.05),
                at(0.05, 0.05),
                at(-0.05, 0.05),
            ])),
            names: None,
        });
        let path = archive_path();
        builder.write(&path).unwrap();
        path
    }

    #[test]
    fn tiles_stream_in_and_eventually_draw() {
        let mut streamer = TileStreamer::open(&write_archive()).unwrap();
        let (lat, lon) = streamer.dataset_center();
        assert!((lat.to_degrees() - LAT).abs() < 0.1 && (lon.to_degrees() - LON).abs() < 0.1);

        let mut camera = Camera::default();
        camera.look_at(lat, lon, 3_000.0);
        let view = camera.view(DVec2::new(1600.0, 900.0));

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut uploaded = 0;
        while Instant::now() < deadline && uploaded < 2 {
            let update = streamer.update(&view);
            uploaded += update.uploads.len();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            uploaded >= 2,
            "expected the building tile and the lake tile, got {uploaded}"
        );
        assert_ne!(streamer.update(&view).draw, []);
    }

    #[test]
    fn a_missing_file_is_an_error_not_a_panic() {
        assert!(TileStreamer::open(Path::new("does/not/exist.mtiles")).is_err());
    }
}
