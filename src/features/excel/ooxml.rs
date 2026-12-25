//! Minimal OOXML (XLSX) package surgery for format-preserving cell edits.
//!
//! The package is treated as a list of zip parts. An edit rewrites only the
//! `<c>` element of each changed cell inside the worksheet part; every other
//! part (charts, images, pivot tables, VBA, ...) is copied byte for byte, so
//! nothing outside the edited cells is lost.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

/// Largest package accepted, guarding against zip bombs.
const MAX_ENTRIES: usize = 50_000;
/// Largest single part read into memory.
const MAX_PART_BYTES: u64 = 256 * 1024 * 1024;

/// What one zip part is, derived from its path inside the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Worksheet,
    Workbook,
    Relationships,
    Styles,
    SharedStrings,
    Theme,
    Chart,
    Image,
    PivotTable,
    PivotCache,
    Table,
    Drawing,
    Vba,
    Comment,
    CalcChain,
    DocProps,
    ContentTypes,
    Other,
}

impl PartKind {
    /// Stable label used in tool responses.
    pub fn as_str(self) -> &'static str {
        match self {
            PartKind::Worksheet => "worksheet",
            PartKind::Workbook => "workbook",
            PartKind::Relationships => "relationships",
            PartKind::Styles => "styles",
            PartKind::SharedStrings => "shared_strings",
            PartKind::Theme => "theme",
            PartKind::Chart => "chart",
            PartKind::Image => "image",
            PartKind::PivotTable => "pivot_table",
            PartKind::PivotCache => "pivot_cache",
            PartKind::Table => "table",
            PartKind::Drawing => "drawing",
            PartKind::Vba => "vba",
            PartKind::Comment => "comment",
            PartKind::CalcChain => "calc_chain",
            PartKind::DocProps => "doc_props",
            PartKind::ContentTypes => "content_types",
            PartKind::Other => "other",
        }
    }
}

/// One part of the package.
#[derive(Debug, Clone)]
pub struct PartInfo {
    pub name: String,
    pub kind: PartKind,
    pub bytes: u64,
}

/// Classifies a zip entry by its package path.
pub fn classify_part(name: &str) -> PartKind {
    let lower = name.to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    if base.starts_with("sheet") && lower.starts_with("xl/worksheets/") && lower.ends_with(".xml") {
        PartKind::Worksheet
    } else if lower == "xl/workbook.xml" {
        PartKind::Workbook
    } else if base.ends_with(".rels") {
        PartKind::Relationships
    } else if lower == "xl/styles.xml" {
        PartKind::Styles
    } else if lower == "xl/sharedstrings.xml" {
        PartKind::SharedStrings
    } else if lower.starts_with("xl/theme/") {
        PartKind::Theme
    } else if lower.starts_with("xl/charts/") || lower.starts_with("xl/chart") {
        PartKind::Chart
    } else if lower.starts_with("xl/media/") {
        PartKind::Image
    } else if lower.starts_with("xl/pivottables/") {
        PartKind::PivotTable
    } else if lower.starts_with("xl/pivotcache/") {
        PartKind::PivotCache
    } else if lower.starts_with("xl/tables/") {
        PartKind::Table
    } else if lower.starts_with("xl/drawings/") {
        PartKind::Drawing
    } else if lower.starts_with("xl/vbaproject") || base == "vbaproject.bin" {
        PartKind::Vba
    } else if lower.starts_with("xl/comments") {
        PartKind::Comment
    } else if lower == "xl/calchain.xml" || lower == "xl/calcchain.xml" {
        PartKind::CalcChain
    } else if lower.starts_with("docprops/") {
        PartKind::DocProps
    } else if lower == "[content_types].xml" {
        PartKind::ContentTypes
    } else {
        PartKind::Other
    }
}

/// Reads the size and kind of every part without loading its content.
pub fn read_parts_meta(path: &Path) -> Result<Vec<PartInfo>, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("io_error: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("invalid_xlsx: {error}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(format!("package_too_many_entries: exceeds {MAX_ENTRIES}"));
    }
    let mut parts = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| format!("invalid_xlsx: {error}"))?;
        if !entry.is_file() {
            continue;
        }
        let name = entry
            .enclosed_name()
            .ok_or_else(|| "unsafe_package_path: entry escapes package root".to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let kind = classify_part(&name);
        parts.push(PartInfo {
            name,
            kind,
            bytes: entry.size(),
        });
    }
    Ok(parts)
}

