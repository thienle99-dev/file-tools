//! Ghi file atomic: temp file cùng thư mục, fsync, replace.
//!
//! `tempfile` giúp tạo/persist file tạm nhưng không giải quyết ownership,
//! stale revision hay conflict — phần đó thuộc `write_coordinator`.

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

/// Ghi nội dung vào `target` qua file tạm cùng thư mục, rồi replace.
///
/// `writer` nhận một `File` đã mở và ghi nội dung vào đó.
pub fn write_atomic<F>(target: &Path, writer: F) -> Result<(), Error>
where
    F: FnOnce(&mut File) -> std::io::Result<()>,
{
    write_atomic_profiled(target, writer).map(|_| ())
}

/// Ghi atomic và đo riêng serialize/write, fsync file, replace, fsync thư mục.
pub fn write_atomic_profiled<F>(
    target: &Path,
    writer: F,
) -> Result<AtomicWriteTiming, Error>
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

    // persist thay thế đích; nếu đích tồn tại, rename ghi đè trên Unix.
    let started = Instant::now();
    tmp.persist(target).map_err(|e| Error::Io(e.error))?;
    let replace = started.elapsed();

    // fsync thư mục cha để bền vững entry rename.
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

/// Ghi bytes vào đích, dùng cho test và export nhỏ.
pub fn write_bytes(target: &Path, bytes: &[u8]) -> Result<(), Error> {
    write_atomic(target, |f| f.write_all(bytes))
}

/// Đường dẫn chuẩn hoá: resolve symlink nếu tồn tại, nếu không thì chuẩn hoá
/// thư mục cha + tên file.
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
