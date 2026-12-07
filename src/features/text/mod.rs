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
    let mut files = Vec::new();
    collect_files(path, recursive, &mut files).map_err(|e| format!("io_error: {e}"))?;
    files.sort();
    let max_results = max_results.min(1000);
    let mut matches = Vec::new();
    let mut skipped_files = 0;
    let mut truncated = false;
    'files: for source in files {
        let metadata = std::fs::metadata(&source).map_err(|e| format!("io_error: {e}"))?;
        if metadata.len() > max_file_bytes {
            skipped_files += 1;
            continue;
        }
        let bytes = std::fs::read(&source).map_err(|e| format!("io_error: {e}"))?;
        let Ok(content) = String::from_utf8(bytes) else {
            skipped_files += 1;
            continue;
        };
        for (line_no, line) in content.lines().enumerate() {
            if regex.is_match(line) {
                if matches.len() == max_results {
                    truncated = true;
                    break 'files;
                }
                let mut chars = line.chars();
                let text: String = chars.by_ref().take(1000).collect();
                matches.push(MarkdownSearchMatch {
                    source: source.to_string_lossy().into_owned(),
                    line: line_no + 1,
                    text,
                    line_truncated: chars.next().is_some(),
                });
            }
        }
    }
    Ok(SearchFilesResult {
        matches,
        truncated,
        skipped_files,
    })
}

