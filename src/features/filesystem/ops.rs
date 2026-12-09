//! Filesystem operations guarded by an allowlist.
//!
//! All functions take a [`PathGuard`] and resolve every path through it before
//! touching the disk. Writes go through the shared write coordinator so they are
//! atomic and respect the server-wide per-target lock.

use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

use super::paths::{FsError, PathGuard};

/// Default byte cap for `read_file`.
pub const DEFAULT_READ_BYTES: u64 = 10 * 1024 * 1024;
/// Hard byte cap for `read_file`; `max_bytes` cannot exceed it.
pub const MAX_READ_BYTES: u64 = 50 * 1024 * 1024;
/// Default entry cap for `list_files` and `search_files`.
pub const DEFAULT_LIST_LIMIT: usize = 500;
/// Hard entry cap for `list_files` and `search_files`.
pub const MAX_LIST_LIMIT: usize = 5000;

/// One directory entry returned by `list_files` and `search_files`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    /// `file`, `directory`, `symlink` or `other`.
    pub kind: &'static str,
    pub size_bytes: Option<u64>,
    pub modified_ms: Option<u64>,
}

/// Result of a listing or name search.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ListResult {
    pub entries: Vec<Entry>,
    pub truncated: bool,
}

/// Metadata returned by `get_file_info`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FileInfoResult {
    pub path: String,
    /// `file`, `directory` or `other`.
    pub kind: &'static str,
    pub size_bytes: u64,
    pub modified_ms: Option<u64>,
    pub readonly: bool,
    pub extension: Option<String>,
    pub is_symlink: bool,
}

/// Result of `read_file`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ReadResult {
    pub path: String,
    pub content: String,
    pub bytes: u64,
}

fn kind_of(file_type: &std::fs::FileType) -> &'static str {
    if file_type.is_file() {
        "file"
    } else if file_type.is_dir() {
        "directory"
    } else if file_type.is_symlink() {
        "symlink"
    } else {
        "other"
    }
}

fn modified_ms(metadata: &std::fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
}

fn entry_for(path: &Path, file_type: &std::fs::FileType) -> Result<Entry, FsError> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|error| FsError::Io(error.to_string()))?;
    Ok(Entry {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        kind: kind_of(file_type),
        size_bytes: file_type.is_file().then_some(metadata.len()),
        modified_ms: modified_ms(&metadata),
    })
}

fn clamp_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(DEFAULT_LIST_LIMIT).clamp(1, MAX_LIST_LIMIT)
}

/// Walk `root` without following symlinks, collecting entries whose name passes
/// `filter`. Directories are always descended into when `recursive` is set, even
/// when their own name does not match.
fn collect_entries(
    root: &Path,
    recursive: bool,
    include_hidden: bool,
    limit: usize,
    filter: impl Fn(&str) -> bool,
) -> Result<(Vec<Entry>, bool), FsError> {
    let mut pending = vec![root.to_path_buf()];
    let mut entries = Vec::new();
    let mut truncated = false;
    'outer: while let Some(current) = pending.pop() {
        let mut dir_entries = std::fs::read_dir(&current)
            .map_err(|error| FsError::Io(error.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| FsError::Io(error.to_string()))?;
        dir_entries.sort_by_key(|entry| entry.file_name());
        for entry in dir_entries {
            let file_type = entry
                .file_type()
                .map_err(|error| FsError::Io(error.to_string()))?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') && !include_hidden {
                continue;
            }
            if filter(&name) {
                if entries.len() >= limit {
                    truncated = true;
                    break 'outer;
                }
                entries.push(entry_for(&path, &file_type)?);
            }
            if recursive && file_type.is_dir() {
                pending.push(path);
            }
        }
    }
    entries.sort_by(|left, right| left.path.cmp(&right.path));
    Ok((entries, truncated))
}

/// List entries directly inside `path`, or recursively when `recursive` is set.
pub fn list_files(
    guard: &PathGuard,
    raw: &str,
    recursive: bool,
    include_hidden: bool,
    limit: Option<usize>,
) -> Result<ListResult, FsError> {
    let root = guard.resolve_existing(raw)?;
    if !root.is_dir() {
        return Err(FsError::NotADirectory(format!(
            "{} không phải thư mục",
            root.display()
        )));
    }
    let (entries, truncated) =
        collect_entries(&root, recursive, include_hidden, clamp_limit(limit), |_| {
            true
        })?;
    Ok(ListResult { entries, truncated })
}

