//! A disk build that is stopped (or killed) after any checkpoint and resumed must produce the
//! archive of an uninterrupted build.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mapdata::stream::Tuning;
use tilebuilder::cli::{BuildSettings, Mode};
use tilebuilder::manifest::Manifest;
use tilebuilder::pipeline::{Interrupted, build};
use tilebuilder::progress::Progress;
use tilebuilder::workdir::MANIFEST_FILE;

mod common;
use common::{assert_same_archive, land_zip, test_dir, test_extract};

fn settings(work: &Path, land: Option<&Path>, stop_after_units: Option<usize>) -> BuildSettings {
    BuildSettings {
        mode: Mode::OnDisk,
        work_dir: Some(work.to_path_buf()),
        land: land.map(Path::to_path_buf),
        threads: Some(3),
        partitions: Some(2),
        shard_level: 8,
        memory_gb: 1.0,
        resume: true,
        tuning: Tuning::default(),
        stop_after_units,
    }
}

fn run(input: &Path, out: &Path, settings: &BuildSettings) -> anyhow::Result<()> {
    build(input, out, None, settings, &Progress::start()).map(drop)
}

fn is_interrupted(result: &anyhow::Result<()>) -> bool {
    result
        .as_ref()
        .err()
        .is_some_and(|e| e.downcast_ref::<Interrupted>().is_some())
}

/// Appends junk to every append-only file that is still being appended to, as a kill in the
/// middle of a write would leave it, and drops a bucket file that no checkpoint knows. Once the
/// tile phase has started the spool is complete and no longer written, so it stays intact.
fn simulate_torn_writes(work: &Path, out: &Path) {
    let spooling = Manifest::load(&work.join(MANIFEST_FILE))
        .unwrap()
        .tiles
        .is_none();
    let torn = |path: &Path| {
        let mut file = OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(b"torn tail written after the last checkpoint")
            .unwrap();
    };
    for entry in fs::read_dir(work).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let spool = path.extension().is_some_and(|e| e == "spool");
        if (spool && spooling) || name == "tiles.journal" {
            torn(&path);
        }
    }
    if out.exists() {
        torn(out);
    }
    if spooling {
        fs::write(work.join("bucket-9-9-9.spool"), b"unknown bucket").unwrap();
    }
}

/// The archive of an uninterrupted build.
fn reference(dir: &Path, input: &Path, land: Option<&Path>) -> PathBuf {
    let out = dir.join("reference.mtiles");
    let work = dir.join("reference.work");
    let _ = fs::remove_dir_all(&work);
    run(input, &out, &settings(&work, land, None)).unwrap();
    assert!(
        !work.exists(),
        "a finished build removes its work directory"
    );
    out
}

fn fresh(dir: &Path, name: &str) -> (PathBuf, PathBuf) {
    let work = dir.join(format!("{name}.work"));
    let _ = fs::remove_dir_all(&work);
    (work, dir.join(format!("{name}.mtiles")))
}

/// Stops after checkpoint `n`, damages the files like a kill would, resumes to the end.
fn interrupt_once_then_finish(dir: &Path, input: &Path, land: Option<&Path>, n: usize) -> bool {
    let (work, out) = fresh(dir, &format!("once-{n}"));
    let first = run(input, &out, &settings(&work, land, Some(n)));
    if !is_interrupted(&first) {
        first.unwrap();
        return false;
    }
    assert!(work.join(MANIFEST_FILE).exists(), "checkpoints are kept");
    simulate_torn_writes(&work, &out);
    run(input, &out, &settings(&work, land, None)).unwrap();
    assert!(!work.exists());
    true
}

#[test]
fn stopping_after_any_checkpoint_and_resuming_gives_the_same_archive() {
    let Some(input) = test_extract() else {
        eprintln!("skipped: data/test-extract.osm.pbf not present");
        return;
    };
    let dir = test_dir("resume-every-unit");
    let expected = reference(&dir, &input, None);
    let mut interruptions = 0;
    for n in 1.. {
        if !interrupt_once_then_finish(&dir, &input, None, n) {
            break;
        }
        assert_same_archive(&expected, &dir.join(format!("once-{n}.mtiles")));
        interruptions += 1;
    }
    // 2 way groups + relations + coarse tiles + several shards
    assert!(interruptions >= 5, "only {interruptions} checkpoints");
}