fn collect_files(
    path: &Path,
    recursive: bool,
    files: &mut Vec<std::path::PathBuf>,
) -> std::io::Result<()> {
    if path.is_file() {
        files.push(path.to_path_buf());
    } else if path.is_dir() {
        let mut entries = std::fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.path());
        for entry in entries {
            let kind = entry.file_type()?;
            if kind.is_file() {
                files.push(entry.path());
            } else if kind.is_dir() && recursive {
                collect_files(&entry.path(), true, files)?;
            }
        }
    } else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "path not found",
        ));
    }
    Ok(())
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let p = pattern.as_bytes();
    let v = value.as_bytes();
    let mut table = vec![vec![false; v.len() + 1]; p.len() + 1];
    table[0][0] = true;
    for i in 0..p.len() {
        for j in 0..=v.len() {
            if !table[i][j] {
                continue;
            }
            match p[i] {
                b'*' => {
                    table[i + 1][j] = true;
                    if j < v.len() {
                        table[i][j + 1] = true;
                    }
                }
                b'?' if j < v.len() => table[i + 1][j + 1] = true,
                c if j < v.len() && c == v[j] => table[i + 1][j + 1] = true,
                _ => {}
            }
        }
    }
    table[p.len()][v.len()]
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
    if start_line == 0 {
        return Err("invalid_start_line: must be at least 1".into());
    }
    if line_count == 0 || line_count > 10_000 {
        return Err("invalid_line_count: must be between 1 and 10000".into());
    }
    let content = read(path, max_bytes)?;
    let all: Vec<_> = content.lines().collect();
    let start = start_line - 1;
    let end = start.saturating_add(line_count).min(all.len());
    let lines = all
        .iter()
        .enumerate()
        .skip(start)
        .take(end.saturating_sub(start))
        .map(|(i, text)| FileLine {
            line: i + 1,
            text: (*text).to_string(),
        })
        .collect();
    Ok(FileLinesResult {
        lines,
        next_line: (end < all.len()).then_some(end + 1),
        total_lines: all.len(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FilePatchResult {
    pub applied: bool,
    pub diff: String,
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

pub fn write(coordinator: &WriteCoordinator, path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let owner = OwnerId(format!("text:{}", uuid::Uuid::new_v4()));
    coordinator
        .write(path, &owner, true, |f| f.write_all(content.as_bytes()))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn append(
    coordinator: &WriteCoordinator,
    path: &Path,
    content: &str,
    max_bytes: u64,
) -> Result<(), String> {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    pub title: String,
    pub line: usize,
    byte_start: usize,
    byte_end: usize,
}

/// Extract ATX headings, ignoring fenced code blocks. Line numbers are 1-based.
pub fn markdown_headings(content: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0;
    for (index, line_with_ending) in content.split_inclusive('\n').enumerate() {
        let line = line_with_ending.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        if indent <= 3 && (trimmed.starts_with('`') || trimmed.starts_with('~')) {
            let marker = trimmed.as_bytes()[0];
            let count = trimmed.bytes().take_while(|b| *b == marker).count();
            if count >= 3 {
                match fence {
                    None => fence = Some((marker, count)),
                    Some((f, n)) if f == marker && count >= n => fence = None,
                    _ => {}
                }
                offset += line_with_ending.len();
                continue;
            }
        }
        if fence.is_none() && indent <= 3 {
            let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
            if (1..=6).contains(&hashes)
                && trimmed
                    .as_bytes()
                    .get(hashes)
                    .is_some_and(|b| b.is_ascii_whitespace())
            {
                let mut title = trimmed[hashes..].trim().to_string();
                if let Some(pos) = title.rfind(|c: char| c != '#') {
                    if title[pos + 1..].bytes().all(|b| b == b'#') {
                        title.truncate(pos + 1);
                        title = title.trim_end().to_string();
                    }
                } else if title.chars().all(|c| c == '#') {
                    title.clear();
                }
                headings.push(Heading {
                    level: hashes,
                    title,
                    line: index + 1,
                    byte_start: offset,
                    byte_end: offset + line_with_ending.len(),
                });
            }
        }
        offset += line_with_ending.len();
    }
    headings
}

pub fn markdown_outline(path: &Path, max_bytes: u64) -> Result<Vec<Heading>, String> {
    Ok(markdown_headings(&read(path, max_bytes)?))
}

pub fn generate_markdown_toc(path: &Path, max_bytes: u64) -> Result<String, String> {
    let headings = markdown_outline(path, max_bytes)?;
    let Some(base_level) = headings.first().map(|h| h.level) else {
        return Ok(String::new());
    };
    let mut counts = std::collections::HashMap::<String, usize>::new();
    let mut lines = Vec::with_capacity(headings.len());
    for heading in headings {
        let base_slug = heading_slug(&heading.title);
        let count = counts.entry(base_slug.clone()).or_default();
        let slug = if *count == 0 {
            base_slug
        } else {
            format!("{base_slug}-{}", *count)
        };
        *count += 1;
        let indent = "  ".repeat(heading.level.saturating_sub(base_level));
        lines.push(format!("{indent}- [{}](#{slug})", heading.title));
    }
    Ok(lines.join("\n"))
}

fn heading_slug(title: &str) -> String {
    let visible: String = title
        .chars()
        .filter(|ch| !matches!(*ch, '`' | '*' | '~'))
        .collect();
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in visible.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() || ch == '_' {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(ch);
        } else if ch.is_whitespace() || ch == '-' {
            pending_dash = true;
        }
    }
    slug
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HeadingIssue {
    pub kind: String,
    pub line: usize,
    pub related_line: Option<usize>,
    pub title: String,
}

pub fn validate_markdown_headings(
    path: &Path,
    max_bytes: u64,
) -> Result<Vec<HeadingIssue>, String> {
    let headings = markdown_outline(path, max_bytes)?;
    let mut issues = Vec::new();
    let mut first_by_title = std::collections::HashMap::new();
    let mut first_h1 = None;
    let mut previous: Option<&Heading> = None;
    for heading in &headings {
        if let Some(first_line) = first_by_title.get(&heading.title) {
            issues.push(HeadingIssue {
                kind: "duplicate_heading".into(),
                line: heading.line,
                related_line: Some(*first_line),
                title: heading.title.clone(),
            });
        } else {
            first_by_title.insert(heading.title.clone(), heading.line);
        }
        if heading.level == 1 {
            if let Some(first_line) = first_h1 {
                issues.push(HeadingIssue {
                    kind: "multiple_h1".into(),
                    line: heading.line,
                    related_line: Some(first_line),
                    title: heading.title.clone(),
                });
            } else {
                first_h1 = Some(heading.line);
            }
        }
        if let Some(prior) = previous {
            if heading.level > prior.level + 1 {
                issues.push(HeadingIssue {
                    kind: "heading_level_jump".into(),
                    line: heading.line,
                    related_line: Some(prior.line),
                    title: heading.title.clone(),
                });
            }
        }
        previous = Some(heading);
    }
    Ok(issues)
}

/// Return the body under a heading through (but excluding) the next heading of
/// the same or higher level. `occurrence` is one-based when titles repeat.
pub fn markdown_section(
    path: &Path,
    max_bytes: u64,
    title: &str,
    occurrence: Option<usize>,
) -> Result<String, String> {
    let content = read(path, max_bytes)?;
    let (_, start, end) = section_range(&content, title, occurrence)?;
    Ok(content[start..end].to_string())
}

fn section_range(
    content: &str,
    title: &str,
    occurrence: Option<usize>,
) -> Result<(Heading, usize, usize), String> {
    let headings = markdown_headings(content);
    let matches: Vec<_> = headings.iter().filter(|h| h.title == title).collect();
    let selected = match occurrence {
        Some(n) if n > 0 => matches.get(n - 1).copied(),
        Some(_) => return Err("invalid_occurrence: must be at least 1".into()),
        None if matches.len() > 1 => return Err("ambiguous_heading: provide occurrence".into()),
        None => matches.first().copied(),
    }
    .ok_or_else(|| format!("heading_not_found: {title}"))?;
    let end = headings
        .iter()
        .find(|h| h.byte_start > selected.byte_start && h.level <= selected.level)
        .map(|h| h.byte_start)
        .unwrap_or(content.len());
    Ok((selected.clone(), selected.byte_end, end))
}

pub fn replace_markdown_section(
    coordinator: &WriteCoordinator,
    path: &Path,
    max_bytes: u64,
    title: &str,
    occurrence: Option<usize>,
    replacement: &str,
) -> Result<(), String> {
    use std::io::Write;
    let owner = OwnerId(format!("text:{}", uuid::Uuid::new_v4()));
    let key = coordinator
        .acquire(path, &owner)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let content = read(&key, max_bytes)?;
        let (heading, start, end) = section_range(&content, title, occurrence)?;
        let mut body = replacement.to_string();
        if end < content.len() && !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        let updated = format!("{}{}{}", &content[..start], body, &content[end..]);
        if updated.len() as u64 > max_bytes {
            return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
        }
        let _ = heading;
        coordinator
            .write(&key, &owner, false, |f| f.write_all(updated.as_bytes()))
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    coordinator.release(&key, &owner);
    result
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BrokenMarkdownLink {
    pub source: String,
    pub line: usize,
    pub destination: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownLink {
    pub source: String,
    pub line: usize,
    pub destination: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownSearchMatch {
    pub source: String,
    pub line: usize,
    pub text: String,
    pub line_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownSearchResult {
    pub matches: Vec<MarkdownSearchMatch>,
    pub truncated: bool,
}

pub fn search_markdown(
    path: &Path,
    max_file_bytes: u64,
    query: &str,
    case_sensitive: bool,
    max_results: usize,
) -> Result<MarkdownSearchResult, String> {
    if query.is_empty() {
        return Err("empty_query: query must not be empty".into());
    }
    if max_results == 0 {
        return Err("invalid_max_results: must be at least 1".into());
    }
    let max_results = max_results.min(1000);
    let query_folded = query.to_lowercase();
    let mut files = Vec::new();
    collect_markdown_files(path, &mut files).map_err(|e| format!("io_error: {e}"))?;
    files.sort();
    let mut matches = Vec::new();
    let mut truncated = false;
    'files: for source in files {
        let content = read(&source, max_file_bytes)?;
        for (line_no, line) in content.lines().enumerate() {
            let matched = if case_sensitive {
                line.contains(query)
            } else {
                line.to_lowercase().contains(&query_folded)
            };
            if matched {
                if matches.len() == max_results {
                    truncated = true;
                    break 'files;
                }
                let mut chars = line.chars();
                let text: String = chars.by_ref().take(1000).collect();
                matches.push(MarkdownSearchMatch {
                    source: source.to_string_lossy().into_owned(),
                    line: line_no + 1,
                    text,
                    line_truncated: chars.next().is_some(),
                });
            }
        }
    }
    Ok(MarkdownSearchResult { matches, truncated })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownImageIssue {
    pub source: String,
    pub line: usize,
    pub destination: String,
    pub missing_alt: bool,
    pub missing_target: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownTable {
    pub source: String,
    pub line: usize,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownReferenceReport {
    pub definitions: Vec<MarkdownReferenceDefinition>,
    pub unresolved: Vec<MarkdownReferenceUse>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownReferenceDefinition {
    pub source: String,
    pub line: usize,
    pub identifier: String,
    pub destination: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MarkdownReferenceUse {
    pub source: String,
    pub line: usize,
    pub identifier: String,
}

fn markdown_source_lines(content: &str) -> Vec<(usize, &str)> {
    let mut result = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    for (index, line) in content.lines().enumerate() {
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        let marker = trimmed.as_bytes().first().copied();
        let count = marker.map_or(0, |b| trimmed.bytes().take_while(|c| *c == b).count());
        if indent <= 3 && count >= 3 && matches!(marker, Some(b'`' | b'~')) {
            match fence {
                None => fence = Some((marker.unwrap(), count)),
                Some((f, n)) if f == marker.unwrap() && count >= n => fence = None,
                _ => {}
            }
            continue;
        }
        if fence.is_none() {
            result.push((index + 1, line));
        }
    }
    result
}

pub fn validate_markdown_images(
    path: &Path,
    max_bytes: u64,
) -> Result<Vec<MarkdownImageIssue>, String> {
    let mut files = Vec::new();
    collect_markdown_files(path, &mut files).map_err(|e| format!("io_error: {e}"))?;
    files.sort();
    let mut issues = Vec::new();
    for source in files {
        let content = read(&source, max_bytes)?;
        for (line_no, line) in markdown_source_lines(&content) {
            for (alt, destination) in inline_images(line) {
                let path_part = destination.split(['#', '?']).next().unwrap_or("");
                let external = is_external_link(&destination) || path_part.starts_with('/');
                let missing_target = !path_part.is_empty()
                    && !external
                    && !source
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(path_part)
                        .exists();
                if alt.trim().is_empty() || missing_target {
                    issues.push(MarkdownImageIssue {
                        source: source.to_string_lossy().into_owned(),
                        line: line_no,
                        destination,
                        missing_alt: alt.trim().is_empty(),
                        missing_target,
                    });
                }
            }
        }
    }
    Ok(issues)
}

fn inline_images(line: &str) -> Vec<(String, String)> {
    let bytes = line.as_bytes();
    let mut images = Vec::new();
    let mut i = 0;
    let mut code_ticks = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let count = bytes[i..].iter().take_while(|b| **b == b'`').count();
            code_ticks = if code_ticks == 0 {
                count
            } else if code_ticks == count {
                0
            } else {
                code_ticks
            };
            i += count;
            continue;
        }
        if code_ticks == 0 && bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[') {
            if let Some(close) = bytes[i + 2..].iter().position(|b| *b == b']') {
                let alt_start = i + 2;
                let close = alt_start + close;
                if bytes.get(close + 1) == Some(&b'(') {
                    let mut start = close + 2;
                    while bytes.get(start).is_some_and(|b| b.is_ascii_whitespace()) {
                        start += 1;
                    }
                    if bytes.get(start) == Some(&b'<') {
                        start += 1;
                        if let Some(end) = bytes[start..].iter().position(|b| *b == b'>') {
                            images.push((
                                line[alt_start..close].to_string(),
                                line[start..start + end].to_string(),
                            ));
                            i = start + end + 1;
                            continue;
                        }
                    } else {
                        let mut end = start;
                        let mut depth = 0;
                        while end < bytes.len() {
                            match bytes[end] {
                                b'(' => depth += 1,
                                b')' if depth == 0 => break,
                                b')' => depth -= 1,
                                b' ' | b'\t' if depth == 0 => break,
                                _ => {}
                            }
                            end += 1;
                        }
                        if end > start {
                            images.push((
                                line[alt_start..close].to_string(),
                                line[start..end].to_string(),
                            ));
                        }
                        i = end;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    images
}

pub fn extract_markdown_tables(path: &Path, max_bytes: u64) -> Result<Vec<MarkdownTable>, String> {
    let mut files = Vec::new();
    collect_markdown_files(path, &mut files).map_err(|e| format!("io_error: {e}"))?;
    files.sort();
    let mut tables = Vec::new();
    for source in files {
        let content = read(&source, max_bytes)?;
        let lines = markdown_source_lines(&content);
        let mut i = 0;
        while i + 1 < lines.len() {
            if let (Some(headers), Some(delimiters)) =
                (pipe_cells(lines[i].1), pipe_cells(lines[i + 1].1))
            {
                if headers.len() == delimiters.len()
                    && delimiters.iter().all(|c| is_table_delimiter(c))
                {
                    let line = lines[i].0;
                    let mut rows = Vec::new();
                    i += 2;
                    while i < lines.len() {
                        let Some(cells) = pipe_cells(lines[i].1) else {
                            break;
                        };
                        if cells.len() != headers.len() {
                            break;
                        }
                        rows.push(cells);
                        i += 1;
                    }
                    tables.push(MarkdownTable {
                        source: source.to_string_lossy().into_owned(),
                        line,
                        headers,
                        rows,
                    });
                    continue;
                }
            }
            i += 1;
        }
    }
    Ok(tables)
}

fn pipe_cells(line: &str) -> Option<Vec<String>> {
    if !line.contains('|') {
        return None;
    }
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut escaped = false;
    for ch in line.trim().chars() {
        if escaped {
            cell.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '|' {
            cells.push(cell.trim().to_string());
            cell.clear();
        } else {
            cell.push(ch);
        }
    }
    if escaped {
        cell.push('\\');
    }
    cells.push(cell.trim().to_string());
    if cells.first().is_some_and(String::is_empty) {
        cells.remove(0);
    }
    if cells.last().is_some_and(String::is_empty) {
        cells.pop();
    }
    Some(cells)
}

fn is_table_delimiter(cell: &str) -> bool {
    let trimmed = cell.trim_matches(':');
    trimmed.len() >= 3
        && trimmed.bytes().all(|b| b == b'-')
        && cell.bytes().all(|b| b == b'-' || b == b':')
}

pub fn get_markdown_references(
    path: &Path,
    max_bytes: u64,
) -> Result<MarkdownReferenceReport, String> {
    let mut files = Vec::new();
    collect_markdown_files(path, &mut files).map_err(|e| format!("io_error: {e}"))?;
    files.sort();
    let mut definitions = Vec::new();
    let mut uses = Vec::new();
    let mut known = std::collections::HashSet::new();
    for source in files {
        let content = read(&source, max_bytes)?;
        for (line_no, line) in markdown_source_lines(&content) {
            if let Some((identifier, destination)) = parse_reference_definition(line) {
                known.insert(normalize_reference_id(&identifier));
                definitions.push(MarkdownReferenceDefinition {
                    source: source.to_string_lossy().into_owned(),
                    line: line_no,
                    identifier,
                    destination,
                });
            } else {
                for identifier in reference_uses(line) {
                    uses.push(MarkdownReferenceUse {
                        source: source.to_string_lossy().into_owned(),
                        line: line_no,
                        identifier,
                    });
                }
            }
        }
    }
    let unresolved = uses
        .into_iter()
        .filter(|u| !known.contains(&normalize_reference_id(&u.identifier)))
        .collect();
    Ok(MarkdownReferenceReport {
        definitions,
        unresolved,
    })
}

fn normalize_reference_id(id: &str) -> String {
    id.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn parse_reference_definition(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('[') {
        let close = trimmed.find("]:")?;
        let id = trimmed[1..close].trim();
        let rest = &trimmed[close + 2..];
        if !rest.starts_with(' ') && !rest.starts_with('\t') {
            return None;
        }
        let destination = rest.trim();
        if !id.is_empty() && !destination.is_empty() {
            return Some((id.to_string(), destination.to_string()));
        }
    }
    None
}

fn reference_uses(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut uses = Vec::new();
    let mut i = 0;
    let mut ticks = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let n = bytes[i..].iter().take_while(|b| **b == b'`').count();
            ticks = if ticks == 0 {
                n
            } else if ticks == n {
                0
            } else {
                ticks
            };
            i += n;
            continue;
        }
        if ticks == 0 && bytes[i] == b'[' {
            if let Some(close_rel) = bytes[i + 1..].iter().position(|b| *b == b']') {
                let close = i + 1 + close_rel;
                let label = &line[i + 1..close];
                if bytes.get(close + 1) == Some(&b'[') {
                    if let Some(id_close_rel) = bytes[close + 2..].iter().position(|b| *b == b']') {
                        let id = &line[close + 2..close + 2 + id_close_rel];
                        uses.push(if id.is_empty() {
                            label.to_string()
                        } else {
                            id.to_string()
                        });
                        i = close + 3 + id_close_rel;
                        continue;
                    }
                }
                i = close + 1;
                continue;
            }
        }
        i += 1;
    }
    uses
}

pub fn markdown_links(path: &Path, max_bytes: u64) -> Result<Vec<MarkdownLink>, String> {
    let mut files = Vec::new();
    collect_markdown_files(path, &mut files).map_err(|e| format!("io_error: {e}"))?;
    files.sort();
    let mut links = Vec::new();
    for source in files {
        let content = read(&source, max_bytes)?;
        for (line_no, destination) in markdown_link_destinations(&content) {
            links.push(MarkdownLink {
                source: source.to_string_lossy().into_owned(),
                line: line_no,
                destination,
            });
        }
    }
    Ok(links)
}

pub fn check_markdown_links(
    path: &Path,
    max_bytes: u64,
) -> Result<Vec<BrokenMarkdownLink>, String> {
    let mut files = Vec::new();
    collect_markdown_files(path, &mut files).map_err(|e| format!("io_error: {e}"))?;
    files.sort();
    let mut broken = Vec::new();
    for source in files {
        let content = read(&source, max_bytes)?;
        for (line_no, destination) in markdown_link_destinations(&content) {
            if is_external_link(&destination)
                || destination.starts_with('#')
                || destination.is_empty()
            {
                continue;
            }
            let path_part = destination.split(['#', '?']).next().unwrap_or("");
            if path_part.is_empty() || path_part.starts_with('/') {
                continue;
            }
            let target = source
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(path_part);
            if !target.exists() {
                broken.push(BrokenMarkdownLink {
                    source: source.to_string_lossy().into_owned(),
                    line: line_no,
                    destination,
                });
            }
        }
    }
    Ok(broken)
}

fn markdown_link_destinations(content: &str) -> Vec<(usize, String)> {
    let mut links = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    for (index, line) in content.lines().enumerate() {
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        let marker = trimmed.as_bytes().first().copied();
        let count = marker.map_or(0, |b| trimmed.bytes().take_while(|c| *c == b).count());
        if indent <= 3 && count >= 3 && matches!(marker, Some(b'`' | b'~')) {
            match fence {
                None => fence = Some((marker.unwrap(), count)),
                Some((f, n)) if f == marker.unwrap() && count >= n => fence = None,
                _ => {}
            }
            continue;
        }
        if fence.is_none() {
            links.extend(
                inline_link_destinations(line)
                    .into_iter()
                    .map(|d| (index + 1, d)),
            );
        }
    }
    links
}

fn collect_markdown_files(path: &Path, files: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
    if path.is_file() {
        files.push(path.to_path_buf());
    } else if path.is_dir() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                collect_markdown_files(&entry.path(), files)?;
            } else if kind.is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                files.push(entry.path());
            }
        }
    } else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "path not found",
        ));
    }
    Ok(())
}

fn is_external_link(destination: &str) -> bool {
    destination.starts_with("//")
        || destination.split_once(':').is_some_and(|(scheme, _)| {
            !scheme.is_empty()
                && scheme
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        })
}

fn inline_link_destinations(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    let mut code_ticks = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let count = bytes[i..].iter().take_while(|b| **b == b'`').count();
            code_ticks = if code_ticks == 0 {
                count
            } else if code_ticks == count {
                0
            } else {
                code_ticks
            };
            i += count;
            continue;
        }
        if code_ticks == 0 && bytes[i] == b']' && bytes.get(i + 1) == Some(&b'(') {
            let mut start = i + 2;
            while bytes.get(start).is_some_and(|b| b.is_ascii_whitespace()) {
                start += 1;
            }
            if bytes.get(start) == Some(&b'<') {
                start += 1;
                if let Some(end) = bytes[start..].iter().position(|b| *b == b'>') {
                    found.push(line[start..start + end].to_string());
                    i = start + end + 1;
                    continue;
                }
            } else {
                let mut end = start;
                let mut depth = 0;
                while end < bytes.len() {
                    match bytes[end] {
                        b'(' => depth += 1,
                        b')' if depth == 0 => break,
                        b')' => depth -= 1,
                        b' ' | b'\t' if depth == 0 => break,
                        _ => {}
                    }
                    end += 1;
                }
                if end > start {
                    found.push(line[start..end].to_string());
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    found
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

    #[test]
    fn markdown_outline_skips_fenced_code_and_reports_lines() {
        let headings = markdown_headings("# Intro\n\n```md\n## example\n```\n  ### Details ###\n");
        assert_eq!(headings.len(), 2);
        assert_eq!(
            (
                headings[0].level,
                headings[0].title.as_str(),
                headings[0].line
            ),
            (1, "Intro", 1)
        );
        assert_eq!(
            (
                headings[1].level,
                headings[1].title.as_str(),
                headings[1].line
            ),
            (3, "Details", 6)
        );
    }

    #[test]
    fn reads_section_until_next_heading_of_same_or_higher_level() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("guide.md");
        std::fs::write(
            &path,
            "# Guide\nintro\n## Install\none\n### Note\ntwo\n## Usage\nthree\n",
        )
        .unwrap();
        assert_eq!(
            markdown_section(&path, 1000, "Install", None).unwrap(),
            "one\n### Note\ntwo\n"
        );
    }

    #[test]
    fn repeated_section_titles_require_occurrence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("guide.md");
        std::fs::write(&path, "# One\na\n# One\nb\n").unwrap();
        assert!(markdown_section(&path, 1000, "One", None)
            .unwrap_err()
            .starts_with("ambiguous_heading:"));
        assert_eq!(
            markdown_section(&path, 1000, "One", Some(2)).unwrap(),
            "b\n"
        );
    }

    #[test]
    fn checks_relative_inline_links_recursively_and_skips_external_or_code() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(
            dir.path().join("index.md"),
            "[ok](nested/guide.md) [bad](missing.md) [web](https://example.com)\n`[code](ghost.md)`\n```md\n[code](ghost2.md)\n```\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("nested/guide.md"), "# Guide\n").unwrap();
        let broken = check_markdown_links(dir.path(), 1000).unwrap();
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].destination, "missing.md");
        assert_eq!(broken[0].line, 1);
    }

    #[test]
    fn lists_relative_and_external_links_with_source_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("links.md");
        std::fs::write(&path, "[local](guide.md)\n[web](https://example.com)\n").unwrap();
        let links = markdown_links(&path, 1000).unwrap();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].destination, "guide.md");
        assert_eq!(links[1].destination, "https://example.com");
        assert_eq!((links[0].line, links[1].line), (1, 2));
    }

    #[test]
    fn replaces_only_the_requested_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("guide.md");
        let coordinator = WriteCoordinator::new();
        write(
            &coordinator,
            &path,
            "# Guide\nintro\n## Install\nold\n## Usage\nkeep\n",
        )
        .unwrap();
        replace_markdown_section(&coordinator, &path, 1000, "Install", None, "new").unwrap();
        assert_eq!(
            read(&path, 1000).unwrap(),
            "# Guide\nintro\n## Install\nnew\n## Usage\nkeep\n"
        );
    }

    #[test]
    fn validates_duplicate_h1_and_heading_level_jumps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("headings.md");
        std::fs::write(&path, "# Intro\n### Setup\n# Intro\n").unwrap();
        let issues = validate_markdown_headings(&path, 1000).unwrap();
        assert_eq!(issues.len(), 3);
        assert_eq!(issues[0].kind, "heading_level_jump");
        assert_eq!(issues[0].line, 2);
        assert_eq!(issues[1].kind, "duplicate_heading");
        assert_eq!(issues[1].related_line, Some(1));
        assert_eq!(issues[2].kind, "multiple_h1");
    }

    #[test]
    fn generates_nested_toc_with_duplicate_anchor_suffixes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("toc.md");
        std::fs::write(&path, "# Quick Start\n## Install\n## Install\n").unwrap();
        assert_eq!(
            generate_markdown_toc(&path, 1000).unwrap(),
            "- [Quick Start](#quick-start)\n  - [Install](#install)\n  - [Install](#install-1)"
        );
    }

    #[test]
    fn validates_missing_image_alt_and_relative_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("images.md");
        std::fs::write(dir.path().join("ok.png"), b"image").unwrap();
        std::fs::write(
            &path,
            "![ ](ok.png) ![missing](bad.png)\n```md\n![](ignored.png)\n```\n",
        )
        .unwrap();
        let issues = validate_markdown_images(&path, 1000).unwrap();
        assert_eq!(issues.len(), 2);
        assert!(issues[0].missing_alt);
        assert!(!issues[0].missing_target);
        assert!(!issues[1].missing_alt);
        assert!(issues[1].missing_target);
    }

    #[test]
    fn extracts_pipe_tables_and_unescapes_pipes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("table.md");
        std::fs::write(&path, "| Name | Value |\n| --- | :---: |\n| A\\|B | 2 |\n").unwrap();
        let tables = extract_markdown_tables(&path, 1000).unwrap();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].headers, ["Name", "Value"]);
        assert_eq!(tables[0].rows, [vec!["A|B".to_string(), "2".to_string()]]);
    }

    #[test]
    fn resolves_full_and_collapsed_reference_links() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("refs.md");
        std::fs::write(
            &path,
            "[ID]: guide.md\n[link][ id ] [ID][] [bad][missing] `[code][nope]`\n",
        )
        .unwrap();
        let report = get_markdown_references(&path, 1000).unwrap();
        assert_eq!(report.definitions.len(), 1);
        assert_eq!(report.unresolved.len(), 1);
        assert_eq!(report.unresolved[0].identifier, "missing");
    }

    #[test]
    fn searches_recursively_with_case_mode_and_result_limit() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("a.md"), "Rust\nrust\nother\n").unwrap();
        std::fs::write(dir.path().join("nested/b.md"), "RUST\n").unwrap();
        let insensitive = search_markdown(dir.path(), 1000, "rust", false, 2).unwrap();
        assert_eq!(insensitive.matches.len(), 2);
        assert!(insensitive.truncated);
        let sensitive = search_markdown(dir.path(), 1000, "Rust", true, 10).unwrap();
        assert_eq!(sensitive.matches.len(), 1);
        assert_eq!(
            sensitive.matches[0].source,
            dir.path().join("a.md").to_string_lossy()
        );
    }

    #[test]
    fn lists_files_with_glob_and_recursion() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("one.rs"), "a").unwrap();
        std::fs::write(dir.path().join("two.md"), "b").unwrap();
        std::fs::write(dir.path().join("nested/three.rs"), "ccc").unwrap();
        let result = list_files(dir.path(), true, "*.rs", 10).unwrap();
        assert_eq!(result.files.len(), 2);
        assert!(result.files.iter().any(|file| file.size_bytes == 1));
        assert!(!result.truncated);
    }

    #[test]
    fn reads_requested_line_range_with_pagination() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lines.rs");
        std::fs::write(&path, "one\ntwo\nthree\nfour\n").unwrap();
        let result = read_file_lines(&path, 100, 2, 2).unwrap();
        assert_eq!(
            result
                .lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>(),
            ["two", "three"]
        );
        assert_eq!(result.next_line, Some(4));
        assert_eq!(result.total_lines, 4);
    }

    #[test]
    fn file_patch_previews_then_applies_unique_expected_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.rs");
        let coordinator = WriteCoordinator::new();
        write(&coordinator, &path, "let value = 1;\n").unwrap();
        let preview = apply_file_patch(&coordinator, &path, 100, "= 1", "= 2", true).unwrap();
        assert!(!preview.applied);
        assert_eq!(read(&path, 100).unwrap(), "let value = 1;\n");
        let applied = apply_file_patch(&coordinator, &path, 100, "= 1", "= 2", false).unwrap();
        assert!(applied.applied);
        assert_eq!(read(&path, 100).unwrap(), "let value = 2;\n");
    }

    #[test]
    fn regex_search_walks_directories_skips_binary_and_caps_matches() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn alpha() {}\nfn beta() {}\n").unwrap();
        std::fs::write(dir.path().join("nested/b.rs"), "fn gamma() {}\n").unwrap();
        std::fs::write(dir.path().join("binary.bin"), [0xff, 0xfe]).unwrap();
        let result = search_files(dir.path(), 1000, r"^fn\s+\w+", true, false, 2).unwrap();
        assert_eq!(result.matches.len(), 2);
        assert!(result.truncated);
        assert_eq!(result.skipped_files, 1);
        assert!(search_files(dir.path(), 1000, "(", true, false, 10)
            .unwrap_err()
            .starts_with("invalid_regex:"));
    }

    #[test]
    fn patch_rejects_ambiguous_expected_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("duplicate.rs");
        let coordinator = WriteCoordinator::new();
        write(&coordinator, &path, "x = 1;\nx = 1;\n").unwrap();
        assert!(
            apply_file_patch(&coordinator, &path, 100, "x = 1", "x = 2", false)
                .unwrap_err()
                .starts_with("ambiguous_match:")
        );
        assert_eq!(read(&path, 100).unwrap(), "x = 1;\nx = 1;\n");
    }
}
