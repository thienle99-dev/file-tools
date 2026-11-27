//! Quyền ghi theo đích, identity và fingerprint.
//!
//! Mỗi file đích trong process chỉ có **một** owner được quyền ghi. Owner thứ
//! hai yêu cầu cùng đích nhận `file_conflict`. Fingerprint BLAKE3 phát hiện
//! file bị sửa ngoài trước khi replace.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::error::Error;
use crate::shared::file_io::atomic_write;

/// Định danh owner quyền ghi. Phân biệt được feature và session/request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OwnerId(pub String);

impl OwnerId {
    pub fn csv_session(session_id: &str) -> Self {
        Self(format!("csv:{session_id}"))
    }
}

/// Fingerprint nội dung file. `None` nghĩa là file chưa tồn tại.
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
    let mut file = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(Fingerprint::Blake3(hasher.finalize().to_hex().to_string()))
}

#[derive(Debug, Default)]
struct Inner {
    owners: HashMap<PathBuf, OwnerId>,
    fingerprints: HashMap<PathBuf, Fingerprint>,
}

/// Bộ điều phối ghi dùng chung toàn server.
#[derive(Debug, Default)]
pub struct WriteCoordinator {
    inner: Mutex<Inner>,
}

impl WriteCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Giữ quyền ghi cho `owner` trên `path`. Lỗi nếu owner khác đang giữ.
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

    /// Nhả quyền ghi nếu `owner` đang giữ.
    pub fn release(&self, path: &Path, owner: &OwnerId) {
        let key = atomic_write::normalize(path);
        let mut inner = self.inner.lock().expect("coordinator lock");
        if inner.owners.get(&key) == Some(owner) {
            inner.owners.remove(&key);
        }
    }

    /// Ghi nhận fingerprint hiện tại của đích (khi load hoặc nhận đích ghi).
    pub fn remember(&self, path: &Path) -> Result<(), Error> {
        let key = atomic_write::normalize(path);
        let fp = fingerprint_of(&key)?;
        let mut inner = self.inner.lock().expect("coordinator lock");
        inner.fingerprints.insert(key, fp);
        Ok(())
    }

    /// Ghi atomic dưới quyền của `owner`.
    ///
    /// `release_after = false` giữ quyền sau khi ghi (đích gắn với session).
    /// `release_after = true` nhả quyền ngay (export một lần).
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
        let key = self.acquire(path, owner)?;
        let result = (|| {
            // Kiểm tra file chưa bị sửa ngoài kể từ lần ghi nhận.
            {
                let inner = self.inner.lock().expect("coordinator lock");
                if let Some(expected) = inner.fingerprints.get(&key) {
                    let actual = fingerprint_of(&key)?;
                    if &actual != expected {
                        return Err(Error::FileConflict {
                            path: key.clone(),
                            reason: "file đã bị sửa/xoá/thay thế bên ngoài".to_string(),
                        });
                    }
                }
            }

            atomic_write::write_atomic(&key, writer)?;

            let fp = fingerprint_of(&key)?;
            let mut inner = self.inner.lock().expect("coordinator lock");
            inner.fingerprints.insert(key.clone(), fp);
            Ok(key.clone())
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
        // Owner đã nhả, owner khác ghi được.
        c.write(&target, &b, true, |f| f.write_all(b"y")).unwrap();
    }
}
