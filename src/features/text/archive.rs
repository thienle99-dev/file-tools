//! Bounded ZIP archive operations shared by document package formats.

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

const MAX_ENTRIES: usize = 1000;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_READ_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArchiveEntry {
    pub path: String,
    pub size_bytes: u64,
    pub compressed_size_bytes: u64,
    pub crc32: u32,
    pub directory: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArchiveListing {
    pub archive_path: String,
    pub entries: Vec<ArchiveEntry>,
    pub entry_count: usize,
    pub uncompressed_bytes: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArchiveInspection {
    pub archive_path: String,
    pub format: String,
    pub entry_count: usize,
    pub file_count: usize,
    pub directory_count: usize,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub entries: Vec<ArchiveEntry>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArchiveComparison {
    pub left_path: String,
    pub right_path: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
    pub unchanged_count: usize,
}

fn catalog(path: &Path) -> Result<(Vec<ArchiveEntry>, u64), String> {
    let metadata = super::regular_file_metadata(path)?;
    if metadata.len() > MAX_BYTES {
        return Err(format!("file_too_large: exceeds {MAX_BYTES} bytes"));
    }
    let file = std::fs::File::open(path).map_err(|e| format!("io_error: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid_archive: {e}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(format!(
            "archive_too_many_entries: exceeds {MAX_ENTRIES} entries"
        ));
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut names = HashSet::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|e| format!("invalid_archive: {e}"))?;
        let relative = entry
            .enclosed_name()
            .ok_or_else(|| "unsafe_archive_path: entry escapes archive root".to_string())?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("unsupported_archive_entry: symlinks are not supported".into());
        }
        let name = relative.to_string_lossy().replace('\\', "/");
        if !names.insert(name.clone()) {
            return Err("duplicate_archive_path: archive entries collide".into());
        }
        total = total
            .checked_add(entry.size())
            .ok_or_else(|| "archive_too_large: size overflow".to_string())?;
        if total > MAX_BYTES {
            return Err(format!("archive_too_large: exceeds {MAX_BYTES} bytes"));
        }
        entries.push(ArchiveEntry {
            path: name,
            size_bytes: entry.size(),
            compressed_size_bytes: entry.compressed_size(),
            crc32: entry.crc32(),
            directory: entry.is_dir(),
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((entries, total))
}

pub fn inspect_archive(path: &Path) -> Result<ArchiveInspection, String> {
    let (entries, uncompressed_bytes) = catalog(path)?;
    let files: Vec<_> = entries.iter().filter(|e| !e.directory).collect();
    let names: HashSet<_> = files.iter().map(|e| e.path.as_str()).collect();
    let format = if names.contains("[Content_Types].xml")
        && files.iter().any(|e| e.path.starts_with("xl/"))
    {
        "xlsx"
    } else if names.contains("word/document.xml") {
        "docx"
    } else if names.contains("ppt/presentation.xml") {
        "pptx"
    } else if names.contains("DataModel") || names.contains("Report") || names.contains("Metadata")
    {
        "pbix"
    } else {
        "zip"
    };
    Ok(ArchiveInspection {
        archive_path: path.to_string_lossy().into_owned(),
        format: format.into(),
        entry_count: entries.len(),
        file_count: files.len(),
        directory_count: entries.len() - files.len(),
        compressed_bytes: std::fs::metadata(path)
            .map_err(|e| format!("io_error: {e}"))?
            .len(),
        uncompressed_bytes,
        entries,
    })
}

pub fn list_archive_entries(path: &Path) -> Result<ArchiveListing, String> {
    let (entries, uncompressed_bytes) = catalog(path)?;
    Ok(ArchiveListing {
        archive_path: path.to_string_lossy().into_owned(),
        entry_count: entries.len(),
        uncompressed_bytes,
        entries,
    })
}

pub fn extract_archive(
    coordinator: &WriteCoordinator,
    archive_path: &Path,
    destination: &Path,
    max_bytes: u64,
    dry_run: bool,
) -> Result<super::ArchiveFilesResult, String> {
    super::archive_files(
        coordinator,
        "extract",
        archive_path,
        &[],
        Some(destination),
        max_bytes,
        dry_run,
        false,
    )
}

pub fn extract_archive_entry(
    coordinator: &WriteCoordinator,
    archive_path: &Path,
    entry_path: &str,
    destination: &Path,
    overwrite: bool,
) -> Result<u64, String> {
    catalog(archive_path)?;
    let file = std::fs::File::open(archive_path).map_err(|e| format!("io_error: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid_archive: {e}"))?;
    let mut entry = archive
        .by_name(entry_path)
        .map_err(|e| format!("entry_not_found: {e}"))?;
    if entry.is_dir() {
        return Err("invalid_entry: expected a file entry".into());
    }
    let size = entry.size();
    if size > MAX_BYTES {
        return Err(format!("entry_too_large: exceeds {MAX_BYTES} bytes"));
    }
    if let Some(parent) = destination.parent() {
        super::validate_extraction_root(parent)?;
    }
    if destination.exists() {
        super::regular_file_metadata(destination)?;
    }
    if destination.exists() && !overwrite {
        return Err("destination_exists: overwrite must be enabled".into());
    }
    let owner = OwnerId(format!("archive-entry:{}", uuid::Uuid::new_v4()));
    coordinator
        .write(destination, &owner, true, |output| {
            if destination.exists() && !overwrite {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "destination_exists",
                ));
            }
            let copied = std::io::copy(&mut entry.by_ref().take(size.saturating_add(1)), output)?;
            if copied != size {
                return Err(std::io::Error::other(
                    "invalid_archive: entry size mismatch",
                ));
            }
            Ok(())
        })
        .map_err(|e| format!("archive_write_error: {e}"))?;
    Ok(size)
}

pub fn read_archive_entry(
    path: &Path,
    entry_path: &str,
    max_bytes: u64,
) -> Result<serde_json::Value, String> {
    catalog(path)?;
    let file = std::fs::File::open(path).map_err(|e| format!("io_error: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid_archive: {e}"))?;
    let mut entry = archive
        .by_name(entry_path)
        .map_err(|e| format!("entry_not_found: {e}"))?;
    if entry.is_dir() {
        return Err("invalid_entry: expected a file entry".into());
    }
    let limit = max_bytes.min(MAX_READ_BYTES);
    if entry.size() > limit {
        return Err(format!("entry_too_large: exceeds {limit} bytes"));
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .read_to_end(&mut bytes)
        .map_err(|e| format!("archive_read_error: {e}"))?;
    match String::from_utf8(bytes) {
        Ok(content) => {
            Ok(serde_json::json!({"encoding":"utf-8","content":content,"size_bytes":entry.size()}))
        }
        Err(error) => Ok(
            serde_json::json!({"encoding":"hex","content":error.into_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>(),"size_bytes":entry.size()}),
        ),
    }
}

pub fn replace_archive_entry(
    coordinator: &WriteCoordinator,
    archive_path: &Path,
    entry_path: &str,
    content: &[u8],
    dry_run: bool,
) -> Result<u64, String> {
    if content.len() as u64 > MAX_BYTES {
        return Err(format!("entry_too_large: exceeds {MAX_BYTES} bytes"));
    }
    let (entries, _) = catalog(archive_path)?;
    let target = entries
        .iter()
        .find(|e| e.path == entry_path && !e.directory)
        .ok_or_else(|| "entry_not_found: file entry required".to_string())?;
    let new_total = entries
        .iter()
        .try_fold(0u64, |sum, e| {
            sum.checked_add(if e.path == entry_path {
                content.len() as u64
            } else {
                e.size_bytes
            })
        })
        .ok_or_else(|| "archive_too_large: size overflow".to_string())?;
    if new_total > MAX_BYTES {
        return Err(format!("archive_too_large: exceeds {MAX_BYTES} bytes"));
    }
    if dry_run {
        return Ok(target.size_bytes);
    }
    let file = std::fs::File::open(archive_path).map_err(|e| format!("io_error: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid_archive: {e}"))?;
    let owner = OwnerId(format!("archive-replace:{}", uuid::Uuid::new_v4()));
    coordinator
        .write(archive_path, &owner, true, |output| {
            let cursor = std::io::Cursor::new(Vec::new());
            let mut writer = zip::ZipWriter::new(cursor);
            for index in 0..archive.len() {
                let mut entry = archive.by_index(index).map_err(std::io::Error::other)?;
                let name = entry.name().map_err(std::io::Error::other)?.into_owned();
                if name == entry_path && entry.is_dir() {
                    return Err(std::io::Error::other("invalid_entry"));
                }
                if entry.is_dir() {
                    writer
                        .add_directory(&name, zip::write::SimpleFileOptions::default())
                        .map_err(std::io::Error::other)?;
                } else {
                    writer
                        .start_file(
                            &name,
                            zip::write::SimpleFileOptions::default()
                                .compression_method(zip::CompressionMethod::Deflated),
                        )
                        .map_err(std::io::Error::other)?;
                    if name == entry_path {
                        writer.write_all(content)?;
                    } else {
                        std::io::copy(&mut entry, &mut writer)?;
                    }
                }
            }
            let rebuilt = writer.finish().map_err(std::io::Error::other)?;
            if rebuilt.get_ref().len() as u64 > MAX_BYTES {
                return Err(std::io::Error::other("archive_too_large"));
            }
            output.write_all(rebuilt.get_ref())
        })
        .map_err(|e| format!("archive_write_error: {e}"))?;
    Ok(target.size_bytes)
}

pub fn pack_archive(
    coordinator: &WriteCoordinator,
    source_directory: &Path,
    archive_path: &Path,
    recursive: bool,
    dry_run: bool,
    overwrite: bool,
) -> Result<super::ArchiveFilesResult, String> {
    if !source_directory.is_dir() {
        return Err("not_a_directory: expected a source directory".into());
    }
    let root = std::fs::canonicalize(source_directory).map_err(|e| format!("io_error: {e}"))?;
    let excluded_archive = std::fs::canonicalize(archive_path).ok();
    let mut pending = vec![root.clone()];
    let mut files = Vec::<(PathBuf, String)>::new();
    let mut names = HashSet::new();
    while let Some(dir) = pending.pop() {
        for item in std::fs::read_dir(&dir).map_err(|e| format!("io_error: {e}"))? {
            let item = item.map_err(|e| format!("io_error: {e}"))?;
            let kind = item.file_type().map_err(|e| format!("io_error: {e}"))?;
            let path = item.path();
            if kind.is_symlink() {
                return Err("unsupported_source: symlinks are not packed".into());
            }
            if kind.is_dir() && recursive {
                pending.push(path);
            } else if kind.is_file()
                && excluded_archive
                    .as_ref()
                    .is_none_or(|archive| archive != &path)
            {
                let relative = path
                    .strip_prefix(&root)
                    .map_err(|e| format!("invalid_archive_path: {e}"))?;
                let name = relative
                    .to_str()
                    .ok_or_else(|| "invalid_archive_name: path is not UTF-8".to_string())?
                    .replace('\\', "/");
                if !names.insert(name.clone()) {
                    return Err("duplicate_archive_path: paths collide".into());
                }
                files.push((path, name));
                if files.len() > MAX_ENTRIES {
                    return Err("archive_too_many_entries: exceeds 1000 entries".into());
                }
            }
        }
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    if files.is_empty() {
        return Err("invalid_file_count: source directory contains no files".into());
    }
    let mut total = 0u64;
    let mut infos = Vec::new();
    for (path, name) in &files {
        let meta = super::regular_file_metadata(path)?;
        total = total
            .checked_add(meta.len())
            .ok_or_else(|| "archive_too_large: size overflow".to_string())?;
        if total > MAX_BYTES {
            return Err(format!("archive_too_large: exceeds {MAX_BYTES} bytes"));
        }
        infos.push(super::ArchiveEntryInfo {
            path: name.clone(),
            size_bytes: meta.len(),
            directory: false,
        });
    }
    if archive_path.exists() {
        super::regular_file_metadata(archive_path)?;
    }
    if archive_path.exists() && !overwrite {
        return Err("destination_exists: overwrite must be enabled".into());
    }
    if !dry_run {
        let owner = OwnerId(format!("archive-pack:{}", uuid::Uuid::new_v4()));
        coordinator
            .write(archive_path, &owner, true, |output| {
                let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
                let options = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated);
                let mut written = 0u64;
                for ((path, name), info) in files.iter().zip(&infos) {
                    writer
                        .start_file(name, options)
                        .map_err(std::io::Error::other)?;
                    let source = std::fs::File::open(path)?;
                    written += std::io::copy(
                        &mut source.take(info.size_bytes.saturating_add(1)),
                        &mut writer,
                    )?;
                    if written > MAX_BYTES {
                        return Err(std::io::Error::other("archive_too_large"));
                    }
                }
                let result = writer.finish().map_err(std::io::Error::other)?;
                if result.get_ref().len() as u64 > MAX_BYTES {
                    return Err(std::io::Error::other("archive_too_large"));
                }
                output.write_all(result.get_ref())
            })
            .map_err(|e| format!("archive_write_error: {e}"))?;
    }
    Ok(super::ArchiveFilesResult {
        operation: "pack".into(),
        archive_path: archive_path.to_string_lossy().into_owned(),
        entries: infos,
        bytes: total,
        applied: !dry_run,
    })
}

pub fn compare_archives(left: &Path, right: &Path) -> Result<ArchiveComparison, String> {
    let (left_entries, _) = catalog(left)?;
    let (right_entries, _) = catalog(right)?;
    let left_map: BTreeMap<_, _> = left_entries
        .iter()
        .map(|e| (e.path.as_str(), (e.size_bytes, e.crc32, e.directory)))
        .collect();
    let right_map: BTreeMap<_, _> = right_entries
        .iter()
        .map(|e| (e.path.as_str(), (e.size_bytes, e.crc32, e.directory)))
        .collect();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();
    let mut unchanged_count = 0;
    for (name, value) in &right_map {
        match left_map.get(name) {
            None => added.push((*name).to_string()),
            Some(old) if old == value => unchanged_count += 1,
            Some(_) => changed.push((*name).to_string()),
        }
    }
    for name in left_map.keys() {
        if !right_map.contains_key(name) {
            removed.push((*name).to_string());
        }
    }
    Ok(ArchiveComparison {
        left_path: left.to_string_lossy().into_owned(),
        right_path: right.to_string_lossy().into_owned(),
        added,
        removed,
        changed,
        unchanged_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_tools_cover_pack_read_replace_compare_and_extract() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        std::fs::create_dir_all(source.join("nested")).unwrap();
        std::fs::write(source.join("nested/data.txt"), b"original").unwrap();
        let first = temp.path().join("first.zip");
        let second = temp.path().join("second.zip");
        let coordinator = WriteCoordinator::new();

        let packed = pack_archive(&coordinator, &source, &first, true, false, false).unwrap();
        assert_eq!(packed.entries[0].path, "nested/data.txt");
        let inspected = inspect_archive(&first).unwrap();
        assert_eq!(inspected.format, "zip");
        assert_eq!(inspected.file_count, 1);
        let content = read_archive_entry(&first, "nested/data.txt", 100).unwrap();
        assert_eq!(content["content"], "original");

        replace_archive_entry(&coordinator, &first, "nested/data.txt", b"updated", false).unwrap();
        assert_eq!(
            read_archive_entry(&first, "nested/data.txt", 100).unwrap()["content"],
            "updated"
        );

        std::fs::write(source.join("nested/data.txt"), b"different").unwrap();
        pack_archive(&coordinator, &source, &second, true, false, false).unwrap();
        let diff = compare_archives(&first, &second).unwrap();
        assert_eq!(diff.changed, vec!["nested/data.txt"]);

        let extracted = temp.path().join("out.txt");
        extract_archive_entry(&coordinator, &first, "nested/data.txt", &extracted, false).unwrap();
        assert_eq!(std::fs::read(extracted).unwrap(), b"updated");
    }
}
