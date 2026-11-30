//! Crash-safe file helpers for resumable builds.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

/// Replaces `path` with `bytes` so that a crash leaves either the old or the new content,
/// never a mix: write a sibling temp file, fsync it, rename it over `path`, fsync the directory.
///
/// # Errors
/// I/O failures.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp_name: OsString = path.as_os_str().to_owned();
    temp_name.push(".tmp");
    let temp = Path::new(&temp_name);
    fs::write(temp, bytes)?;
    File::open(temp)?.sync_all()?;
    fs::rename(temp, path)?;
    if let Some(dir) = path.parent() {
        sync_dir(dir)?;
    }
    Ok(())
}

/// Makes the entries of `dir` (new, renamed or removed files) durable. A no-op where the
/// platform has no such operation.
///
/// # Errors
/// I/O failures.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let dir = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// Cuts `path` back to `len` bytes, undoing appends made after a checkpoint.
///
/// # Errors
/// I/O failures, or [`io::ErrorKind::InvalidData`] if the file is already shorter than `len`
/// (a checkpoint promised data that is not there).
pub fn truncate_to(path: &Path, len: u64) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(path)?;
    let actual = file.metadata()?.len();
    if actual < len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} has {actual} bytes but the checkpoint recorded {len}",
                path.display()
            ),
        ));
    }
    file.set_len(len)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/durable");
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_temp_file() {
        let path = scratch("atomic.txt");
        write_atomic(&path, b"first").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert!(!scratch("atomic.txt.tmp").exists());
    }

    #[test]
    fn truncate_cuts_the_tail_and_keeps_the_head() {
        let path = scratch("truncate.bin");
        fs::write(&path, b"checkpoint|garbage").unwrap();
        truncate_to(&path, 10).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"checkpoint");
        truncate_to(&path, 10).unwrap();
    }

    #[test]
    fn truncating_a_file_shorter_than_the_checkpoint_is_an_error() {
        let path = scratch("short.bin");
        fs::write(&path, b"abc").unwrap();
        let error = truncate_to(&path, 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(truncate_to(&scratch("missing.bin"), 0).is_err());
    }
}