/// Reads the content of the named parts only.
fn read_named_parts(path: &Path, names: &[&str]) -> Result<HashMap<String, Vec<u8>>, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("io_error: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("invalid_xlsx: {error}"))?;
    let mut found = HashMap::new();
    for name in names {
        let mut entry = archive
            .by_name(name)
            .map_err(|error| format!("invalid_xlsx: {name}: {error}"))?;
        if entry.size() > MAX_PART_BYTES {
            return Err(format!(
                "part_too_large: {name} exceeds {MAX_PART_BYTES} bytes"
            ));
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        std::io::Read::read_to_end(&mut entry, &mut bytes)
            .map_err(|error| format!("invalid_xlsx: {name}: {error}"))?;
        found.insert((*name).to_string(), bytes);
    }
    Ok(found)
}

/// Reads every part of a package into memory, refusing unsafe or oversized input.
///
/// Test helper: the production paths use `read_parts_meta` and `write_preserving`
/// so a save never holds the whole package in memory.
#[cfg(test)]
pub fn read_parts(path: &Path) -> Result<Vec<(PartInfo, Vec<u8>)>, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("io_error: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("invalid_xlsx: {error}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(format!("package_too_many_entries: exceeds {MAX_ENTRIES}"));
    }
    let mut parts = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("invalid_xlsx: {error}"))?;
        if !entry.is_file() {
            continue;
        }
        if entry.size() > MAX_PART_BYTES {
            return Err(format!(
                "part_too_large: {} exceeds {MAX_PART_BYTES} bytes",
                entry.name().unwrap_or_default()
            ));
        }
        let name = entry
            .enclosed_name()
            .ok_or_else(|| "unsafe_package_path: entry escapes package root".to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let kind = classify_part(&name);
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        std::io::Read::read_to_end(&mut entry, &mut bytes)
            .map_err(|error| format!("invalid_xlsx: {name}: {error}"))?;
        parts.push((
            PartInfo {
                name,
                kind,
                bytes: bytes.len() as u64,
            },
            bytes,
        ));
    }
    Ok(parts)
}

/// Maps worksheet names to their part paths using `workbook.xml` and its rels.
pub fn sheet_part_map(path: &Path) -> Result<HashMap<String, String>, String> {
    let named = read_named_parts(path, &["xl/workbook.xml", "xl/_rels/workbook.xml.rels"])?;
    let workbook = named
        .get("xl/workbook.xml")
        .ok_or_else(|| "invalid_xlsx: missing xl/workbook.xml".to_string())?;
    let rels = named
        .get("xl/_rels/workbook.xml.rels")
        .ok_or_else(|| "invalid_xlsx: missing xl/_rels/workbook.xml.rels".to_string())?;

    // Relationship id -> target part path.
    let mut targets: HashMap<String, String> = HashMap::new();
    let rels_text = String::from_utf8_lossy(rels);
    let mut reader = Reader::from_str(&rels_text);
    reader.config_mut().trim_text(false);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() == b"Relationship" {
                    let attributes = attributes(&element)?;
                    if let (Some(id), Some(target)) =
                        (attributes.get("Id"), attributes.get("Target"))
                    {
                        targets.insert(id.clone(), normalize_target(target));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(format!("invalid_xlsx: relationships: {error}")),
        }
    }

    // Sheet name -> relationship id.
    let mut map = HashMap::new();
    let workbook_text = String::from_utf8_lossy(workbook);
    let mut reader = Reader::from_str(&workbook_text);
    reader.config_mut().trim_text(false);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() == b"sheet" {
                    let attributes = attributes(&element)?;
                    if let (Some(name), Some(id)) = (
                        attributes.get("name"),
                        attributes.get("r:id").or_else(|| attributes.get("id")),
                    ) {
                        if let Some(target) = targets.get(id) {
                            map.insert(name.clone(), target.clone());
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(format!("invalid_xlsx: workbook: {error}")),
        }
    }
    Ok(map)
}

/// Resolves a relationship target to a package path.
fn normalize_target(target: &str) -> String {
    let target = target.trim_start_matches('/');
    if target.starts_with("xl/") {
        target.to_string()
    } else {
        format!("xl/{}", target.trim_start_matches("./"))
    }
}

/// Reads an element's attributes into a map, keyed by qualified name.
fn attributes(element: &BytesStart<'_>) -> Result<HashMap<String, String>, String> {
    let mut map = HashMap::new();
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| format!("invalid_xlsx: {error}"))?;
        let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
        let value = attribute
            .unescape_value()
            .map_err(|error| format!("invalid_xlsx: {error}"))?
            .into_owned();
        map.insert(key, value);
    }
    Ok(map)
}

