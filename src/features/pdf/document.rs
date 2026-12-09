//! Read-only PDF inspection, text extraction and search.
//!
//! The module is independent of the CSV service: it owns PDF parsing and the
//! MCP adapters. Paths are resolved through the filesystem [`PathGuard`], so the
//! same allowlist and size ceiling apply. Only PDFs with a text layer are
//! supported; scanned images are not OCR'd.

use std::path::PathBuf;

use lopdf::Document;

use crate::features::filesystem::paths::{FsError, PathGuard};

/// Default cap on characters returned by `extract_pdf_text`.
pub const DEFAULT_MAX_CHARS: usize = 100_000;
/// Hard cap on characters returned by `extract_pdf_text`.
pub const MAX_CHARS: usize = 1_000_000;
/// Default number of search matches returned.
pub const DEFAULT_MAX_RESULTS: usize = 50;
/// Hard cap on search matches returned.
pub const MAX_RESULTS: usize = 500;
/// Default number of characters shown around a search match.
pub const DEFAULT_CONTEXT_CHARS: usize = 80;
/// Hard cap on characters shown around a search match.
pub const MAX_CONTEXT_CHARS: usize = 500;

/// Stable error codes for the PDF tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    /// A path or file error shared with the filesystem tools.
    Path(FsError),
    /// The file is not a readable PDF.
    InvalidPdf(String),
    /// The document is encrypted and cannot be read without a password.
    Encrypted(String),
    /// A search query is empty.
    InvalidQuery(String),
    /// A requested page number is out of range.
    InvalidPage(String),
    /// Any other I/O failure.
    Io(String),
}

impl PdfError {
    /// Stable error code used in MCP responses.
    pub fn code(&self) -> &'static str {
        match self {
            PdfError::Path(error) => error.code(),
            PdfError::InvalidPdf(_) => "invalid_pdf",
            PdfError::Encrypted(_) => "pdf_encrypted",
            PdfError::InvalidQuery(_) => "invalid_query",
            PdfError::InvalidPage(_) => "invalid_page",
            PdfError::Io(_) => "io_error",
        }
    }

    /// Human-readable detail without the code prefix.
    pub fn message(&self) -> &str {
        match self {
            PdfError::Path(error) => error.message(),
            PdfError::InvalidPdf(message)
            | PdfError::Encrypted(message)
            | PdfError::InvalidQuery(message)
            | PdfError::InvalidPage(message)
            | PdfError::Io(message) => message,
        }
    }
}

impl From<FsError> for PdfError {
    fn from(error: FsError) -> Self {
        PdfError::Path(error)
    }
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for PdfError {}

/// Document metadata read from the PDF `Info` dictionary.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PdfMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    pub creation_date: Option<String>,
    pub mod_date: Option<String>,
}

/// Result of `pdf_info`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PdfInfo {
    pub path: String,
    pub version: String,
    pub pages: usize,
    pub encrypted: bool,
    pub metadata: PdfMetadata,
}

/// Text of one page.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PageText {
    pub page: u32,
    pub text: String,
}

/// Result of `extract_pdf_text`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ExtractResult {
    pub path: String,
    pub pages: Vec<PageText>,
    pub total_chars: usize,
    pub truncated: bool,
}

/// One search hit.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SearchMatch {
    pub page: u32,
    pub snippet: String,
}

/// Result of `search_pdf_text`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SearchResult {
    pub path: String,
    pub query: String,
    pub matches: Vec<SearchMatch>,
    pub total_matches: usize,
    pub truncated: bool,
}

