//! Write ownership per target, identity and fingerprint.
//!
//! Each target file in the process has **one** owner allowed to write. A second
//! owner requesting the same target gets `file_conflict`. A BLAKE3 fingerprint
//! detects external modification before replace.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::error::Error;
use crate::shared::file_io::atomic_write;

/// Breakdown of the file-write path, exposed to the benchmark command.
#[derive(Debug, Clone, Default)]
pub struct WriteTiming {
    pub acquire: Duration,
    pub fingerprint_before: Duration,
    pub writer: Duration,
    pub file_sync: Duration,
    pub replace: Duration,
    pub directory_sync: Duration,
    pub fingerprint_after: Duration,
}

/// Write-ownership owner identifier. Distinguishes feature and session/request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OwnerId(pub String);

impl OwnerId {
    pub fn csv_session(session_id: &str) -> Self {
        Self(format!("csv:{session_id}"))
    }
}

/// File content fingerprint. `None` means the file does not exist yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fingerprint {
    Missing,
    Blake3(String),
}

fn fingerprint_of(path: &Path) -> std::io::Result<Fingerprint> {
    use std::io::Read;

    if !path.exists() {
        return Ok(Fingerprint::Missing);
    }
    const BUFFER_SIZE: usize = 32 * 1024 * 1024;
    const PARALLEL_THRESHOLD: usize = 128 * 1024;

    let mut file = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    // Avoid a 32 MiB allocation for the common small-file case while retaining
    // the large chunk size used for parallel hashing of large files.
    let file_len = file.metadata()?.len();
    let buffer_size = file_len
        .clamp(64 * 1024, BUFFER_SIZE as u64)
        .min(usize::MAX as u64) as usize;
    let mut buffer = vec![0; buffer_size];
    loop {
        let bytes_read = file.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }
        let chunk = &buffer[..bytes_read];
        if bytes_read >= PARALLEL_THRESHOLD {
            hasher.update_rayon(chunk);
        } else {
            hasher.update(chunk);
        }
    }
    Ok(Fingerprint::Blake3(hasher.finalize().to_hex().to_string()))
}

/// Fingerprint a file so callers can validate/reuse a cached read without
/// hashing the same source a second time when registering it with the coordinator.
pub(crate) fn fingerprint_path(path: &Path) -> std::io::Result<Fingerprint> {
    fingerprint_of(path)
}

#[derive(Debug, Default)]
struct Inner {
    owners: HashMap<PathBuf, OwnerId>,
    fingerprints: HashMap<PathBuf, Fingerprint>,
}

/// Server-wide shared write coordinator.
#[derive(Debug, Default)]
pub struct WriteCoordinator {
    inner: Mutex<Inner>,
}

