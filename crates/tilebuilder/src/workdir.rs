//! The scratch directory of a disk-based build.
//!
//! It outlives the process: an interrupted build leaves its checkpoint files here, and a later
//! run with `--resume` continues from them. Only a finished build removes the directory.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// File that marks a directory as holding an unfinished build.
pub const MANIFEST_FILE: &str = "progress.manifest";

pub struct WorkDir {
    path: PathBuf,
}

impl WorkDir {
    /// Creates `path` (and missing parents), or reopens the directory of an unfinished build.
    ///
    /// # Errors
    /// The directory cannot be created; it holds an unfinished build and `resume` is not set;
    /// or it holds files that are not ours (refused, so cleanup can never delete them).
    pub fn open(path: &Path, resume: bool) -> Result<Self> {
        fs::create_dir_all(path)
            .with_context(|| format!("cannot create work directory {}", path.display()))?;
        let occupied = fs::read_dir(path)
            .with_context(|| format!("cannot read work directory {}", path.display()))?
            .next()
            .is_some();
        let work = Self {
            path: path.to_path_buf(),
        };
        if !occupied {
            return Ok(work);
        }
        match (work.has_manifest(), resume) {
            (true, true) => Ok(work),
            (true, false) => bail!(
                "found an unfinished build in {}: use --resume to continue it, or delete \
                 the directory to start over",
                path.display()
            ),
            (false, _) => bail!(
                "work directory {} is not empty; pass an empty or new directory to --work-dir",
                path.display()
            ),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Path of a file inside the directory.
    #[must_use]
    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    #[must_use]
    pub fn has_manifest(&self) -> bool {
        self.file(MANIFEST_FILE).exists()
    }

    /// Deletes the directory with everything in it; called when the build is finished.
    ///
    /// # Errors
    /// I/O failures.
    pub fn remove(self) -> Result<()> {
        fs::remove_dir_all(&self.path)
            .with_context(|| format!("cannot remove work directory {}", self.path.display()))
    }
}

/// `<output>.work`, next to the output file.
#[must_use]
pub fn default_work_dir(output: &Path) -> PathBuf {
    let mut name: OsString = output.as_os_str().to_owned();
    name.push(".work");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/tilebuilder-workdir");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let _ = fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn creates_nested_directories_and_removes_them_with_their_content() {
        let path = scratch("nested/a/b");
        let work = WorkDir::open(&path, false).unwrap();
        fs::write(work.file("file"), b"x").unwrap();
        work.remove().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn dropping_a_work_dir_keeps_the_files_for_a_resume() {
        let path = scratch("kept");
        drop(WorkDir::open(&path, false).unwrap());
        assert!(path.exists());
    }

    #[test]
    fn a_directory_with_foreign_files_is_refused_and_left_alone() {
        let path = scratch("occupied");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("precious"), b"x").unwrap();
        for resume in [false, true] {
            let error = WorkDir::open(&path, resume).err().unwrap();
            assert!(error.to_string().contains("not empty"));
        }
        assert!(path.join("precious").exists());
    }

    #[test]
    fn an_unfinished_build_needs_resume() {
        let path = scratch("unfinished");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join(MANIFEST_FILE), b"x").unwrap();
        let error = WorkDir::open(&path, false).err().unwrap().to_string();
        assert!(error.contains("unfinished build") && error.contains("--resume"));
        assert!(WorkDir::open(&path, true).unwrap().has_manifest());
    }

    #[test]
    fn resume_on_a_new_or_empty_directory_just_starts() {
        let path = scratch("fresh");
        assert!(!WorkDir::open(&path, true).unwrap().has_manifest());
        assert!(WorkDir::open(&path, true).is_ok());
    }

    #[test]
    fn an_uncreatable_directory_gives_a_clear_error() {
        let blocker = scratch("blocker-file");
        fs::create_dir_all(blocker.parent().unwrap()).unwrap();
        fs::write(&blocker, b"x").unwrap();
        let error = WorkDir::open(&blocker.join("sub"), false).err().unwrap();
        assert!(error.to_string().contains("cannot create work directory"));
    }

    #[test]
    fn default_work_dir_sits_next_to_the_output() {
        assert_eq!(
            default_work_dir(Path::new("data/world.mtiles")),
            PathBuf::from("data/world.mtiles.work")
        );
    }
}
