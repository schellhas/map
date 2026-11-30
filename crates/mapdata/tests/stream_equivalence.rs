//! The streaming reader must produce the same features as the in-memory reader.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mapdata::blocks::{Blocks, par_blocks};
use mapdata::feature::{Feature, Geometry, LonLat};
use mapdata::reader::{ReadError, read_pbf};
use mapdata::stream::{
    Cursor, Phase, StreamHost, StreamOptions, StreamUnit, Tuning, stream_pbf, stream_pbf_units,
};

const UNITS_PER_DEGREE: f64 = 1e7;

fn test_extract() -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test-extract.osm.pbf");
    path.exists().then_some(path)
}

fn work_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A comparable form of a feature: coordinates rounded to the 1e-7 grid the data lives on.
fn key(feature: &Feature) -> String {
    let ring = |points: &[LonLat]| -> Vec<(i64, i64)> {
        points
            .iter()
            .map(|p| {
                (
                    (p.lon * UNITS_PER_DEGREE).round() as i64,
                    (p.lat * UNITS_PER_DEGREE).round() as i64,
                )
            })
            .collect()
    };
    let geometry = match &feature.geometry {
        Geometry::Line(points) => format!("line {:?}", ring(points)),
        Geometry::Area(p) => format!(
            "area {:?} {:?}",
            ring(&p.outer),
            p.holes.iter().map(|h| ring(h)).collect::<Vec<_>>()
        ),
        Geometry::Point(p) => format!("point {:?}", ring(&[*p])),
    };
    format!("{:?} {geometry} {:?}", feature.kind, feature.names)
}

fn sorted_keys(features: &[Feature]) -> Vec<String> {
    let mut keys: Vec<String> = features.iter().map(key).collect();
    keys.sort();
    keys
}

fn streamed(path: &Path, partitions: usize, workers: usize) -> Vec<Feature> {
    let dir = work_dir(&format!("stream-{partitions}-{workers}"));
    let log = |_: &str| {};
    let options = StreamOptions {
        work_dir: &dir,
        workers,
        partitions,
        block_index_file: None,
        tuning: Tuning::default(),
        log: &log,
    };
    let mut features = Vec::new();
    stream_pbf::<ReadError>(path, &options, |f| {
        features.push(f);
        Ok(())
    })
    .unwrap();
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "scratch files left"
    );
    features
}

#[test]
fn streaming_matches_in_memory_for_any_partitioning_and_thread_count() {
    let Some(path) = test_extract() else {
        eprintln!("data/test-extract.osm.pbf missing, skipping");
        return;
    };
    let dataset = read_pbf(&path).unwrap();
    let expected = sorted_keys(&dataset.features);
    assert!(expected.len() > 100_000);
    for (partitions, workers) in [(1, 4), (3, 2), (2, 1)] {
        let got = streamed(&path, partitions, workers);
        assert_eq!(
            sorted_keys(&got),
            expected,
            "partitions {partitions}, workers {workers}"
        );
    }
}

#[test]
fn a_failing_consumer_stops_the_pass_without_hanging() {
    let Some(path) = test_extract() else {
        return;
    };
    let mut seen = 0;
    let result = par_blocks(
        &path,
        Blocks::All,
        4,
        || (),
        |(), _block| Ok::<_, ReadError>(1),
        |_, n: i32| {
            seen += n;
            if seen >= 3 {
                Err(ReadError::Io(std::io::Error::other("stop")))
            } else {
                Ok(())
            }
        },
    );
    assert!(matches!(result, Err(ReadError::Io(_))));
}

#[test]
fn a_missing_file_is_an_error() {
    let result = par_blocks(
        Path::new("/nonexistent/none.osm.pbf"),
        Blocks::All,
        2,
        || (),
        |(), _block| Ok::<_, ReadError>(()),
        |_, ()| Ok(()),
    );
    assert!(result.is_err());
}

/// Hands out features, pretends some units were done earlier, and records finished units.
struct SkippingHost {
    features: Vec<Feature>,
    skip: Vec<StreamUnit>,
    finished: Vec<StreamUnit>,
}

impl StreamHost<ReadError> for SkippingHost {
    fn accept(&mut self, feature: Feature) -> Result<(), ReadError> {
        self.features.push(feature);
        Ok(())
    }

    fn is_done(&self, unit: StreamUnit) -> bool {
        self.skip.contains(&unit)
    }

    fn unit_done(&mut self, unit: StreamUnit) -> Result<(), ReadError> {
        self.finished.push(unit);
        Ok(())
    }
}