impl WriteCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Hold write ownership for `owner` on `path`. Errors if another owner holds it.
    pub fn acquire(&self, path: &Path, owner: &OwnerId) -> Result<PathBuf, Error> {
        let key = atomic_write::normalize(path);
        let mut inner = self.inner.lock().expect("coordinator lock");
        match inner.owners.get(&key) {
            Some(current) if current != owner => Err(Error::FileConflict {
                path: key.clone(),
                reason: format!("đang thuộc owner {}", current.0),
            }),
            _ => {
                inner.owners.insert(key.clone(), owner.clone());
                Ok(key)
            }
        }
    }

    /// Release write ownership if `owner` holds it.
    pub fn release(&self, path: &Path, owner: &OwnerId) {
        let key = atomic_write::normalize(path);
        let mut inner = self.inner.lock().expect("coordinator lock");
        if inner.owners.get(&key) == Some(owner) {
            inner.owners.remove(&key);
        }
    }

    /// Record the target's current fingerprint (on load or when taking a write target).
    pub fn remember(&self, path: &Path) -> Result<(), Error> {
        let key = atomic_write::normalize(path);
        let fp = fingerprint_of(&key)?;
        self.remember_with_fingerprint(&key, fp);
        Ok(())
    }

    /// Store an already computed fingerprint for a source file.
    pub(crate) fn remember_with_fingerprint(&self, path: &Path, fp: Fingerprint) {
        let key = atomic_write::normalize(path);
        let mut inner = self.inner.lock().expect("coordinator lock");
        inner.fingerprints.insert(key, fp);
    }

    /// Atomic write under `owner`'s ownership.
    ///
    /// `release_after = false` keeps ownership after writing (target tied to a session).
    /// `release_after = true` releases immediately (one-off export).
    pub fn write<F>(
        &self,
        path: &Path,
        owner: &OwnerId,
        release_after: bool,
        writer: F,
    ) -> Result<PathBuf, Error>
    where
        F: FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    {
        self.write_profiled(path, owner, release_after, writer)
            .map(|(key, _)| key)
    }

    /// Atomic write returning a per-stage timing breakdown.
    pub fn write_profiled<F>(
        &self,
        path: &Path,
        owner: &OwnerId,
        release_after: bool,
        writer: F,
    ) -> Result<(PathBuf, WriteTiming), Error>
    where
        F: FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    {
        let mut timing = WriteTiming::default();
        let started = Instant::now();
        let key = self.acquire(path, owner)?;
        timing.acquire = started.elapsed();
        let result = (|| {
            // Check the file was not modified externally since it was recorded.
            let expected = {
                let inner = self.inner.lock().expect("coordinator lock");
                inner.fingerprints.get(&key).cloned()
            };
            let started = Instant::now();
            if let Some(expected) = expected {
                let actual = fingerprint_of(&key)?;
                if actual != expected {
                    return Err(Error::FileConflict {
                        path: key.clone(),
                        reason: "file đã bị sửa/xoá/thay thế bên ngoài".to_string(),
                    });
                }
            }
            timing.fingerprint_before = started.elapsed();

            let atomic = atomic_write::write_atomic_profiled(&key, writer)?;
            timing.writer = atomic.writer;
            timing.file_sync = atomic.file_sync;
            timing.replace = atomic.replace;
            timing.directory_sync = atomic.directory_sync;

            let started = Instant::now();
            let fp = fingerprint_of(&key)?;
            timing.fingerprint_after = started.elapsed();
            let mut inner = self.inner.lock().expect("coordinator lock");
            inner.fingerprints.insert(key.clone(), fp);
            Ok((key.clone(), timing.clone()))
        })();

        if release_after {
            self.release(path, owner);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_text(
        c: &WriteCoordinator,
        path: &Path,
        owner: &OwnerId,
        text: &str,
    ) -> Result<PathBuf, Error> {
        c.write(path, owner, false, |f| f.write_all(text.as_bytes()))
    }

    #[test]
    fn second_owner_gets_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("shared.csv");
        let c = WriteCoordinator::new();
        let a = OwnerId::csv_session("a");
        let b = OwnerId::csv_session("b");

        write_text(&c, &target, &a, "a\n1\n").unwrap();
        let err = write_text(&c, &target, &b, "a\n2\n").unwrap_err();
        assert_eq!(err.code(), crate::error::codes::FILE_CONFLICT);
    }

    #[test]
    fn same_owner_can_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("own.csv");
        let c = WriteCoordinator::new();
        let a = OwnerId::csv_session("a");

        write_text(&c, &target, &a, "a\n1\n").unwrap();
        write_text(&c, &target, &a, "a\n2\n").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "a\n2\n");
    }

    #[test]
    fn detects_external_modification() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("ext.csv");
        let c = WriteCoordinator::new();
        let a = OwnerId::csv_session("a");

        write_text(&c, &target, &a, "a\n1\n").unwrap();
        std::fs::write(&target, "a\n999\n").unwrap();

        let err = write_text(&c, &target, &a, "a\n2\n").unwrap_err();
        assert_eq!(err.code(), crate::error::codes::FILE_CONFLICT);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "a\n999\n");
    }

    #[test]
    fn one_shot_export_releases_owner() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("once.csv");
        let c = WriteCoordinator::new();
        let a = OwnerId::csv_session("a");
        let b = OwnerId::csv_session("b");

        c.write(&target, &a, true, |f| f.write_all(b"x")).unwrap();
        // Owner released, another owner can write.
        c.write(&target, &b, true, |f| f.write_all(b"y")).unwrap();
    }
}