/// A cell value written back into a worksheet part.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Number(f64),
    Text(String),
    Bool(bool),
    Blank,
}

/// Builds a `<c>` element for `cell_ref`, keeping `style` when present.
fn cell_xml(cell_ref: &str, style: Option<&str>, value: &CellValue) -> String {
    let style = style
        .map(|style| format!(" s=\"{style}\""))
        .unwrap_or_default();
    match value {
        CellValue::Number(number) => {
            let text = if number.fract() == 0.0 && number.abs() < 1e15 {
                format!("{}", *number as i64)
            } else {
                format!("{number}")
            };
            format!("<c r=\"{cell_ref}\"{style}><v>{text}</v></c>")
        }
        CellValue::Bool(flag) => format!(
            "<c r=\"{cell_ref}\"{style} t=\"b\"><v>{}</v></c>",
            if *flag { 1 } else { 0 }
        ),
        CellValue::Text(text) => format!(
            "<c r=\"{cell_ref}\"{style} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            escape_xml(text)
        ),
        CellValue::Blank => format!("<c r=\"{cell_ref}\"{style}/>"),
    }
}

/// Escapes text for XML content.
fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Rewrites the `<c>` element of each changed cell, keeping everything else.
///
/// `changes` is keyed by one-based `(row, column)`. A cell that has no `<c>`
/// element in the source is reported as `invalid_reference` rather than created.
pub fn patch_sheet_cells(
    xml: &str,
    changes: &HashMap<(usize, usize), CellValue>,
) -> Result<(String, usize), String> {
    if changes.is_empty() {
        return Ok((xml.to_string(), 0));
    }
    let wanted: HashMap<String, &CellValue> = changes
        .iter()
        .map(|((row, column), value)| (format!("{}{}", column_name(*column), row), value))
        .collect();

    // Byte ranges of the `<c>` elements to replace, with their style attribute.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut found: HashSet<String> = HashSet::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader
            .read_event()
            .map_err(|error| format!("invalid_xlsx: worksheet: {error}"))?;
        let end = reader.buffer_position() as usize;
        let (element, self_closing) = match event {
            Event::Start(element) => (element, false),
            Event::Empty(element) => (element, true),
            Event::Eof => break,
            _ => continue,
        };
        if element.local_name().as_ref() != b"c" {
            continue;
        }
        let attributes = attributes(&element)?;
        let Some(reference) = attributes.get("r") else {
            continue;
        };
        let Some(value) = wanted.get(reference) else {
            continue;
        };
        let style = attributes.get("s").map(String::as_str);
        // A Start event covers only the opening tag; consume the children up to
        // the matching End event so the whole element is replaced. Nested
        // elements such as <v> or <is> also produce End events, so track depth.
        let mut cell_end = end;
        if !self_closing {
            let mut depth = 1usize;
            loop {
                let inner_start = reader.buffer_position() as usize;
                let inner = reader
                    .read_event()
                    .map_err(|error| format!("invalid_xlsx: worksheet: {error}"))?;
                let inner_end = reader.buffer_position() as usize;
                match inner {
                    Event::Start(_) => depth += 1,
                    Event::End(_) => {
                        depth -= 1;
                        if depth == 0 {
                            cell_end = inner_end;
                            break;
                        }
                    }
                    Event::Eof => {
                        return Err(format!(
                            "invalid_xlsx: unterminated cell {reference} at byte {inner_start}"
                        ))
                    }
                    _ => {}
                }
            }
        }
        found.insert(reference.clone());
        edits.push((start, cell_end, cell_xml(reference, style, value)));
    }

    let missing: Vec<&String> = wanted
        .keys()
        .filter(|reference| !found.contains(*reference))
        .collect();
    if !missing.is_empty() {
        let mut names: Vec<&str> = missing.iter().map(|reference| reference.as_str()).collect();
        names.sort_unstable();
        return Err(format!(
            "invalid_reference: cells not present in the sheet: {}",
            names.join(", ")
        ));
    }

    // Splice from the end so earlier byte offsets stay valid.
    edits.sort_by_key(|(start, _, _)| *start);
    let mut output = xml.to_string();
    for (start, end, replacement) in edits.iter().rev() {
        output.replace_range(*start..*end, replacement);
    }
    Ok((output, edits.len()))
}