/// Find files and directories whose name contains `query` (case-insensitive).
pub fn search_files(
    guard: &PathGuard,
    raw: &str,
    query: &str,
    recursive: bool,
    include_hidden: bool,
    limit: Option<usize>,
) -> Result<ListResult, FsError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(FsError::InvalidQuery("query rỗng".into()));
    }
    let needle = query.to_lowercase();
    let root = guard.resolve_existing(raw)?;
    if !root.is_dir() {
        return Err(FsError::NotADirectory(format!(
            "{} không phải thư mục",
            root.display()
        )));
    }
    let (entries, truncated) = collect_entries(
        &root,
        recursive,
        include_hidden,
        clamp_limit(limit),
        |name| name.to_lowercase().contains(&needle),
    )?;
    Ok(ListResult { entries, truncated })
}

/// Metadata for one path. Never returns file content.
pub fn get_file_info(guard: &PathGuard, raw: &str) -> Result<FileInfoResult, FsError> {
    let path = guard.resolve_existing(raw)?;
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::Io(error.to_string()))?;
    let is_symlink = std::fs::symlink_metadata(raw)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false);
    Ok(FileInfoResult {
        path: path.to_string_lossy().into_owned(),
        kind: if metadata.is_file() {
            "file"
        } else if metadata.is_dir() {
            "directory"
        } else {
            "other"
        },
        size_bytes: metadata.len(),
        modified_ms: modified_ms(&metadata),
        readonly: metadata.permissions().readonly(),
        extension: path
            .extension()
            .map(|extension| extension.to_string_lossy().into_owned()),
        is_symlink,
    })
}

/// Read a UTF-8 text file, rejecting files over the byte limit before loading.
pub fn read_file(
    guard: &PathGuard,
    raw: &str,
    max_bytes: Option<u64>,
) -> Result<ReadResult, FsError> {
    let path = guard.resolve_existing(raw)?;
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::Io(error.to_string()))?;
    if !metadata.is_file() {
        return Err(FsError::NotAFile(format!(
            "{} không phải file",
            path.display()
        )));
    }
    let limit = max_bytes
        .unwrap_or(DEFAULT_READ_BYTES)
        .clamp(1, MAX_READ_BYTES);
    if metadata.len() > limit {
        return Err(FsError::FileTooLarge(format!("vượt trần {limit} byte")));
    }
    let bytes = std::fs::read(&path).map_err(|error| FsError::Io(error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(FsError::FileTooLarge(format!("vượt trần {limit} byte")));
    }
    let content =
        String::from_utf8(bytes).map_err(|error| FsError::InvalidUtf8(error.to_string()))?;
    Ok(ReadResult {
        path: path.to_string_lossy().into_owned(),
        bytes: content.len() as u64,
        content,
    })
}

/// Write a UTF-8 text file atomically. Overwriting requires `overwrite: true`.
pub fn write_file(
    coordinator: &WriteCoordinator,
    guard: &PathGuard,
    raw: &str,
    content: &str,
    create_parents: bool,
    overwrite: bool,
) -> Result<u64, FsError> {
    let path = if create_parents {
        guard.resolve_for_create_dir(raw)?
    } else {
        guard.resolve_for_write(raw)?
    };
    if path.is_dir() {
        return Err(FsError::NotAFile(format!("{} là thư mục", path.display())));
    }
    if path.exists() && !overwrite {
        return Err(FsError::AlreadyExists(format!(
            "{} đã tồn tại",
            path.display()
        )));
    }
    let parent = path
        .parent()
        .ok_or_else(|| FsError::InvalidPath("đường dẫn thiếu thư mục cha".into()))?;
    if !parent.is_dir() {
        if create_parents {
            std::fs::create_dir_all(parent).map_err(|error| FsError::Io(error.to_string()))?;
        } else {
            return Err(FsError::NotFound(format!(
                "không tìm thấy thư mục cha {}",
                parent.display()
            )));
        }
    }
    use std::io::Write;
    let owner = OwnerId(format!("filesystem:{}", uuid::Uuid::new_v4()));
    coordinator
        .write(&path, &owner, true, |file| {
            file.write_all(content.as_bytes())
        })
        .map_err(|error| FsError::Io(error.to_string()))?;
    Ok(content.len() as u64)
}

