//! The checkpoint file of a disk build.
//!
//! A small line-based text file, rewritten atomically after every finished unit. It holds what
//! a resume must know: the fingerprint of the inputs and options (a resume only makes sense
//! for the same ones), the finished units, and the lengths of the append-only files at the
//! checkpoint, which are cut back to those lengths on resume.
//!
//! ```text
//! mtiles-build-manifest 1
//! fingerprint <free text>
//! unit <name>                  one line per finished unit
//! cursor <name> <phase> <done> where an unfinished unit stands (fill or resolve)
//! bounds <4 x f64 bits, hex>   or: bounds none
//! bucket <level> <x> <y> <len> one line per spool bucket file
//! tiles <archive_len> <journal_len>   only once the tile phase has started
//! end
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, anyhow, bail};
use mapdata::Bbox;
use mapdata::durable::write_atomic;
use mapdata::stream::{Cursor, Phase};
use maptiles::{SpoolState, TileId, TileState};

const HEADER: &str = "mtiles-build-manifest 1";
/// Bump when a change makes old work directories unusable.
const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub fingerprint: String,
    pub units_done: BTreeSet<String>,
    /// Unfinished units that have progressed past their start.
    pub cursors: BTreeMap<String, Cursor>,
    pub spool: SpoolState,
    pub tiles: Option<TileState>,
}

impl Manifest {
    #[must_use]
    pub fn new(fingerprint: String) -> Self {
        Self {
            fingerprint,
            units_done: BTreeSet::new(),
            cursors: BTreeMap::new(),
            spool: SpoolState::default(),
            tiles: None,
        }
    }

    /// Writes the manifest so that a crash leaves the previous one or this one.
    ///
    /// # Errors
    /// I/O failures.
    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, self.render().as_bytes())
            .with_context(|| format!("cannot save checkpoint {}", path.display()))
    }

    /// Reads a manifest.
    ///
    /// # Errors
    /// The file cannot be read or is not a complete, valid manifest.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read checkpoint {}", path.display()))?;
        Self::parse(&text).map_err(|reason| {
            anyhow!(
                "checkpoint {} is damaged ({reason}); delete the work directory to start over",
                path.display()
            )
        })
    }

    /// Fails unless this manifest belongs to a build with the `expected` fingerprint.
    ///
    /// # Errors
    /// The inputs or options differ from the ones that started the build.
    pub fn check_fingerprint(&self, expected: &str) -> Result<()> {
        if self.fingerprint == expected {
            return Ok(());
        }
        bail!(
            "the work directory belongs to a different build (it was started with `{}`, this \
             run is `{expected}`); delete the work directory to start over",
            self.fingerprint
        )
    }

    fn render(&self) -> String {
        // Writing to a String cannot fail.
        let mut out = String::new();
        _ = writeln!(out, "{HEADER}\nfingerprint {}", self.fingerprint);
        for unit in &self.units_done {
            _ = writeln!(out, "unit {unit}");
        }
        for (unit, cursor) in &self.cursors {
            _ = writeln!(out, "cursor {unit} {} {}", cursor.phase.name(), cursor.done);
        }
        match self.spool.bounds {
            Some(b) => {
                let bits = [b.min_lon, b.min_lat, b.max_lon, b.max_lat].map(f64::to_bits);
                _ = writeln!(
                    out,
                    "bounds {:x} {:x} {:x} {:x}",
                    bits[0], bits[1], bits[2], bits[3]
                );
            }
            None => _ = writeln!(out, "bounds none"),
        }
        for (id, len) in &self.spool.buckets {
            _ = writeln!(out, "bucket {} {} {} {len}", id.level, id.x, id.y);
        }
        if let Some(tiles) = self.tiles {
            _ = writeln!(out, "tiles {} {}", tiles.archive_len, tiles.journal_len);
        }
        out.push_str("end\n");
        out
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err("unknown header".into());
        }
        let fingerprint = lines
            .next()
            .and_then(|line| line.strip_prefix("fingerprint "))
            .ok_or("missing fingerprint")?;
        let mut manifest = Self::new(fingerprint.to_owned());
        let mut ended = false;
        for line in lines {
            if ended {
                return Err("data after the end marker".into());
            }
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "unit" => _ = manifest.units_done.insert(rest.to_owned()),
                "cursor" => {
                    let (unit, cursor) = parse_cursor(rest)?;
                    manifest.cursors.insert(unit, cursor);
                }
                "bounds" => manifest.spool.bounds = parse_bounds(rest)?,
                "bucket" => {
                    let [level, x, y, len] = numbers::<4>(rest)?;
                    let id = TileId {
                        level: u8::try_from(level).map_err(|_| "bucket level")?,
                        x: u32::try_from(x).map_err(|_| "bucket x")?,
                        y: u32::try_from(y).map_err(|_| "bucket y")?,
                    };
                    manifest.spool.buckets.insert(id, len);
                }
                "tiles" => {
                    let [archive_len, journal_len] = numbers::<2>(rest)?;
                    manifest.tiles = Some(TileState {
                        archive_len,
                        journal_len,
                    });
                }
                "end" => ended = true,
                other => return Err(format!("unknown line `{other}`")),
            }
        }
        if ended {
            Ok(manifest)
        } else {
            Err("truncated, no end marker".into())
        }
    }
}

