use super::*;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArchiveEntryInfo {
    pub path: String,
    pub size_bytes: u64,
    pub directory: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArchiveFilesResult {
    pub operation: String,
    pub archive_path: String,
    pub entries: Vec<ArchiveEntryInfo>,
    pub bytes: u64,
    pub applied: bool,
}

const MAX_ARCHIVE_ENTRIES: usize = 1000;
const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;

#[allow(clippy::too_many_arguments)]
pub fn archive_files(
    coordinator: &WriteCoordinator,
    operation: &str,
    archive_path: &Path,
    source_paths: &[std::path::PathBuf],
    destination_directory: Option<&Path>,
    max_file_bytes: u64,
    dry_run: bool,
    overwrite: bool,
) -> Result<ArchiveFilesResult, String> {
    match operation {
        "create" => create_zip_archive(
            coordinator,
            archive_path,
            source_paths,
            max_file_bytes.min(MAX_ARCHIVE_BYTES),
            dry_run,
            overwrite,
        ),
        "extract" => extract_zip_archive(
            coordinator,
            archive_path,
            destination_directory
                .ok_or_else(|| "missing_destination_directory: required for extract".to_string())?,
            max_file_bytes.min(MAX_ARCHIVE_BYTES),
            dry_run,
        ),
        _ => Err("invalid_operation: expected create or extract".into()),
    }
}

fn create_zip_archive(
    coordinator: &WriteCoordinator,
    archive_path: &Path,
    source_paths: &[std::path::PathBuf],
    max_bytes: u64,
    dry_run: bool,
    overwrite: bool,
) -> Result<ArchiveFilesResult, String> {
    use std::io::{Read, Write};
    if source_paths.is_empty() || source_paths.len() > MAX_ARCHIVE_ENTRIES {
        return Err("invalid_file_count: provide between 1 and 1000 source files".into());
    }
    if archive_path.exists() && !overwrite {
        return Err("destination_exists: overwrite must be enabled".into());
    }
    let mut names = std::collections::HashSet::new();
    let mut entries = Vec::with_capacity(source_paths.len());
    let mut total = 0u64;
    for path in source_paths {
        let metadata = regular_file_metadata(path)?;
        total = total
            .checked_add(metadata.len())
            .ok_or_else(|| "archive_too_large: size overflow".to_string())?;
        if total > max_bytes {
            return Err(format!("archive_too_large: exceeds {max_bytes} bytes"));
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| "invalid_archive_name: source filename is not UTF-8".to_string())?
            .to_string();
        if !names.insert(name.clone()) {
            return Err("duplicate_archive_name: source basenames must be unique".into());
        }
        entries.push(ArchiveEntryInfo {
            path: name,
            size_bytes: metadata.len(),
            directory: false,
        });
    }
    if dry_run {
        return Ok(ArchiveFilesResult {
            operation: "create".into(),
            archive_path: archive_path.to_string_lossy().into_owned(),
            entries,
            bytes: total,
            applied: false,
        });
    }
    let owner = OwnerId(format!("file-archive:{}", uuid::Uuid::new_v4()));
    let write_result = coordinator.write(archive_path, &owner, true, |output| {
        if archive_path.exists() && !overwrite {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "destination_exists",
            ));
        }
        let cursor = std::io::Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut written = 0u64;
        for (path, entry) in source_paths.iter().zip(&entries) {
            writer
                .start_file(&entry.path, options)
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            let mut source = std::fs::File::open(path)?;
            let remaining = max_bytes.saturating_sub(written);
            let copied = std::io::copy(
                &mut std::io::Read::by_ref(&mut source).take(remaining.saturating_add(1)),
                &mut writer,
            )?;
            written = written.saturating_add(copied);
            if written > max_bytes {
                return Err(std::io::Error::other("archive_too_large"));
            }
        }
        let cursor = writer
            .finish()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        if cursor.get_ref().len() as u64 > max_bytes {
            return Err(std::io::Error::other("archive_too_large"));
        }
        output.write_all(cursor.get_ref())
    });
    write_result.map_err(|error| format!("archive_write_error: {error}"))?;
    Ok(ArchiveFilesResult {
        operation: "create".into(),
        archive_path: archive_path.to_string_lossy().into_owned(),
        entries,
        bytes: total,
        applied: true,
    })
}