/// Create a directory. Returns the resolved path and whether it was created.
pub fn create_directory(
    guard: &PathGuard,
    raw: &str,
    create_parents: bool,
) -> Result<(String, bool), FsError> {
    let path = guard.resolve_for_create_dir(raw)?;
    if path.is_dir() {
        return Ok((path.to_string_lossy().into_owned(), false));
    }
    if path.exists() {
        return Err(FsError::NotADirectory(format!(
            "{} đã tồn tại và không phải thư mục",
            path.display()
        )));
    }
    if create_parents {
        std::fs::create_dir_all(&path)
    } else {
        std::fs::create_dir(&path)
    }
    .map_err(|error| FsError::Io(error.to_string()))?;
    Ok((path.to_string_lossy().into_owned(), true))
}

/// Copy one regular file atomically. Overwriting requires `overwrite: true`.
pub fn copy_file(
    coordinator: &WriteCoordinator,
    guard: &PathGuard,
    source: &str,
    destination: &str,
    overwrite: bool,
) -> Result<(String, String, u64), FsError> {
    let source_path = guard.resolve_existing(source)?;
    let metadata =
        std::fs::metadata(&source_path).map_err(|error| FsError::Io(error.to_string()))?;
    if !metadata.is_file() {
        return Err(FsError::NotAFile(format!(
            "{} không phải file",
            source_path.display()
        )));
    }
    let destination_path = guard.resolve_for_write(destination)?;
    if destination_path.is_dir() {
        return Err(FsError::NotAFile(format!(
            "{} là thư mục",
            destination_path.display()
        )));
    }
    if destination_path.exists() && !overwrite {
        return Err(FsError::AlreadyExists(format!(
            "{} đã tồn tại",
            destination_path.display()
        )));
    }
    if source_path == destination_path {
        return Err(FsError::InvalidPath("nguồn và đích trùng nhau".into()));
    }
    let owner = OwnerId(format!("filesystem:{}", uuid::Uuid::new_v4()));
    let mut input =
        std::fs::File::open(&source_path).map_err(|error| FsError::Io(error.to_string()))?;
    coordinator
        .write(&destination_path, &owner, true, |output| {
            std::io::copy(&mut input, output).map(|_| ())
        })
        .map_err(|error| FsError::Io(error.to_string()))?;
    let bytes = std::fs::metadata(&destination_path)
        .map_err(|error| FsError::Io(error.to_string()))?
        .len();
    Ok((
        source_path.to_string_lossy().into_owned(),
        destination_path.to_string_lossy().into_owned(),
        bytes,
    ))
}

/// Move or rename one regular file. Overwriting requires `overwrite: true`.
///
/// A cross-device move falls back to copy-then-delete; the source is kept when
/// the copy fails.
pub fn move_file(
    coordinator: &WriteCoordinator,
    guard: &PathGuard,
    source: &str,
    destination: &str,
    overwrite: bool,
) -> Result<(String, String), FsError> {
    let source_path = guard.resolve_existing(source)?;
    let metadata =
        std::fs::metadata(&source_path).map_err(|error| FsError::Io(error.to_string()))?;
    if !metadata.is_file() {
        return Err(FsError::NotAFile(format!(
            "{} không phải file",
            source_path.display()
        )));
    }
    let destination_path = guard.resolve_for_write(destination)?;
    if destination_path.is_dir() {
        return Err(FsError::NotAFile(format!(
            "{} là thư mục",
            destination_path.display()
        )));
    }
    if destination_path.exists() && !overwrite {
        return Err(FsError::AlreadyExists(format!(
            "{} đã tồn tại",
            destination_path.display()
        )));
    }
    if source_path == destination_path {
        return Err(FsError::InvalidPath("nguồn và đích trùng nhau".into()));
    }
    match std::fs::rename(&source_path, &destination_path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
            let owner = OwnerId(format!("filesystem:{}", uuid::Uuid::new_v4()));
            let mut input = std::fs::File::open(&source_path)
                .map_err(|error| FsError::Io(error.to_string()))?;
            coordinator
                .write(&destination_path, &owner, true, |output| {
                    std::io::copy(&mut input, output).map(|_| ())
                })
                .map_err(|error| FsError::Io(error.to_string()))?;
            std::fs::remove_file(&source_path).map_err(|error| FsError::Io(error.to_string()))?;
        }
        Err(error) => return Err(FsError::Io(error.to_string())),
    }
    Ok((
        source_path.to_string_lossy().into_owned(),
        destination_path.to_string_lossy().into_owned(),
    ))
}