fn parse_cursor(text: &str) -> Result<(String, Cursor), String> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [unit, phase, done] = parts[..] else {
        return Err("a cursor needs a unit, a phase and a count".into());
    };
    let phase = Phase::from_name(phase).ok_or_else(|| format!("unknown phase `{phase}`"))?;
    let done = done.parse().map_err(|_| format!("bad number `{done}`"))?;
    Ok((unit.to_owned(), Cursor { phase, done }))
}

fn numbers<const N: usize>(text: &str) -> Result<[u64; N], String> {
    let parsed: Vec<u64> = text
        .split_whitespace()
        .map(|part| part.parse().map_err(|_| format!("bad number `{part}`")))
        .collect::<Result<_, _>>()?;
    parsed
        .try_into()
        .map_err(|_| format!("expected {N} numbers"))
}

fn parse_bounds(text: &str) -> Result<Option<Bbox>, String> {
    if text == "none" {
        return Ok(None);
    }
    let bits: Vec<f64> = text
        .split_whitespace()
        .map(|part| {
            u64::from_str_radix(part, 16)
                .map(f64::from_bits)
                .map_err(|_| format!("bad bounds value `{part}`"))
        })
        .collect::<Result<_, _>>()?;
    match bits[..] {
        [min_lon, min_lat, max_lon, max_lat] => Ok(Some(Bbox {
            min_lon,
            min_lat,
            max_lon,
            max_lat,
        })),
        _ => Err("bounds need four values".into()),
    }
}

/// Size and modification time of `path`: changes whenever the file was replaced or edited.
///
/// # Errors
/// The file cannot be inspected.
pub fn file_stamp(path: &Path) -> Result<String> {
    let meta =
        std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    let nanos = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Ok(format!("{}b@{nanos}", meta.len()))
}