/// Resolve, size-check and parse a PDF file.
fn load(guard: &PathGuard, raw: &str, max_bytes: u64) -> Result<(PathBuf, Document), PdfError> {
    let path = guard.resolve_existing(raw)?;
    let metadata = std::fs::metadata(&path).map_err(|error| PdfError::Io(error.to_string()))?;
    if !metadata.is_file() {
        return Err(PdfError::Path(FsError::NotAFile(format!(
            "{} không phải file",
            path.display()
        ))));
    }
    if metadata.len() > max_bytes {
        return Err(PdfError::Path(FsError::FileTooLarge(format!(
            "vượt trần {max_bytes} byte"
        ))));
    }
    let bytes = std::fs::read(&path).map_err(|error| PdfError::Io(error.to_string()))?;
    if bytes.len() as u64 > max_bytes {
        return Err(PdfError::Path(FsError::FileTooLarge(format!(
            "vượt trần {max_bytes} byte"
        ))));
    }
    let document =
        Document::load_mem(&bytes).map_err(|error| PdfError::InvalidPdf(error.to_string()))?;
    Ok((path, document))
}

/// Read the `Info` dictionary, following a reference when present.
fn info_dictionary(document: &Document) -> Option<&lopdf::Dictionary> {
    let info = document.trailer.get(b"Info").ok()?;
    match info {
        lopdf::Object::Reference(id) => document.get_dictionary(*id).ok(),
        lopdf::Object::Dictionary(dictionary) => Some(dictionary),
        _ => None,
    }
}

/// Read one metadata string, decoding UTF-16BE and UTF-8 byte-order marks.
fn info_string(dictionary: &lopdf::Dictionary, key: &[u8]) -> Option<String> {
    let bytes = dictionary.get(key).ok()?.as_str().ok()?;
    Some(decode_pdf_string(bytes))
}

/// Decode a PDF text string: UTF-16BE with BOM, UTF-8 with BOM, UTF-8, or Latin-1.
fn decode_pdf_string(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|byte| *byte as char).collect(),
    }
}

/// Inspect a PDF: version, page count, encryption flag and metadata.
pub fn pdf_info(guard: &PathGuard, raw: &str, max_bytes: u64) -> Result<PdfInfo, PdfError> {
    let (path, document) = load(guard, raw, max_bytes)?;
    let pages = document.get_pages().len();
    let encrypted = document.is_encrypted();
    let metadata = match info_dictionary(&document) {
        Some(dictionary) => PdfMetadata {
            title: info_string(dictionary, b"Title"),
            author: info_string(dictionary, b"Author"),
            subject: info_string(dictionary, b"Subject"),
            keywords: info_string(dictionary, b"Keywords"),
            creator: info_string(dictionary, b"Creator"),
            producer: info_string(dictionary, b"Producer"),
            creation_date: info_string(dictionary, b"CreationDate"),
            mod_date: info_string(dictionary, b"ModDate"),
        },
        None => PdfMetadata::default(),
    };
    Ok(PdfInfo {
        path: path.to_string_lossy().into_owned(),
        version: document.version.clone(),
        pages,
        encrypted,
        metadata,
    })
}

/// Extract text from the whole document or the requested pages.
pub fn extract_text(
    guard: &PathGuard,
    raw: &str,
    pages: Option<&[u32]>,
    max_chars: Option<usize>,
    max_bytes: u64,
) -> Result<ExtractResult, PdfError> {
    let (path, document) = load(guard, raw, max_bytes)?;
    if document.is_encrypted() {
        return Err(PdfError::Encrypted(
            "tài liệu được mã hóa, cần mật khẩu".to_string(),
        ));
    }
    let total_pages = document.get_pages().len() as u32;
    let requested: Vec<u32> = match pages {
        Some(list) if !list.is_empty() => {
            for page in list {
                if *page == 0 || *page > total_pages {
                    return Err(PdfError::InvalidPage(format!(
                        "trang {page} ngoài khoảng 1..={total_pages}"
                    )));
                }
            }
            list.to_vec()
        }
        _ => (1..=total_pages).collect(),
    };
    let limit = max_chars.unwrap_or(DEFAULT_MAX_CHARS).clamp(1, MAX_CHARS);
    let chunks = document.extract_text_chunks(&requested);
    let mut out = Vec::new();
    let mut used = 0usize;
    let mut truncated = false;
    for (page, chunk) in requested.iter().zip(chunks) {
        let text = chunk.map_err(|error| PdfError::InvalidPdf(error.to_string()))?;
        if used >= limit {
            truncated = true;
            break;
        }
        let remaining = limit - used;
        let char_count = text.chars().count();
        let (piece, cut) = if char_count > remaining {
            (text.chars().take(remaining).collect::<String>(), true)
        } else {
            (text, false)
        };
        used += piece.chars().count();
        out.push(PageText {
            page: *page,
            text: piece,
        });
        if cut {
            truncated = true;
            break;
        }
    }
    Ok(ExtractResult {
        path: path.to_string_lossy().into_owned(),
        pages: out,
        total_chars: used,
        truncated,
    })
}