/// Delete one regular file. Requires `confirm: true`; directories and symlinks
/// are refused.
pub fn delete_file(guard: &PathGuard, raw: &str, confirm: bool) -> Result<String, FsError> {
    if !confirm {
        return Err(FsError::ConfirmationRequired(
            "delete_file cần confirm: true".into(),
        ));
    }
    let path = guard.resolve_existing(raw)?;
    let link_metadata =
        std::fs::symlink_metadata(raw).map_err(|error| FsError::Io(error.to_string()))?;
    if link_metadata.file_type().is_symlink() {
        return Err(FsError::NotAFile(format!(
            "{} là symlink; chỉ xóa file thường",
            path.display()
        )));
    }
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::Io(error.to_string()))?;
    if !metadata.is_file() {
        return Err(FsError::NotAFile(format!(
            "{} không phải file thường",
            path.display()
        )));
    }
    std::fs::remove_file(&path).map_err(|error| FsError::Io(error.to_string()))?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard(root: &Path) -> PathGuard {
        PathGuard::new(vec![root.to_path_buf()]).unwrap()
    }

    fn coordinator() -> WriteCoordinator {
        WriteCoordinator::new()
    }

    #[test]
    fn lists_entries_with_kind_and_respects_hidden_and_limit() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        std::fs::write(dir.path().join(".hidden"), "h").unwrap();
        let guard = guard(dir.path());

        let visible = list_files(&guard, dir.path().to_str().unwrap(), false, false, None).unwrap();
        assert_eq!(visible.entries.len(), 2);
        assert!(visible
            .entries
            .iter()
            .any(|entry| entry.kind == "directory"));
        assert!(!visible.entries.iter().any(|entry| entry.name == ".hidden"));

        let hidden = list_files(&guard, dir.path().to_str().unwrap(), false, true, None).unwrap();
        assert_eq!(hidden.entries.len(), 3);

        let limited =
            list_files(&guard, dir.path().to_str().unwrap(), false, true, Some(1)).unwrap();
        assert_eq!(limited.entries.len(), 1);
        assert!(limited.truncated);
    }

    #[test]
    fn recursive_listing_does_not_follow_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "no").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/inside.txt"), "yes").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
        let guard = guard(dir.path());
        let result = list_files(&guard, dir.path().to_str().unwrap(), true, false, None).unwrap();
        assert!(result
            .entries
            .iter()
            .any(|entry| entry.name == "inside.txt"));
        assert!(!result
            .entries
            .iter()
            .any(|entry| entry.name == "secret.txt"));
        #[cfg(unix)]
        assert!(result
            .entries
            .iter()
            .any(|entry| entry.name == "link" && entry.kind == "symlink"));
    }

    #[test]
    fn search_matches_names_case_insensitively() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Report.TXT"), "x").unwrap();
        std::fs::write(dir.path().join("other.md"), "y").unwrap();
        let guard = guard(dir.path());
        let result = search_files(
            &guard,
            dir.path().to_str().unwrap(),
            "report",
            false,
            false,
            None,
        )
        .unwrap();
        assert_eq!(result.entries.len(), 1);
        assert_eq!(result.entries[0].name, "Report.TXT");
        assert_eq!(
            search_files(
                &guard,
                dir.path().to_str().unwrap(),
                " ",
                false,
                false,
                None
            )
            .unwrap_err()
            .code(),
            "invalid_query"
        );
    }

    #[test]
    fn read_enforces_byte_limit_and_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let text = dir.path().join("note.txt");
        std::fs::write(&text, "Xin chào").unwrap();
        let read = read_file(&guard, text.to_str().unwrap(), None).unwrap();
        assert_eq!(read.content, "Xin chào");
        assert_eq!(
            read_file(&guard, text.to_str().unwrap(), Some(2))
                .unwrap_err()
                .code(),
            "file_too_large"
        );
        let binary = dir.path().join("binary.bin");
        std::fs::write(&binary, [0xff, 0xfe]).unwrap();
        assert_eq!(
            read_file(&guard, binary.to_str().unwrap(), None)
                .unwrap_err()
                .code(),
            "invalid_utf8"
        );
        assert_eq!(
            read_file(&guard, dir.path().to_str().unwrap(), None)
                .unwrap_err()
                .code(),
            "not_a_file"
        );
    }

    #[test]
    fn write_requires_overwrite_and_can_create_parents() {
        let dir = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let coordinator = coordinator();
        let path = dir.path().join("nested").join("note.txt");
        let written = write_file(
            &coordinator,
            &guard,
            path.to_str().unwrap(),
            "hello",
            true,
            false,
        )
        .unwrap();
        assert_eq!(written, 5);
        assert_eq!(
            write_file(
                &coordinator,
                &guard,
                path.to_str().unwrap(),
                "again",
                true,
                false
            )
            .unwrap_err()
            .code(),
            "already_exists"
        );
        write_file(
            &coordinator,
            &guard,
            path.to_str().unwrap(),
            "again",
            true,
            true,
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "again");
    }

    #[test]
    fn create_copy_move_and_delete_follow_the_contract() {
        let dir = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let coordinator = coordinator();
        let created = dir.path().join("a").join("b");
        let (path, made) = create_directory(&guard, created.to_str().unwrap(), true).unwrap();
        assert!(made);
        assert_eq!(
            path,
            std::fs::canonicalize(&created).unwrap().to_string_lossy()
        );
        let (_, made_again) = create_directory(&guard, created.to_str().unwrap(), true).unwrap();
        assert!(!made_again);

        let source = dir.path().join("source.txt");
        std::fs::write(&source, "payload").unwrap();
        let copy = dir.path().join("copy.txt");
        let (_, _, bytes) = copy_file(
            &coordinator,
            &guard,
            source.to_str().unwrap(),
            copy.to_str().unwrap(),
            false,
        )
        .unwrap();
        assert_eq!(bytes, 7);
        assert_eq!(
            copy_file(
                &coordinator,
                &guard,
                source.to_str().unwrap(),
                copy.to_str().unwrap(),
                false
            )
            .unwrap_err()
            .code(),
            "already_exists"
        );

        let moved = dir.path().join("moved.txt");
        move_file(
            &coordinator,
            &guard,
            copy.to_str().unwrap(),
            moved.to_str().unwrap(),
            false,
        )
        .unwrap();
        assert!(!copy.exists());
        assert!(moved.exists());

        assert_eq!(
            delete_file(&guard, moved.to_str().unwrap(), false)
                .unwrap_err()
                .code(),
            "confirmation_required"
        );
        assert_eq!(
            delete_file(&guard, moved.to_str().unwrap(), true).unwrap(),
            std::fs::canonicalize(dir.path())
                .unwrap()
                .join("moved.txt")
                .to_string_lossy()
        );
        assert!(!moved.exists());
        assert_eq!(
            delete_file(&guard, moved.to_str().unwrap(), true)
                .unwrap_err()
                .code(),
            "not_found"
        );
    }

    #[test]
    fn delete_refuses_directories_and_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        assert_eq!(
            delete_file(&guard, sub.to_str().unwrap(), true)
                .unwrap_err()
                .code(),
            "not_a_file"
        );
        #[cfg(unix)]
        {
            let target = dir.path().join("target.txt");
            std::fs::write(&target, "x").unwrap();
            let link = dir.path().join("link.txt");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert_eq!(
                delete_file(&guard, link.to_str().unwrap(), true)
                    .unwrap_err()
                    .code(),
                "not_a_file"
            );
            assert!(target.exists());
        }
    }

    #[test]
    fn operations_reject_paths_outside_the_allowlist() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let coordinator = coordinator();
        let outside_file = outside.path().join("secret.txt");
        std::fs::write(&outside_file, "no").unwrap();
        let raw = outside_file.to_str().unwrap();
        assert_eq!(
            read_file(&guard, raw, None).unwrap_err().code(),
            "path_not_allowed"
        );
        assert_eq!(
            get_file_info(&guard, raw).unwrap_err().code(),
            "path_not_allowed"
        );
        assert_eq!(
            write_file(&coordinator, &guard, raw, "x", false, true)
                .unwrap_err()
                .code(),
            "path_not_allowed"
        );
        assert_eq!(
            delete_file(&guard, raw, true).unwrap_err().code(),
            "path_not_allowed"
        );
    }
}