/// The text that must be identical for a resume to be valid: every input and every option
/// that changes the output (thread count and memory budget do not).
#[must_use]
pub fn fingerprint(
    input_stamp: &str,
    land_stamp: Option<&str>,
    shard_level: u8,
    partitions: usize,
    bbox: Option<Bbox>,
) -> String {
    let bbox = bbox.map_or_else(
        || "none".to_owned(),
        |b| format!("{},{},{},{}", b.min_lon, b.min_lat, b.max_lon, b.max_lat),
    );
    format!(
        "v{FORMAT_VERSION} input={input_stamp} land={} shard-level={shard_level} \
         partitions={partitions} bbox={bbox}",
        land_stamp.unwrap_or("none")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/manifest");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn sample() -> Manifest {
        let mut manifest = Manifest::new("v1 input=5b@7 shard-level=7".into());
        manifest
            .units_done
            .extend(["ways-0".to_owned(), "land".to_owned()]);
        manifest.spool = SpoolState {
            bounds: Some(Bbox {
                min_lon: -180.0,
                min_lat: -85.123_456_789,
                max_lon: 179.999_999_9,
                max_lat: 0.1,
            }),
            buckets: [
                (
                    TileId {
                        level: 7,
                        x: 3,
                        y: 4,
                    },
                    1234,
                ),
                (
                    TileId {
                        level: 0,
                        x: 0,
                        y: 0,
                    },
                    0,
                ),
            ]
            .into(),
        };
        manifest.cursors.insert(
            "ways-1".to_owned(),
            Cursor {
                phase: Phase::Resolve,
                done: 1234,
            },
        );
        manifest.tiles = Some(TileState {
            archive_len: u64::MAX,
            journal_len: 99,
        });
        manifest
    }

    #[test]
    fn a_manifest_survives_save_and_load_exactly() {
        let path = scratch("round-trip");
        let manifest = sample();
        manifest.save(&path).unwrap();
        assert_eq!(Manifest::load(&path).unwrap(), manifest);

        let bare = Manifest::new("fp".into());
        bare.save(&path).unwrap();
        assert_eq!(Manifest::load(&path).unwrap(), bare);
    }

    #[test]
    fn saving_replaces_the_old_manifest_without_leaving_temp_files() {
        let path = scratch("atomic");
        sample().save(&path).unwrap();
        Manifest::new("second".into()).save(&path).unwrap();
        assert_eq!(Manifest::load(&path).unwrap().fingerprint, "second");
        assert!(!scratch("atomic.tmp").exists());
    }

    #[test]
    fn damaged_manifests_give_a_clear_error() {
        let good = sample().render();
        let cases = [
            String::new(),
            "something else\n".to_owned(),
            good.replace("end\n", ""),
            good.replace("bucket 7 3 4 1234", "bucket 7 3 four 1234"),
            good.replace("tiles ", "tiles 1 "),
            good.replace("unit ways-0", "wat ways-0"),
            format!("{good}trailing\n"),
            good.replace("bounds ", "bounds zz "),
            good.replace("cursor ways-1 resolve 1234", "cursor ways-1 sideways 1234"),
            good.replace("cursor ways-1 resolve 1234", "cursor ways-1 resolve"),
        ];
        for (i, text) in cases.iter().enumerate() {
            let path = scratch(&format!("damaged-{i}"));
            std::fs::write(&path, text).unwrap();
            let error = Manifest::load(&path).unwrap_err().to_string();
            assert!(
                error.contains("damaged") && error.contains("delete the work directory"),
                "{i}: {error}"
            );
        }
        assert!(Manifest::load(&scratch("does-not-exist")).is_err());
    }

    #[test]
    fn a_different_fingerprint_is_refused_with_advice() {
        let manifest = sample();
        manifest.check_fingerprint(&manifest.fingerprint).unwrap();
        let error = manifest
            .check_fingerprint("v1 input=6b@7")
            .unwrap_err()
            .to_string();
        assert!(error.contains("different build") && error.contains("delete"));
    }

    #[test]
    fn the_fingerprint_covers_every_output_relevant_input() {
        let base = fingerprint("a", Some("l"), 7, 4, None);
        let bbox = Some(Bbox {
            min_lon: 1.0,
            min_lat: 2.0,
            max_lon: 3.0,
            max_lat: 4.0,
        });
        let variants = [
            fingerprint("b", Some("l"), 7, 4, None),
            fingerprint("a", Some("m"), 7, 4, None),
            fingerprint("a", None, 7, 4, None),
            fingerprint("a", Some("l"), 6, 4, None),
            fingerprint("a", Some("l"), 7, 3, None),
            fingerprint("a", Some("l"), 7, 4, bbox),
        ];
        for variant in variants {
            assert_ne!(variant, base);
        }
        assert_eq!(base, fingerprint("a", Some("l"), 7, 4, None));
    }

    #[test]
    fn file_stamps_change_with_the_content() {
        let path = scratch("stamp");
        std::fs::write(&path, b"one").unwrap();
        let before = file_stamp(&path).unwrap();
        std::fs::write(&path, b"three").unwrap();
        assert_ne!(file_stamp(&path).unwrap(), before);
        assert!(file_stamp(&scratch("no-such-file")).is_err());
    }
}