#[test]
fn a_build_that_is_stopped_after_every_single_unit_still_finishes_correctly() {
    let Some(input) = test_extract() else { return };
    let dir = test_dir("resume-chain");
    let zip = land_zip(&dir);
    let expected = reference(&dir, &input, Some(&zip));
    let (work, out) = fresh(&dir, "chain");

    let mut runs = 0;
    loop {
        runs += 1;
        assert!(runs < 100, "no progress");
        let result = run(&input, &out, &settings(&work, Some(&zip), Some(1)));
        if !is_interrupted(&result) {
            result.unwrap();
            break;
        }
        simulate_torn_writes(&work, &out);
    }
    assert!(
        runs >= 6,
        "land and shards are units of their own, got {runs} runs"
    );
    assert_same_archive(&expected, &out);
}

#[test]
fn a_resume_skips_what_is_done_and_the_manifest_tracks_it() {
    let Some(input) = test_extract() else { return };
    let dir = test_dir("resume-manifest");
    let zip = land_zip(&dir);
    let (work, out) = fresh(&dir, "manifest");
    // Each of the way groups and the relations saves twice (node store complete, unit done),
    // the land layer once.
    assert!(is_interrupted(&run(
        &input,
        &out,
        &settings(&work, Some(&zip), Some(7))
    )));
    let manifest = Manifest::load(&work.join(MANIFEST_FILE)).unwrap();
    let done: Vec<_> = manifest.units_done.iter().map(String::as_str).collect();
    assert_eq!(done, ["land", "relations", "ways-0", "ways-1"]);
    assert!(manifest.tiles.is_none());
    assert!(!manifest.spool.buckets.is_empty() && manifest.spool.bounds.is_some());

    assert!(is_interrupted(&run(
        &input,
        &out,
        &settings(&work, Some(&zip), Some(2))
    )));
    let manifest = Manifest::load(&work.join(MANIFEST_FILE)).unwrap();
    assert!(manifest.tiles.is_some(), "the tile phase has started");
    run(&input, &out, &settings(&work, Some(&zip), None)).unwrap();
}

#[test]
fn an_unfinished_build_needs_resume_and_a_changed_build_is_refused() {
    let Some(input) = test_extract() else { return };
    let dir = test_dir("resume-guards");
    let (work, out) = fresh(&dir, "guards");
    assert!(is_interrupted(&run(
        &input,
        &out,
        &settings(&work, None, Some(1))
    )));

    let without_resume = BuildSettings {
        resume: false,
        ..settings(&work, None, None)
    };
    let error = run(&input, &out, &without_resume).unwrap_err().to_string();
    assert!(
        error.contains("unfinished build") && error.contains("--resume"),
        "{error}"
    );

    let other_level = BuildSettings {
        shard_level: 7,
        ..settings(&work, None, None)
    };
    let error = run(&input, &out, &other_level).unwrap_err().to_string();
    assert!(
        error.contains("different build") && error.contains("delete"),
        "{error}"
    );
    assert!(
        work.join(MANIFEST_FILE).exists(),
        "a refused resume keeps the checkpoints"
    );

    run(&input, &out, &settings(&work, None, None)).unwrap();
}

#[test]
fn a_damaged_manifest_is_a_clear_error() {
    let Some(input) = test_extract() else { return };
    let dir = test_dir("resume-damaged");
    let (work, out) = fresh(&dir, "damaged");
    assert!(is_interrupted(&run(
        &input,
        &out,
        &settings(&work, None, Some(1))
    )));
    fs::write(
        work.join(MANIFEST_FILE),
        b"mtiles-build-manifest 1\nfingerprint x\n",
    )
    .unwrap();
    let error = run(&input, &out, &settings(&work, None, None))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("damaged") && error.contains("delete the work directory"),
        "{error}"
    );
}

#[test]
fn stopping_inside_a_long_step_and_resuming_gives_the_same_archive() {
    let Some(input) = test_extract() else { return };
    let dir = test_dir("resume-inside-units");
    let expected = reference(&dir, &input, None);
    // Tiny chunks and no waiting: a checkpoint after every chunk of the node copy, the ways and
    // the relations.
    let fine = |work: &Path, stop_after_units| BuildSettings {
        tuning: Tuning {
            chunk_blocks: 2,
            checkpoint_every: Duration::ZERO,
        },
        ..settings(work, None, stop_after_units)
    };
    let mut saw_cursor = false;
    for n in [1, 2, 3, 5, 8, 13, 21, 34] {
        let (work, out) = fresh(&dir, &format!("inside-{n}"));
        let first = run(&input, &out, &fine(&work, Some(n)));
        if !is_interrupted(&first) {
            first.unwrap();
            continue;
        }
        let manifest = Manifest::load(&work.join(MANIFEST_FILE)).unwrap();
        saw_cursor |= !manifest.cursors.is_empty();
        simulate_torn_writes(&work, &out);
        run(&input, &out, &fine(&work, None)).unwrap();
        assert!(!work.exists());
        assert_same_archive(&expected, &out);
    }
    assert!(saw_cursor, "some stop must have happened inside a unit");
}