/// One-based column index to Excel letters (`1` -> `A`).
pub fn column_name(mut column: usize) -> String {
    let mut name = Vec::new();
    while column > 0 {
        column -= 1;
        name.push((b'A' + (column % 26) as u8) as char);
        column /= 26;
    }
    name.iter().rev().collect()
}

/// Writes a copy of `source` to `output`, patching the given worksheet parts.
///
/// `patches` maps a worksheet part path to the cells to rewrite. Every other
/// part is copied with its original compression and bytes. Returns
/// `(patched_cells, preserved_parts)`.
pub fn write_preserving(
    source: &Path,
    output: &mut std::fs::File,
    patches: &HashMap<String, HashMap<(usize, usize), CellValue>>,
) -> Result<(usize, usize), String> {
    let file = std::fs::File::open(source).map_err(|error| format!("io_error: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("invalid_xlsx: {error}"))?;
    let mut writer = zip::ZipWriter::new(output);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut patched_cells = 0usize;
    let mut preserved_parts = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("invalid_xlsx: {error}"))?;
        if !entry.is_file() {
            continue;
        }
        let name = entry
            .enclosed_name()
            .ok_or_else(|| "unsafe_package_path: entry escapes package root".to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        match patches.get(&name) {
            Some(changes) if !changes.is_empty() => {
                let mut bytes = Vec::with_capacity(entry.size() as usize);
                std::io::Read::read_to_end(&mut entry, &mut bytes)
                    .map_err(|error| format!("invalid_xlsx: {name}: {error}"))?;
                let xml = String::from_utf8(bytes)
                    .map_err(|error| format!("invalid_xlsx: {name} is not UTF-8: {error}"))?;
                let (patched, count) = patch_sheet_cells(&xml, changes)?;
                writer
                    .start_file(&name, options)
                    .map_err(|error| format!("excel_write_error: {error}"))?;
                std::io::Write::write_all(&mut writer, patched.as_bytes())
                    .map_err(|error| format!("excel_write_error: {error}"))?;
                patched_cells += count;
            }
            _ => {
                writer
                    .raw_copy_file(entry)
                    .map_err(|error| format!("excel_write_error: {error}"))?;
                preserved_parts += 1;
            }
        }
    }
    writer
        .finish()
        .map_err(|error| format!("excel_write_error: {error}"))?;
    Ok((patched_cells, preserved_parts))
}

/// BLAKE3 fingerprint of a file, used to detect external modification.
pub fn fingerprint(path: &Path) -> Result<String, String> {
    use std::io::Read;

    let mut file = std::fs::File::open(path).map_err(|error| format!("io_error: {error}"))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("io_error: {error}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(entries: &[((usize, usize), CellValue)]) -> HashMap<(usize, usize), CellValue> {
        entries.iter().cloned().collect()
    }

    #[test]
    fn classifies_package_parts() {
        assert_eq!(
            classify_part("xl/worksheets/sheet1.xml"),
            PartKind::Worksheet
        );
        assert_eq!(classify_part("xl/workbook.xml"), PartKind::Workbook);
        assert_eq!(
            classify_part("xl/_rels/workbook.xml.rels"),
            PartKind::Relationships
        );
        assert_eq!(classify_part("xl/styles.xml"), PartKind::Styles);
        assert_eq!(
            classify_part("xl/sharedStrings.xml"),
            PartKind::SharedStrings
        );
        assert_eq!(classify_part("xl/charts/chart1.xml"), PartKind::Chart);
        assert_eq!(classify_part("xl/media/image1.png"), PartKind::Image);
        assert_eq!(
            classify_part("xl/pivotTables/pivotTable1.xml"),
            PartKind::PivotTable
        );
        assert_eq!(
            classify_part("xl/pivotCache/pivotCacheDefinition1.xml"),
            PartKind::PivotCache
        );
        assert_eq!(classify_part("xl/tables/table1.xml"), PartKind::Table);
        assert_eq!(classify_part("xl/drawings/drawing1.xml"), PartKind::Drawing);
        assert_eq!(classify_part("xl/vbaProject.bin"), PartKind::Vba);
        assert_eq!(classify_part("xl/comments1.xml"), PartKind::Comment);
        assert_eq!(classify_part("xl/theme/theme1.xml"), PartKind::Theme);
        assert_eq!(classify_part("[Content_Types].xml"), PartKind::ContentTypes);
        assert_eq!(classify_part("docProps/core.xml"), PartKind::DocProps);
        assert_eq!(classify_part("xl/unknown.bin"), PartKind::Other);
    }

    #[test]
    fn patches_numbers_text_and_bools_keeping_style() {
        let xml = concat!(
            "<worksheet><sheetData>",
            "<row r=\"1\"><c r=\"A1\" s=\"3\"><v>1</v></c><c r=\"B1\" t=\"s\"><v>0</v></c></row>",
            "<row r=\"2\"><c r=\"A2\" t=\"b\"><v>0</v></c><c r=\"B2\"/></row>",
            "</sheetData></worksheet>"
        );
        let (output, patched) = patch_sheet_cells(
            xml,
            &changes(&[
                ((1, 1), CellValue::Number(42.0)),
                ((1, 2), CellValue::Text("a & b < c".into())),
                ((2, 1), CellValue::Bool(true)),
                ((2, 2), CellValue::Number(2.5)),
            ]),
        )
        .unwrap();
        assert_eq!(patched, 4);
        // The style attribute survives the rewrite.
        assert!(
            output.contains("<c r=\"A1\" s=\"3\"><v>42</v></c>"),
            "{output}"
        );
        // Text is written inline so sharedStrings.xml need not change.
        assert!(
            output.contains(
                "t=\"inlineStr\"><is><t xml:space=\"preserve\">a &amp; b &lt; c</t></is>"
            ),
            "{output}"
        );
        assert!(
            output.contains("<c r=\"A2\" t=\"b\"><v>1</v></c>"),
            "{output}"
        );
        assert!(output.contains("<c r=\"B2\"><v>2.5</v></c>"), "{output}");
        // Nothing outside the cells changes.
        assert!(
            output.starts_with("<worksheet><sheetData><row r=\"1\">"),
            "{output}"
        );
        assert!(output.ends_with("</sheetData></worksheet>"), "{output}");
    }

    #[test]
    fn rejects_cells_that_do_not_exist() {
        let xml = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData></worksheet>";
        let error =
            patch_sheet_cells(xml, &changes(&[((5, 5), CellValue::Number(1.0))])).unwrap_err();
        assert!(error.starts_with("invalid_reference:"), "{error}");
        assert!(error.contains("E5"), "{error}");
    }

    #[test]
    fn leaves_xml_untouched_when_nothing_changed() {
        let xml = "<worksheet><sheetData/></worksheet>";
        let (output, patched) = patch_sheet_cells(xml, &HashMap::new()).unwrap();
        assert_eq!(output, xml);
        assert_eq!(patched, 0);
    }

    #[test]
    fn maps_sheet_names_to_parts_in_a_real_workbook() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let first = workbook.add_worksheet();
        first.set_name("Data").unwrap();
        first.write_string(0, 0, "id").unwrap();
        let second = workbook.add_worksheet();
        second.set_name("Summary").unwrap();
        second.write_number(0, 0, 1).unwrap();
        workbook.save(&path).unwrap();

        let parts = read_parts(&path).unwrap();
        let map = sheet_part_map(&path).unwrap();
        assert_eq!(
            map.get("Data").map(String::as_str),
            Some("xl/worksheets/sheet1.xml")
        );
        assert_eq!(
            map.get("Summary").map(String::as_str),
            Some("xl/worksheets/sheet2.xml")
        );
        // The package carries the parts we classify.
        assert!(parts
            .iter()
            .any(|(info, _)| info.kind == PartKind::Worksheet));
        assert!(parts
            .iter()
            .any(|(info, _)| info.kind == PartKind::Workbook));
    }

    #[test]
    fn fingerprints_change_with_file_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.bin");
        std::fs::write(&path, b"one").unwrap();
        let first = fingerprint(&path).unwrap();
        std::fs::write(&path, b"two").unwrap();
        let second = fingerprint(&path).unwrap();
        assert_ne!(first, second);
    }
}