/// Find every occurrence of `needle` in `haystack`, returning char offsets.
fn find_all(haystack: &[char], needle: &[char]) -> Vec<usize> {
    let mut hits = Vec::new();
    if needle.is_empty() || needle.len() > haystack.len() {
        return hits;
    }
    let mut index = 0;
    while index + needle.len() <= haystack.len() {
        if haystack[index..index + needle.len()] == *needle {
            hits.push(index);
            index += needle.len();
        } else {
            index += 1;
        }
    }
    hits
}

/// Build a snippet of `context` characters around a match.
fn snippet(chars: &[char], start: usize, len: usize, context: usize) -> String {
    let begin = start.saturating_sub(context);
    let end = (start + len + context).min(chars.len());
    chars[begin..end].iter().collect()
}

/// Search the text layer of a PDF for a query.
#[allow(clippy::too_many_arguments)]
pub fn search_text(
    guard: &PathGuard,
    raw: &str,
    query: &str,
    case_sensitive: bool,
    max_results: Option<usize>,
    context_chars: Option<usize>,
    max_bytes: u64,
) -> Result<SearchResult, PdfError> {
    if query.trim().is_empty() {
        return Err(PdfError::InvalidQuery("query rỗng".to_string()));
    }
    let (path, document) = load(guard, raw, max_bytes)?;
    if document.is_encrypted() {
        return Err(PdfError::Encrypted(
            "tài liệu được mã hóa, cần mật khẩu".to_string(),
        ));
    }
    let total_pages = document.get_pages().len() as u32;
    let requested: Vec<u32> = (1..=total_pages).collect();
    let chunks = document.extract_text_chunks(&requested);
    let limit = max_results
        .unwrap_or(DEFAULT_MAX_RESULTS)
        .clamp(1, MAX_RESULTS);
    let context = context_chars
        .unwrap_or(DEFAULT_CONTEXT_CHARS)
        .clamp(1, MAX_CONTEXT_CHARS);
    let needle: Vec<char> = if case_sensitive {
        query.chars().collect()
    } else {
        query.to_lowercase().chars().collect()
    };
    let mut matches = Vec::new();
    let mut total = 0usize;
    for (page, chunk) in requested.iter().zip(chunks) {
        let text = chunk.map_err(|error| PdfError::InvalidPdf(error.to_string()))?;
        let searched: Vec<char> = if case_sensitive {
            text.chars().collect()
        } else {
            text.to_lowercase().chars().collect()
        };
        for start in find_all(&searched, &needle) {
            total += 1;
            if matches.len() < limit {
                matches.push(SearchMatch {
                    page: *page,
                    snippet: snippet(&searched, start, needle.len(), context),
                });
            }
        }
    }
    Ok(SearchResult {
        path: path.to_string_lossy().into_owned(),
        query: query.to_string(),
        matches,
        total_matches: total,
        truncated: total > limit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal one-page PDF with the given text in its content stream.
    fn minimal_pdf(text: &str) -> Vec<u8> {
        let content = format!("BT /F1 24 Tf 72 720 Td ({text}) Tj ET");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                content
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (index, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.push_str(&format!("{} 0 obj\n{}\nendobj\n", index + 1, body));
        }
        let xref = out.len();
        out.push_str(&format!("xref\n0 {}\n", objects.len() + 1));
        out.push_str("0000000000 65535 f \n");
        for offset in &offsets {
            out.push_str(&format!("{offset:010} 00000 n \n"));
        }
        out.push_str(&format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            xref
        ));
        out.into_bytes()
    }

    fn guard(dir: &std::path::Path) -> PathGuard {
        PathGuard::new(vec![dir.to_path_buf()]).unwrap()
    }

    fn write_pdf(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn reads_info_and_page_count() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "one.pdf", &minimal_pdf("Hello"));
        let info = pdf_info(&guard(dir.path()), path.to_str().unwrap(), 1 << 20).unwrap();
        assert_eq!(info.pages, 1);
        assert!(!info.encrypted);
        assert_eq!(info.version, "1.4");
    }

    #[test]
    fn extracts_text_from_a_page() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "one.pdf", &minimal_pdf("Hello PDF"));
        let result = extract_text(
            &guard(dir.path()),
            path.to_str().unwrap(),
            None,
            None,
            1 << 20,
        )
        .unwrap();
        assert_eq!(result.pages.len(), 1);
        assert!(result.pages[0].text.contains("Hello PDF"));
        assert!(!result.truncated);
    }

    #[test]
    fn truncates_when_over_the_character_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "one.pdf", &minimal_pdf("Hello PDF"));
        let result = extract_text(
            &guard(dir.path()),
            path.to_str().unwrap(),
            None,
            Some(3),
            1 << 20,
        )
        .unwrap();
        assert!(result.truncated);
        assert_eq!(result.total_chars, 3);
    }

    #[test]
    fn rejects_out_of_range_pages() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "one.pdf", &minimal_pdf("Hello"));
        let error = extract_text(
            &guard(dir.path()),
            path.to_str().unwrap(),
            Some(&[2]),
            None,
            1 << 20,
        )
        .unwrap_err();
        assert_eq!(error.code(), "invalid_page");
    }

    #[test]
    fn searches_text_and_reports_matches() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "one.pdf", &minimal_pdf("Hello PDF world"));
        let result = search_text(
            &guard(dir.path()),
            path.to_str().unwrap(),
            "pdf",
            false,
            None,
            None,
            1 << 20,
        )
        .unwrap();
        assert_eq!(result.total_matches, 1);
        assert_eq!(result.matches[0].page, 1);
        assert!(result.matches[0].snippet.to_lowercase().contains("pdf"));
    }

    #[test]
    fn rejects_empty_query() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "one.pdf", &minimal_pdf("Hello"));
        let error = search_text(
            &guard(dir.path()),
            path.to_str().unwrap(),
            "   ",
            false,
            None,
            None,
            1 << 20,
        )
        .unwrap_err();
        assert_eq!(error.code(), "invalid_query");
    }

    #[test]
    fn rejects_non_pdf_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "note.txt", b"not a pdf");
        let error = pdf_info(&guard(dir.path()), path.to_str().unwrap(), 1 << 20).unwrap_err();
        assert_eq!(error.code(), "invalid_pdf");
    }

    #[test]
    fn rejects_files_over_the_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pdf(dir.path(), "one.pdf", &minimal_pdf("Hello"));
        let error = pdf_info(&guard(dir.path()), path.to_str().unwrap(), 4).unwrap_err();
        assert_eq!(error.code(), "file_too_large");
    }

    #[test]
    fn rejects_paths_outside_the_allowlist() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let path = write_pdf(outside.path(), "one.pdf", &minimal_pdf("Hello"));
        let error = pdf_info(&guard(dir.path()), path.to_str().unwrap(), 1 << 20).unwrap_err();
        assert_eq!(error.code(), "path_not_allowed");
    }

    #[test]
    fn decodes_utf16_and_utf8_metadata_strings() {
        assert_eq!(decode_pdf_string(&[0xFE, 0xFF, 0x00, 0x41]), "A");
        assert_eq!(decode_pdf_string(&[0xEF, 0xBB, 0xBF, b'B']), "B");
        assert_eq!(decode_pdf_string(b"plain"), "plain");
    }
}
