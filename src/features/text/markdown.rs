use super::*;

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
    let direct_file = path.is_file();
    let mut matches = Vec::new();
    let mut truncated = false;
    super::files::visit_files(path, true, &mut |source| {
        if !direct_file
            && !source
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            return Ok(false);
        }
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
                    return Ok(true);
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
        Ok(false)
    })?;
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