#[test]
fn units_can_be_streamed_in_separate_runs_that_add_up_to_the_whole() {
    let Some(path) = test_extract() else {
        return;
    };
    let dir = work_dir("stream-units");
    let index_file = dir.join("blocks.index");
    let _ = std::fs::remove_file(&index_file);
    let log = |_: &str| {};
    let options = StreamOptions {
        work_dir: &dir,
        workers: 3,
        partitions: 2,
        block_index_file: Some(&index_file),
        tuning: Tuning::default(),
        log: &log,
    };
    let (g0, g1, rel) = (
        StreamUnit::WayGroup(0),
        StreamUnit::WayGroup(1),
        StreamUnit::Relations,
    );
    let run = |skip: Vec<StreamUnit>| {
        let mut host = SkippingHost {
            features: Vec::new(),
            skip,
            finished: Vec::new(),
        };
        stream_pbf_units(&path, &options, &mut host).unwrap();
        host
    };

    let first = run(vec![g1, rel]);
    assert_eq!(first.finished, [g0]);
    assert!(index_file.exists(), "the first scan saves the block index");
    let second = run(vec![g0]);
    assert_eq!(second.finished, [g1, rel]);
    let nothing = run(vec![g0, g1, rel]);
    assert!(nothing.features.is_empty() && nothing.finished.is_empty());

    let expected = sorted_keys(&read_pbf(&path).unwrap().features);
    let combined: Vec<Feature> = first.features.into_iter().chain(second.features).collect();
    assert_eq!(sorted_keys(&combined), expected);
    assert!(
        std::fs::read_dir(&dir).unwrap().count() == 1,
        "only the block index remains"
    );
}

/// A host that behaves like the build: features become durable only at a checkpoint, and an
/// error at a chosen checkpoint stops the run, losing everything accepted since the last one.
#[derive(Clone, Default)]
struct DurableHost {
    accepted: Vec<Feature>,
    durable: Vec<Feature>,
    cursors: HashMap<String, Cursor>,
    done: Vec<StreamUnit>,
    checkpoints: usize,
    stop_at: Option<usize>,
    phases_seen: Vec<Phase>,
}

impl DurableHost {
    /// What a restarted process would find: only the durable state.
    fn restarted(&self) -> Self {
        Self {
            accepted: self.durable.clone(),
            durable: self.durable.clone(),
            cursors: self.cursors.clone(),
            done: self.done.clone(),
            phases_seen: self.phases_seen.clone(),
            ..Self::default()
        }
    }
}

impl StreamHost<ReadError> for DurableHost {
    fn accept(&mut self, feature: Feature) -> Result<(), ReadError> {
        self.accepted.push(feature);
        Ok(())
    }

    fn is_done(&self, unit: StreamUnit) -> bool {
        self.done.contains(&unit)
    }

    fn cursor(&self, unit: StreamUnit) -> Cursor {
        self.cursors.get(&unit.name()).copied().unwrap_or_default()
    }

    fn checkpoint(
        &mut self,
        unit: StreamUnit,
        cursor: Cursor,
        _total: usize,
    ) -> Result<(), ReadError> {
        self.durable = self.accepted.clone();
        self.cursors.insert(unit.name(), cursor);
        self.phases_seen.push(cursor.phase);
        self.checkpoints += 1;
        if self.stop_at == Some(self.checkpoints) {
            return Err(ReadError::Io(std::io::Error::other("stop")));
        }
        Ok(())
    }

    fn unit_done(&mut self, unit: StreamUnit) -> Result<(), ReadError> {
        self.durable = self.accepted.clone();
        self.cursors.remove(&unit.name());
        self.done.push(unit);
        Ok(())
    }
}

#[test]
fn a_run_stopped_at_any_checkpoint_continues_to_the_same_features() {
    let Some(path) = test_extract() else {
        return;
    };
    let dir = work_dir("stream-cursor");
    let index_file = dir.join("blocks.index");
    let _ = std::fs::remove_file(&index_file);
    let log = |_: &str| {};
    let options = StreamOptions {
        work_dir: &dir,
        workers: 3,
        partitions: 2,
        block_index_file: Some(&index_file),
        tuning: Tuning {
            chunk_blocks: 2,
            checkpoint_every: std::time::Duration::ZERO,
        },
        log: &log,
    };
    let expected = sorted_keys(&read_pbf(&path).unwrap().features);

    for stop_at in [1, 2, 5, 11] {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut first = DurableHost {
            stop_at: Some(stop_at),
            ..DurableHost::default()
        };
        assert!(
            stream_pbf_units(&path, &options, &mut first).is_err(),
            "{stop_at}"
        );
        assert!(
            first.phases_seen.contains(&Phase::Fill) || stop_at > 2,
            "early checkpoints are inside the fill phase"
        );

        let mut second = first.restarted();
        stream_pbf_units(&path, &options, &mut second).unwrap();
        assert_eq!(sorted_keys(&second.accepted), expected, "stop at {stop_at}");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "only the block index remains"
        );
    }
}
