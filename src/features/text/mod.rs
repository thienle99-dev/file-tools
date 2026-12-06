//! UTF-8 text file operations used by Markdown and other text files.

use std::path::Path;

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

pub fn read(path: &Path, max_bytes: u64) -> Result<String, String> {
    let metadata = std::fs::metadata(path).map_err(|e| format!("io_error: {e}"))?;
    if metadata.len() > max_bytes {
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("io_error: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    String::from_utf8(bytes).map_err(|e| format!("invalid_utf8: {e}"))
}

pub fn write(coordinator: &WriteCoordinator, path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let owner = OwnerId(format!("text:{}", uuid::Uuid::new_v4()));
    coordinator
        .write(path, &owner, true, |f| f.write_all(content.as_bytes()))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn append(coordinator: &WriteCoordinator, path: &Path, content: &str, max_bytes: u64) -> Result<(), String> {
    use std::io::Write;

    let owner = OwnerId(format!("text:{}", uuid::Uuid::new_v4()));
    let key = coordinator
        .acquire(path, &owner)
        .map_err(|e| e.to_string())?;
    let current = match if key.exists() {
        read(&key, max_bytes)
    } else {
        Ok(String::new())
    } {
        Ok(content) => content,
        Err(error) => {
            coordinator.release(&key, &owner);
            return Err(error);
        }
    };
    let total = current.len() as u64 + content.len() as u64;
    if total > max_bytes {
        coordinator.release(&key, &owner);
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    let mut combined = current;
    combined.push_str(content);
    coordinator
        .write(&key, &owner, true, |f| f.write_all(combined.as_bytes()))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_utf8_and_rejects_invalid_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        std::fs::write(&path, "Xin chào\n").unwrap();
        assert_eq!(read(&path, 100).unwrap(), "Xin chào\n");
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(read(&path, 100).unwrap_err().starts_with("invalid_utf8:"));
    }

    #[test]
    fn writes_and_appends_atomically_with_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("note.md");
        let coordinator = WriteCoordinator::new();
        write(&coordinator, &path, "Hello").unwrap();
        append(&coordinator, &path, "!", 6).unwrap();
        assert_eq!(read(&path, 6).unwrap(), "Hello!");
        assert!(append(&coordinator, &path, "?", 6)
            .unwrap_err()
            .starts_with("file_too_large:"));
    }

    #[test]
    fn concurrent_appends_do_not_overwrite_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        let coordinator = std::sync::Arc::new(WriteCoordinator::new());
        write(&coordinator, &path, "").unwrap();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let coordinator = coordinator.clone();
                let path = path.clone();
                std::thread::spawn(move || append(&coordinator, &path, "x", 100))
            })
            .collect();
        let mut succeeded = 0;
        for handle in handles {
            if handle.join().unwrap().is_ok() {
                succeeded += 1;
            }
        }
        assert!(succeeded > 0);
        assert_eq!(read(&path, 100).unwrap(), "x".repeat(succeeded));
    }
}