fn extract_zip_archive(
    coordinator: &WriteCoordinator,
    archive_path: &Path,
    destination_directory: &Path,
    max_bytes: u64,
    dry_run: bool,
) -> Result<ArchiveFilesResult, String> {
    use std::io::Read;
    let archive_metadata = regular_file_metadata(archive_path)?;
    if archive_metadata.len() > max_bytes {
        return Err(format!("file_too_large: exceeds {max_bytes} bytes"));
    }
    validate_extraction_root(destination_directory)?;
    let file = std::fs::File::open(archive_path).map_err(|e| format!("io_error: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid_archive: {e}"))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err("archive_too_many_entries: exceeds 1000 entries".into());
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut seen = std::collections::HashSet::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|e| format!("invalid_archive: {e}"))?;
        let relative = entry
            .enclosed_name()
            .ok_or_else(|| "unsafe_archive_path: entry escapes destination".to_string())?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("unsupported_archive_entry: symlinks are not extracted".into());
        }
        let normalized = relative.to_string_lossy().replace('\\', "/");
        if !seen.insert(normalized.clone()) {
            return Err("duplicate_archive_path: archive entries collide".into());
        }
        total = total
            .checked_add(entry.size())
            .ok_or_else(|| "archive_too_large: size overflow".to_string())?;
        if total > max_bytes {
            return Err(format!("archive_too_large: exceeds {max_bytes} bytes"));
        }
        let target = destination_directory.join(&relative);
        validate_existing_extraction_path(destination_directory, &relative, entry.is_dir())?;
        entries.push(ArchiveEntryInfo {
            path: normalized,
            size_bytes: entry.size(),
            directory: entry.is_dir(),
        });
        if !target.starts_with(destination_directory) {
            return Err("unsafe_archive_path: entry escapes destination".into());
        }
    }
    if dry_run {
        return Ok(ArchiveFilesResult {
            operation: "extract".into(),
            archive_path: archive_path.to_string_lossy().into_owned(),
            entries,
            bytes: total,
            applied: false,
        });
    }
    let mut created_files = Vec::new();
    let mut created_directories = Vec::new();
    let root_missing: Vec<_> = destination_directory
        .ancestors()
        .take_while(|path| !path.exists())
        .map(Path::to_path_buf)
        .collect();
    std::fs::create_dir_all(destination_directory).map_err(|e| format!("io_error: {e}"))?;
    created_directories.extend(root_missing);
    let extraction = (|| {
        let file = std::fs::File::open(archive_path).map_err(|e| format!("io_error: {e}"))?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|e| format!("invalid_archive: {e}"))?;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|e| format!("invalid_archive: {e}"))?;
            let relative = entry
                .enclosed_name()
                .ok_or_else(|| "unsafe_archive_path: entry escapes destination".to_string())?;
            let target = destination_directory.join(relative);
            if entry.is_dir() {
                create_archive_directories(
                    destination_directory,
                    &target,
                    &mut created_directories,
                )?;
                continue;
            }
            let parent = target
                .parent()
                .ok_or_else(|| "invalid_archive_path".to_string())?;
            create_archive_directories(destination_directory, parent, &mut created_directories)?;
            let owner = OwnerId(format!("file-extract:{}", uuid::Uuid::new_v4()));
            let key = coordinator
                .acquire(&target, &owner)
                .map_err(|e| e.to_string())?;
            let output = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&key)
                .map_err(|e| {
                    coordinator.release(&key, &owner);
                    format!("extract_write_error: {e}")
                })?;
            let mut output = output;
            created_files.push(key.clone());
            let entry_size = entry.size();
            let copy_result = std::io::copy(
                &mut entry.by_ref().take(entry_size.saturating_add(1)),
                &mut output,
            );
            coordinator.release(&key, &owner);
            let copied = copy_result.map_err(|e| format!("extract_write_error: {e}"))?;
            if copied != entry_size {
                let _ = std::fs::remove_file(&key);
                created_files.pop();
                return Err("invalid_archive: entry size mismatch".into());
            }
        }
        Ok(())
    })();
    if let Err(error) = extraction {
        for path in created_files.iter().rev() {
            let _ = std::fs::remove_file(path);
        }
        created_directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        created_directories.dedup();
        for path in &created_directories {
            let _ = std::fs::remove_dir(path);
        }
        return Err(error);
    }
    Ok(ArchiveFilesResult {
        operation: "extract".into(),
        archive_path: archive_path.to_string_lossy().into_owned(),
        entries,
        bytes: total,
        applied: true,
    })
}

pub(super) fn validate_extraction_root(root: &Path) -> Result<(), String> {
    let mut current = std::path::PathBuf::new();
    for component in root.components() {
        current.push(component);
        if let Ok(metadata) = std::fs::symlink_metadata(&current) {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err("unsafe_destination: path contains a symlink or non-directory".into());
            }
        }
    }
    Ok(())
}

fn validate_existing_extraction_path(
    root: &Path,
    relative: &Path,
    is_directory: bool,
) -> Result<(), String> {
    let mut current = root.to_path_buf();
    let components: Vec<_> = relative.components().collect();
    for (index, component) in components.iter().enumerate() {
        current.push(component.as_os_str());
        if let Ok(metadata) = std::fs::symlink_metadata(&current) {
            let is_last = index + 1 == components.len();
            if metadata.file_type().is_symlink() {
                return Err("unsafe_destination: path contains a symlink".into());
            }
            if is_last && is_directory && metadata.is_dir() {
                continue;
            }
            if is_last || !metadata.is_dir() {
                return Err("destination_exists: refusing to overwrite".into());
            }
        }
    }
    Ok(())
}

fn create_archive_directories(
    root: &Path,
    target: &Path,
    created: &mut Vec<std::path::PathBuf>,
) -> Result<(), String> {
    if !target.starts_with(root) {
        return Err("unsafe_archive_path: entry escapes destination".into());
    }
    validate_extraction_root(target)?;
    let missing: Vec<std::path::PathBuf> = target
        .ancestors()
        .take_while(|path| *path != root)
        .filter(|path| !path.exists())
        .map(Path::to_path_buf)
        .collect();
    std::fs::create_dir_all(target).map_err(|e| format!("io_error: {e}"))?;
    created.extend(missing);
    Ok(())
}
