//! Atomic file write: temp file in the same directory, fsync, replace.
//!
//! `tempfile` helps create/persist temp files but does not solve ownership,
//! stale revision or conflict — that part belongs to `write_coordinator`.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::error::Error;

/// Timing breakdown for one atomic file write, used by the benchmark command.
#[derive(Debug, Clone, Default)]
pub struct AtomicWriteTiming {
    pub writer: Duration,
    pub file_sync: Duration,
    pub replace: Duration,
    pub directory_sync: Duration,
}

/// Write content to `target` via a temp file in the same directory, then replace.
///
/// `writer` receives an already opened `File` and writes content into it.
pub fn write_atomic<F>(target: &Path, writer: F) -> Result<(), Error>
where
    F: FnOnce(&mut File) -> std::io::Result<()>,
{
    write_atomic_profiled(target, writer).map(|_| ())
}

/// Atomic write and measure serialize/write, fsync file, replace, fsync directory separately.
pub fn write_atomic_profiled<F>(target: &Path, writer: F) -> Result<AtomicWriteTiming, Error>
where
    F: FnOnce(&mut File) -> std::io::Result<()>,
{
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    let started = Instant::now();
    writer(tmp.as_file_mut())?;
    let writer = started.elapsed();

    let started = Instant::now();
    tmp.as_file_mut().sync_all()?;
    let file_sync = started.elapsed();

    // persist replaces the target; if the target exists, rename overwrites on Unix.
    let started = Instant::now();
    tmp.persist(target).map_err(|e| Error::Io(e.error))?;
    let replace = started.elapsed();

    // fsync the parent directory to make the rename entry durable.
    let started = Instant::now();
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
    let directory_sync = started.elapsed();

    Ok(AtomicWriteTiming {
        writer,
        file_sync,
        replace,
        directory_sync,
    })
}

/// Write bytes to the target, used for tests and small exports.
pub fn write_bytes(target: &Path, bytes: &[u8]) -> Result<(), Error> {
    write_atomic(target, |f| f.write_all(bytes))
}

/// Normalized path: resolve symlink if it exists, otherwise normalize the
/// parent directory + file name.
pub fn normalize(path: &Path) -> PathBuf {
    if path.exists() {
        return fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    parent.join(path.file_name().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.csv");

        write_bytes(&target, b"a\n1\n").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"a\n1\n");

        write_bytes(&target, b"a\n2\n").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"a\n2\n");
    }

    #[test]
    fn creates_missing_parent() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nested").join("out.csv");
        write_bytes(&target, b"x").unwrap();
        assert!(target.exists());
    }

    #[test]
    fn no_temp_file_left_behind() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.csv");
        write_bytes(&target, b"x").unwrap();
        let entries: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(entries.len(), 1, "chỉ còn file đích, không còn temp");
    }
}
