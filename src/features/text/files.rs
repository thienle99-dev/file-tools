use super::*;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileEntry {
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileListResult {
    pub files: Vec<FileEntry>,
    pub truncated: bool,
}

pub fn list_files(
    directory: &Path,
    recursive: bool,
    pattern: &str,
    max_results: usize,
) -> Result<FileListResult, String> {
    if max_results == 0 {
        return Err("invalid_max_results: must be at least 1".into());
    }
    if !directory.is_dir() {
        return Err("not_a_directory: expected a directory path".into());
    }
    let max_results = max_results.min(1000);
    let mut pending = vec![directory.to_path_buf()];
    let mut files = Vec::new();
    let mut truncated = false;
    while let Some(current) = pending.pop() {
        let mut entries = std::fs::read_dir(current)
            .map_err(|e| format!("io_error: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("io_error: {e}"))?;
        entries.sort_by_key(|entry| entry.path());
        for entry in entries {
            let kind = entry.file_type().map_err(|e| format!("io_error: {e}"))?;
            let path = entry.path();
            if kind.is_dir() && recursive {
                pending.push(path);
            } else if kind.is_file()
                && glob_matches(pattern, entry.file_name().to_string_lossy().as_ref())
            {
                if files.len() == max_results {
                    truncated = true;
                    break;
                }
                let metadata = entry.metadata().map_err(|e| format!("io_error: {e}"))?;
                files.push(FileEntry {
                    path: path.to_string_lossy().into_owned(),
                    size_bytes: metadata.len(),
                });
            }
        }
        if truncated {
            break;
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(FileListResult { files, truncated })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SearchFilesResult {
    pub matches: Vec<MarkdownSearchMatch>,
    pub truncated: bool,
    pub skipped_files: usize,
}

pub fn search_files(
    path: &Path,
    max_file_bytes: u64,
    pattern: &str,
    recursive: bool,
    case_sensitive: bool,
    max_results: usize,
) -> Result<SearchFilesResult, String> {
    if max_results == 0 {
        return Err("invalid_max_results: must be at least 1".into());
    }
    let regex = regex::RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|e| format!("invalid_regex: {e}"))?;
    let max_results = max_results.min(1000);
    let mut matches = Vec::new();
    let mut skipped_files = 0;
    let mut truncated = false;
    visit_files(path, recursive, &mut |source| {
        let metadata = std::fs::metadata(&source).map_err(|e| format!("io_error: {e}"))?;
        if metadata.len() > max_file_bytes {
            skipped_files += 1;
            return Ok(false);
        }
        let file = std::fs::File::open(&source).map_err(|e| format!("io_error: {e}"))?;
        let mut reader = std::io::BufReader::new(file);
        let mut line_bytes = Vec::new();
        let mut line_no = 0;
        let mut file_matches = Vec::new();
        let mut invalid_utf8 = false;
        loop {
            line_bytes.clear();
            let bytes_read = std::io::BufRead::read_until(&mut reader, b'\n', &mut line_bytes)
                .map_err(|e| format!("io_error: {e}"))?;
            if bytes_read == 0 {
                break;
            }
            line_no += 1;
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
                if line_bytes.last() == Some(&b'\r') {
                    line_bytes.pop();
                }
            }
            let Ok(line) = std::str::from_utf8(&line_bytes) else {
                invalid_utf8 = true;
                break;
            };
            if regex.is_match(line) {
                let remaining = max_results.saturating_sub(matches.len());
                let mut chars = line.chars();
                let text: String = chars.by_ref().take(1000).collect();
                file_matches.push(MarkdownSearchMatch {
                    source: source.to_string_lossy().into_owned(),
                    line: line_no,
                    text,
                    line_truncated: chars.next().is_some(),
                });
                if file_matches.len() > remaining {
                    // One extra match is enough to report truncation. Continue
                    // reading to validate the whole file before publishing it.
                    file_matches.truncate(remaining + 1);
                }
            }
        }
        if invalid_utf8 {
            skipped_files += 1;
            return Ok(false);
        }
        let remaining = max_results.saturating_sub(matches.len());
        if file_matches.len() > remaining {
            matches.extend(file_matches.into_iter().take(remaining));
            truncated = true;
            return Ok(true);
        }
        matches.extend(file_matches);
        Ok(false)
    })?;
    Ok(SearchFilesResult {
        matches,
        truncated,
        skipped_files,
    })
}

pub(super) fn visit_files(
    path: &Path,
    recursive: bool,
    visit: &mut impl FnMut(std::path::PathBuf) -> Result<bool, String>,
) -> Result<bool, String> {
    if path.is_file() {
        return visit(path.to_path_buf());
    }
    if !path.is_dir() {
        return Err("io_error: path not found".into());
    }
    // Keep the same global PathBuf order as collect-then-sort callers. A sorted
    // frontier lets us stop after the result limit without retaining every
    // file path in a separate vector.
    let mut pending = std::collections::BTreeMap::from([(path.to_path_buf(), true)]);
    while let Some((current, is_directory)) = pending.pop_first() {
        if is_directory {
            for entry in std::fs::read_dir(current).map_err(|error| format!("io_error: {error}"))? {
                let entry = entry.map_err(|error| format!("io_error: {error}"))?;
                let kind = entry
                    .file_type()
                    .map_err(|error| format!("io_error: {error}"))?;
                if kind.is_file() {
                    pending.insert(entry.path(), false);
                } else if kind.is_dir() && recursive {
                    pending.insert(entry.path(), true);
                }
            }
        } else if visit(current)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let p = pattern.as_bytes();
    let v = value.as_bytes();
    // Only the previous pattern row is needed, so memory stays bounded by the
    // filename length even when a caller supplies a very long glob.
    let mut previous = vec![false; v.len() + 1];
    previous[0] = true;
    for &token in p {
        let mut current = vec![false; v.len() + 1];
        if token == b'*' {
            for j in 0..=v.len() {
                current[j] = previous[j] || (j > 0 && current[j - 1]);
            }
            previous = current;
            continue;
        }
        for j in 0..=v.len() {
            if !previous[j] {
                continue;
            }
            match token {
                b'?' if j < v.len() => current[j + 1] = true,
                c if j < v.len() && c == v[j] => current[j + 1] = true,
                _ => {}
            }
        }
        previous = current;
    }
    previous[v.len()]
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileLine {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileLinesResult {
    pub lines: Vec<FileLine>,
    pub next_line: Option<usize>,
    pub total_lines: usize,
}

pub fn read_file_lines(
    path: &Path,
    max_bytes: u64,
    start_line: usize,
    line_count: usize,
) -> Result<FileLinesResult, String> {
    use std::io::BufRead;

    if start_line == 0 {
        return Err("invalid_start_line: must be at least 1".into());
    }
    if line_count == 0 || line_count > 10_000 {
        return Err("invalid_line_count: must be between 1 and 10000".into());
    }
    let start = start_line - 1;
    let end = start.saturating_add(line_count);
    let metadata = std::fs::metadata(path).map_err(|error| format!("io_error: {error}"))?;
    if metadata.len() > max_bytes {
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    let file = std::fs::File::open(path).map_err(|error| format!("io_error: {error}"))?;
    let mut reader = std::io::BufReader::new(file);
    let mut total_bytes = 0u64;
    let mut total_lines = 0usize;
    let mut lines = Vec::with_capacity(line_count.min(256));
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let bytes_read = reader
            .read_until(b'\n', &mut buffer)
            .map_err(|error| format!("io_error: {error}"))?;
        if bytes_read == 0 {
            break;
        }
        total_bytes = total_bytes.saturating_add(bytes_read as u64);
        if total_bytes > max_bytes {
            return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
        }
        if buffer.last() == Some(&b'\n') {
            buffer.pop();
            if buffer.last() == Some(&b'\r') {
                buffer.pop();
            }
        }
        let text =
            std::str::from_utf8(&buffer).map_err(|error| format!("invalid_utf8: {error}"))?;
        if (start..end).contains(&total_lines) {
            lines.push(FileLine {
                line: total_lines + 1,
                text: text.to_string(),
            });
        }
        total_lines += 1;
    }
    Ok(FileLinesResult {
        lines,
        next_line: (end < total_lines).then_some(end + 1),
        total_lines,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FilePatchResult {
    pub applied: bool,
    pub diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileInfo {
    pub path: String,
    pub size_bytes: u64,
    pub extension: Option<String>,
    pub modified_unix_seconds: Option<u64>,
    pub readonly: bool,
    pub blake3: Option<String>,
}

pub fn get_file_info(path: &Path, max_bytes: u64, include_hash: bool) -> Result<FileInfo, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| format!("io_error: {e}"))?;
    if !metadata.file_type().is_file() {
        return Err("not_a_regular_file: expected a regular file".into());
    }
    let size_bytes = metadata.len();
    let blake3 = if include_hash {
        if size_bytes > max_bytes {
            return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
        }
        use std::io::Read;
        const HASH_BUFFER_SIZE: usize = 32 * 1024 * 1024;
        const PARALLEL_THRESHOLD: usize = 128 * 1024;
        let mut file = std::fs::File::open(path).map_err(|e| format!("io_error: {e}"))?;
        let buffer_size = size_bytes
            .clamp(64 * 1024, HASH_BUFFER_SIZE as u64)
            .min(usize::MAX as u64) as usize;
        let mut buffer = vec![0; buffer_size];
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        loop {
            let bytes_read = file
                .read(&mut buffer)
                .map_err(|e| format!("io_error: {e}"))?;
            if bytes_read == 0 {
                break;
            }
            total = total.saturating_add(bytes_read as u64);
            if total > max_bytes {
                return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
            }
            let chunk = &buffer[..bytes_read];
            if bytes_read >= PARALLEL_THRESHOLD {
                hasher.update_rayon(chunk);
            } else {
                hasher.update(chunk);
            }
        }
        Some(hasher.finalize().to_hex().to_string())
    } else {
        None
    };
    Ok(FileInfo {
        path: path.to_string_lossy().into_owned(),
        size_bytes,
        extension: path
            .extension()
            .map(|ext| ext.to_string_lossy().into_owned()),
        modified_unix_seconds: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs()),
        readonly: metadata.permissions().readonly(),
        blake3,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DiffOp {
    Equal(String),
    Remove(String),
    Add(String),
}

pub fn diff_files(left: &Path, right: &Path, max_bytes: u64) -> Result<String, String> {
    let left_text = read(left, max_bytes)?;
    let right_text = read(right, max_bytes)?;
    let left_lines: Vec<_> = left_text.lines().collect();
    let right_lines: Vec<_> = right_text.lines().collect();
    let rows = left_lines
        .len()
        .checked_add(1)
        .and_then(|n| n.checked_mul(right_lines.len().saturating_add(1)))
        .ok_or_else(|| "diff_too_large: line matrix size overflow".to_string())?;
    if rows > 1_000_000 {
        return Err("diff_too_large: comparison exceeds the line limit".into());
    }
    let width = right_lines.len() + 1;
    let mut lcs = vec![0u32; rows];
    for i in (0..left_lines.len()).rev() {
        for j in (0..right_lines.len()).rev() {
            let index = i * width + j;
            lcs[index] = if left_lines[i] == right_lines[j] {
                lcs[(i + 1) * width + j + 1] + 1
            } else {
                lcs[(i + 1) * width + j].max(lcs[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut ops = Vec::with_capacity(left_lines.len() + right_lines.len());
    while i < left_lines.len() || j < right_lines.len() {
        if i < left_lines.len() && j < right_lines.len() && left_lines[i] == right_lines[j] {
            ops.push(DiffOp::Equal(left_lines[i].to_string()));
            i += 1;
            j += 1;
        } else if i < left_lines.len()
            && (j == right_lines.len() || lcs[(i + 1) * width + j] >= lcs[i * width + j + 1])
        {
            ops.push(DiffOp::Remove(left_lines[i].to_string()));
            i += 1;
        } else {
            ops.push(DiffOp::Add(right_lines[j].to_string()));
            j += 1;
        }
    }
    if ops.iter().all(|op| matches!(op, DiffOp::Equal(_))) {
        return Ok(String::new());
    }
    let mut output = format!("--- a/{}\n+++ b/{}\n", left.display(), right.display());
    let mut old_line = 1usize;
    let mut new_line = 1usize;
    let mut hunk: Option<(usize, usize, usize, usize, Vec<DiffOp>)> = None;
    let flush = |output: &mut String,
                 hunk: &mut Option<(usize, usize, usize, usize, Vec<DiffOp>)>| {
        if let Some((old_start, old_count, new_start, new_count, lines)) = hunk.take() {
            let old_start = if old_count == 0 {
                old_start.saturating_sub(1)
            } else {
                old_start
            };
            let new_start = if new_count == 0 {
                new_start.saturating_sub(1)
            } else {
                new_start
            };
            output.push_str(&format!(
                "@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
            ));
            for op in lines {
                match op {
                    DiffOp::Equal(line) => output.push_str(&format!(" {line}\n")),
                    DiffOp::Remove(line) => output.push_str(&format!("-{line}\n")),
                    DiffOp::Add(line) => output.push_str(&format!("+{line}\n")),
                }
            }
        }
    };
    for op in ops {
        match op {
            DiffOp::Equal(line) => {
                flush(&mut output, &mut hunk);
                old_line += 1;
                new_line += 1;
                let _ = line;
            }
            DiffOp::Remove(line) => {
                let current = hunk.get_or_insert((old_line, 0, new_line, 0, Vec::new()));
                current.1 += 1;
                current.4.push(DiffOp::Remove(line));
                old_line += 1;
            }
            DiffOp::Add(line) => {
                let current = hunk.get_or_insert((old_line, 0, new_line, 0, Vec::new()));
                current.3 += 1;
                current.4.push(DiffOp::Add(line));
                new_line += 1;
            }
        }
    }
    flush(&mut output, &mut hunk);
    Ok(output)
}

pub fn create_directory(path: &Path, recursive: bool) -> Result<bool, String> {
    if path.is_dir() {
        return Ok(false);
    }
    if path.exists() {
        return Err("path_exists_not_directory: target exists and is not a directory".into());
    }
    if recursive {
        std::fs::create_dir_all(path)
    } else {
        std::fs::create_dir(path)
    }
    .map_err(|e| format!("io_error: {e}"))?;
    Ok(true)
}

pub fn copy_file(
    coordinator: &WriteCoordinator,
    source: &Path,
    destination: &Path,
    max_bytes: u64,
    overwrite: bool,
) -> Result<u64, String> {
    use std::io::Read;
    let metadata = regular_file_metadata(source)?;
    if metadata.len() > max_bytes {
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    if destination.exists() && !overwrite {
        return Err("destination_exists: overwrite must be enabled".into());
    }
    if std::fs::canonicalize(source).ok() == std::fs::canonicalize(destination).ok() {
        return Err("same_file: source and destination identify the same file".into());
    }
    let owner = OwnerId(format!("file-copy:{}", uuid::Uuid::new_v4()));
    let source_key = coordinator
        .acquire(source, &owner)
        .map_err(|e| e.to_string())?;
    let destination_key = match coordinator.acquire(destination, &owner) {
        Ok(key) => key,
        Err(error) => {
            coordinator.release(&source_key, &owner);
            return Err(error.to_string());
        }
    };
    let result = (|| {
        if destination_key.exists() && !overwrite {
            return Err("destination_exists: overwrite must be enabled".into());
        }
        let mut input = std::fs::File::open(&source_key).map_err(|e| format!("io_error: {e}"))?;
        let written = coordinator
            .write(&destination_key, &owner, false, |output| {
                let copied = std::io::copy(
                    &mut input.by_ref().take(max_bytes.saturating_add(1)),
                    output,
                )?;
                if copied > max_bytes {
                    return Err(std::io::Error::other("file_too_large"));
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        coordinator.release(&written, &owner);
        Ok(std::fs::metadata(&written)
            .map_err(|e| format!("io_error: {e}"))?
            .len())
    })();
    coordinator.release(&source_key, &owner);
    coordinator.release(&destination_key, &owner);
    result
}

pub fn move_file(
    coordinator: &WriteCoordinator,
    source: &Path,
    destination: &Path,
) -> Result<(), String> {
    regular_file_metadata(source)?;
    if destination.exists() {
        return Err("destination_exists: refusing to overwrite".into());
    }
    if std::fs::canonicalize(source).ok() == std::fs::canonicalize(destination).ok() {
        return Err("same_file: source and destination identify the same file".into());
    }
    let owner = OwnerId(format!("file-move:{}", uuid::Uuid::new_v4()));
    let source_key = coordinator
        .acquire(source, &owner)
        .map_err(|e| e.to_string())?;
    let destination_key = match coordinator.acquire(destination, &owner) {
        Ok(key) => key,
        Err(error) => {
            coordinator.release(&source_key, &owner);
            return Err(error.to_string());
        }
    };
    let result = if destination_key.exists() {
        Err("destination_exists: refusing to overwrite".into())
    } else {
        std::fs::rename(&source_key, &destination_key).map_err(|e| format!("io_error: {e}"))
    };
    coordinator.release(&source_key, &owner);
    coordinator.release(&destination_key, &owner);
    result
}

pub fn delete_file(
    coordinator: &WriteCoordinator,
    path: &Path,
    dry_run: bool,
) -> Result<(bool, u64), String> {
    let metadata = regular_file_metadata(path)?;
    let size = metadata.len();
    let owner = OwnerId(format!("file-delete:{}", uuid::Uuid::new_v4()));
    let key = coordinator
        .acquire(path, &owner)
        .map_err(|e| e.to_string())?;
    let result = if dry_run {
        Ok((false, size))
    } else {
        std::fs::remove_file(&key)
            .map(|()| (true, size))
            .map_err(|e| format!("io_error: {e}"))
    };
    coordinator.release(&key, &owner);
    result
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileBytesResult {
    pub offset: u64,
    pub total_bytes: u64,
    pub next_offset: Option<u64>,
    pub hex: String,
}

pub fn read_file_bytes(
    path: &Path,
    offset: u64,
    byte_count: usize,
) -> Result<FileBytesResult, String> {
    use std::io::{Read, Seek, SeekFrom};
    if byte_count == 0 || byte_count > 1_048_576 {
        return Err("invalid_byte_count: must be between 1 and 1048576".into());
    }
    let metadata = regular_file_metadata(path)?;
    if offset > metadata.len() {
        return Err("invalid_offset: offset is beyond end of file".into());
    }
    let mut file = std::fs::File::open(path).map_err(|e| format!("io_error: {e}"))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("io_error: {e}"))?;
    let mut bytes = vec![0; byte_count.min((metadata.len() - offset) as usize)];
    let read = file
        .read(&mut bytes)
        .map_err(|e| format!("io_error: {e}"))?;
    bytes.truncate(read);
    let next_offset = offset + read as u64;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in &bytes {
        hex.push(HEX[(byte >> 4) as usize] as char);
        hex.push(HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(FileBytesResult {
        offset,
        total_bytes: metadata.len(),
        next_offset: (next_offset < metadata.len()).then_some(next_offset),
        hex,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ContentFileMatch {
    pub path: String,
    pub matching_lines: usize,
    pub first_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FindFilesByContentResult {
    pub files: Vec<ContentFileMatch>,
    pub truncated: bool,
    pub skipped_files: usize,
}

pub fn find_files_by_content(
    path: &Path,
    max_file_bytes: u64,
    pattern: &str,
    recursive: bool,
    case_sensitive: bool,
    max_results: usize,
) -> Result<FindFilesByContentResult, String> {
    if max_results == 0 {
        return Err("invalid_max_results: must be at least 1".into());
    }
    let regex = regex::RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|e| format!("invalid_regex: {e}"))?;
    let limit = max_results.min(1000);
    let mut files = Vec::new();
    let mut skipped_files = 0;
    let mut truncated = false;
    visit_files(path, recursive, &mut |source| {
        let metadata = std::fs::metadata(&source).map_err(|e| format!("io_error: {e}"))?;
        if metadata.len() > max_file_bytes {
            skipped_files += 1;
            return Ok(false);
        }
        let file = std::fs::File::open(&source).map_err(|e| format!("io_error: {e}"))?;
        let mut reader = std::io::BufReader::new(file);
        let mut line_bytes = Vec::new();
        let mut matching_lines = 0;
        let mut first_line = None;
        let mut line_no = 0;
        let mut invalid_utf8 = false;
        loop {
            line_bytes.clear();
            let bytes_read = std::io::BufRead::read_until(&mut reader, b'\n', &mut line_bytes)
                .map_err(|e| format!("io_error: {e}"))?;
            if bytes_read == 0 {
                break;
            }
            line_no += 1;
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
                if line_bytes.last() == Some(&b'\r') {
                    line_bytes.pop();
                }
            }
            let Ok(line) = std::str::from_utf8(&line_bytes) else {
                invalid_utf8 = true;
                break;
            };
            if regex.is_match(line) {
                matching_lines += 1;
                first_line.get_or_insert(line_no);
            }
        }
        if invalid_utf8 {
            skipped_files += 1;
            return Ok(false);
        }
        if let Some(first_line) = first_line {
            if files.len() == limit {
                truncated = true;
                return Ok(true);
            }
            files.push(ContentFileMatch {
                path: source.to_string_lossy().into_owned(),
                matching_lines,
                first_line,
            });
        }
        Ok(false)
    })?;
    Ok(FindFilesByContentResult {
        files,
        truncated,
        skipped_files,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BatchReadEntry {
    pub file_path: String,
    pub content: String,
    pub bytes: usize,
}

pub fn batch_read_files(
    paths: &[std::path::PathBuf],
    max_total_bytes: u64,
) -> Result<Vec<BatchReadEntry>, String> {
    if paths.is_empty() || paths.len() > 50 {
        return Err("invalid_file_count: provide between 1 and 50 files".into());
    }
    let mut remaining = max_total_bytes;
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        let content = read(path, remaining)?;
        let bytes = content.len();
        remaining = remaining.saturating_sub(bytes as u64);
        entries.push(BatchReadEntry {
            file_path: path.to_string_lossy().into_owned(),
            content,
            bytes,
        });
    }
    Ok(entries)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BatchPatchEntry {
    pub file_path: String,
    pub diff: String,
    pub applied: bool,
}

#[derive(Debug, Clone)]
pub struct TextPatch {
    pub path: std::path::PathBuf,
    pub expected_text: String,
    pub replacement_text: String,
}

pub fn batch_apply_patches(
    coordinator: &WriteCoordinator,
    patches: &[TextPatch],
    max_bytes: u64,
    dry_run: bool,
) -> Result<Vec<BatchPatchEntry>, String> {
    use std::io::Write;
    if patches.is_empty() || patches.len() > 50 {
        return Err("invalid_patch_count: provide between 1 and 50 patches".into());
    }
    let mut ordered: Vec<_> = patches.iter().collect();
    ordered.sort_by_key(|patch| patch.path.clone());
    let owner = OwnerId(format!("text-batch:{}", uuid::Uuid::new_v4()));
    let mut locked: Vec<std::path::PathBuf> = Vec::new();
    for patch in &ordered {
        let key = match coordinator.acquire(&patch.path, &owner) {
            Ok(key) => key,
            Err(error) => {
                for path in &locked {
                    coordinator.release(path, &owner);
                }
                return Err(error.to_string());
            }
        };
        if locked.contains(&key) {
            coordinator.release(&key, &owner);
            for path in &locked {
                coordinator.release(path, &owner);
            }
            return Err("duplicate_patch_path: each file may appear only once".into());
        }
        locked.push(key);
    }
    let planned = (|| {
        let mut result = Vec::with_capacity(ordered.len());
        for patch in &ordered {
            if patch.expected_text.is_empty() {
                return Err("empty_expected_text: refusing an unanchored insertion".into());
            }
            let key = std::fs::canonicalize(&patch.path).map_err(|e| format!("io_error: {e}"))?;
            let original = read(&key, max_bytes)?;
            let mut found = original.match_indices(&patch.expected_text);
            let Some((start, _)) = found.next() else {
                return Err(format!("expected_text_not_found: {}", patch.path.display()));
            };
            if found.next().is_some() {
                return Err(format!("ambiguous_match: {}", patch.path.display()));
            }
            let updated = format!(
                "{}{}{}",
                &original[..start],
                patch.replacement_text,
                &original[start + patch.expected_text.len()..]
            );
            if updated.len() as u64 > max_bytes {
                return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
            }
            let diff = format!(
                "--- a/{}\n+++ b/{}\n-{}\n+{}",
                patch.path.display(),
                patch.path.display(),
                patch.expected_text,
                patch.replacement_text
            );
            result.push((key, original, updated, diff));
        }
        Ok(result)
    })();
    let result = match planned {
        Err(error) => Err(error),
        Ok(planned) if dry_run => Ok(planned
            .into_iter()
            .map(|(path, _, _, diff)| BatchPatchEntry {
                file_path: path.to_string_lossy().into_owned(),
                diff,
                applied: false,
            })
            .collect()),
        Ok(planned) => {
            let mut written = Vec::new();
            let mut failure = None;
            for (path, original, updated, _) in &planned {
                if let Err(error) = coordinator.write(path, &owner, false, |file| {
                    file.write_all(updated.as_bytes())
                }) {
                    failure = Some(error.to_string());
                    break;
                }
                written.push((path.clone(), original.clone()));
            }
            if let Some(error) = failure {
                let mut rollback_errors = Vec::new();
                for (path, original) in written.iter().rev() {
                    if let Err(rollback) = coordinator.write(path, &owner, false, |file| {
                        file.write_all(original.as_bytes())
                    }) {
                        rollback_errors.push(rollback.to_string());
                    }
                }
                if rollback_errors.is_empty() {
                    Err(format!("batch_write_failed_rolled_back: {error}"))
                } else {
                    Err(format!(
                        "partial_apply: {error}; rollback failures: {}",
                        rollback_errors.join("; ")
                    ))
                }
            } else {
                Ok(planned
                    .into_iter()
                    .map(|(path, _, _, diff)| BatchPatchEntry {
                        file_path: path.to_string_lossy().into_owned(),
                        diff,
                        applied: true,
                    })
                    .collect())
            }
        }
    };
    for path in &locked {
        coordinator.release(path, &owner);
    }
    result
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DirectoryTreeEntry {
    pub path: String,
    pub kind: String,
    pub depth: usize,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DirectoryTreeResult {
    pub entries: Vec<DirectoryTreeEntry>,
    pub truncated: bool,
}

pub fn get_directory_tree(
    directory: &Path,
    max_depth: usize,
    max_entries: usize,
) -> Result<DirectoryTreeResult, String> {
    if !directory.is_dir() {
        return Err("not_a_directory: expected a directory path".into());
    }
    if max_entries == 0 {
        return Err("invalid_max_entries: must be at least 1".into());
    }
    let max_depth = max_depth.clamp(1, 50);
    let max_entries = max_entries.min(1000);
    let mut entries = Vec::new();
    let mut pending = vec![(directory.to_path_buf(), 0usize)];
    let mut truncated = false;
    while let Some((current, depth)) = pending.pop() {
        let remaining = max_entries - entries.len();
        let mut children = std::collections::BTreeMap::new();
        let mut child_count = 0usize;
        for child in std::fs::read_dir(&current).map_err(|e| format!("io_error: {e}"))? {
            let child = child.map_err(|e| format!("io_error: {e}"))?;
            child_count += 1;
            if remaining > 0 {
                children.insert(child.path(), child);
                if children.len() > remaining {
                    children.pop_first();
                }
            }
        }
        let current_directory_truncated = child_count > remaining;
        for (_, child) in children.into_iter().rev() {
            let kind = child.file_type().map_err(|e| format!("io_error: {e}"))?;
            let path = child.path();
            let child_depth = depth + 1;
            let entry = if kind.is_dir() {
                DirectoryTreeEntry {
                    path: path.to_string_lossy().into_owned(),
                    kind: "directory".into(),
                    depth: child_depth,
                    size_bytes: None,
                }
            } else if kind.is_file() {
                DirectoryTreeEntry {
                    path: path.to_string_lossy().into_owned(),
                    kind: "file".into(),
                    depth: child_depth,
                    size_bytes: Some(
                        child
                            .metadata()
                            .map_err(|e| format!("io_error: {e}"))?
                            .len(),
                    ),
                }
            } else {
                continue;
            };
            if kind.is_dir() && child_depth < max_depth {
                pending.push((path, child_depth));
            }
            entries.push(entry);
        }
        if current_directory_truncated {
            truncated = true;
            break;
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(DirectoryTreeResult { entries, truncated })
}

pub fn apply_file_patch(
    coordinator: &WriteCoordinator,
    path: &Path,
    max_bytes: u64,
    expected_text: &str,
    replacement_text: &str,
    dry_run: bool,
) -> Result<FilePatchResult, String> {
    use std::io::Write;
    if expected_text.is_empty() {
        return Err("empty_expected_text: refusing an unanchored insertion".into());
    }
    let owner = OwnerId(format!("text:{}", uuid::Uuid::new_v4()));
    let key = coordinator
        .acquire(path, &owner)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let original = read(&key, max_bytes)?;
        let mut found = original.match_indices(expected_text);
        let Some((start, _)) = found.next() else {
            return Err("expected_text_not_found: file content did not match".into());
        };
        if found.next().is_some() {
            return Err("ambiguous_match: expected_text occurs more than once".into());
        }
        let updated = format!(
            "{}{}{}",
            &original[..start],
            replacement_text,
            &original[start + expected_text.len()..]
        );
        if updated.len() as u64 > max_bytes {
            return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
        }
        let diff = format!(
            "--- a/{}\n+++ b/{}\n-{}\n+{}",
            key.display(),
            key.display(),
            expected_text,
            replacement_text
        );
        if !dry_run {
            coordinator
                .write(&key, &owner, false, |f| f.write_all(updated.as_bytes()))
                .map_err(|e| e.to_string())?;
        }
        Ok(FilePatchResult {
            applied: !dry_run,
            diff,
        })
    })();
    coordinator.release(&key, &owner);
    result
}
