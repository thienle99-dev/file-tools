use std::collections::BTreeMap;
use std::collections::HashSet;
use std::path::PathBuf;

use polars::prelude::DataFrame;
use serde_json::Value;

pub(super) const MAX_WORKBOOK_SHEETS: usize = 255;

#[derive(Debug, Clone)]
pub struct WorkbookSheet {
    pub name: String,
    pub frame: DataFrame,
    pub visibility: SheetVisibility,
    pub protection: SheetProtectionState,
    pub cell_metadata: BTreeMap<(usize, usize), CellMetadata>,
    pub merged_ranges: Vec<CellRange>,
    pub row_heights: BTreeMap<usize, f64>,
    pub column_widths: BTreeMap<usize, f64>,
    pub hidden_rows: HashSet<usize>,
    pub hidden_columns: HashSet<usize>,
    pub conditional_formats: Vec<ConditionalFormatRule>,
    pub freeze_panes: Option<FreezePanes>,
    pub page_layout: Option<PageLayout>,
    pub print_area: Option<CellRange>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CellMetadata {
    pub formula: Option<String>,
    pub format: Option<CellFormat>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CellFormat {
    pub bold: bool,
    pub italic: bool,
    pub number_format: Option<String>,
    pub background_color: Option<String>,
    pub font_color: Option<String>,
    pub font_name: Option<String>,
    pub font_size: Option<f64>,
    pub border: Option<String>,
    pub border_color: Option<String>,
    pub alignment: Option<String>,
    pub wrap_text: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CellFormatPatch {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub font_name: Option<String>,
    pub font_size: Option<f64>,
    pub font_color: Option<String>,
    pub background_color: Option<String>,
    pub border: Option<String>,
    pub border_color: Option<String>,
    pub alignment: Option<String>,
    pub wrap_text: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConditionalFormatRule {
    pub range: CellRange,
    pub operator: String,
    pub value: f64,
    pub second_value: Option<f64>,
    pub format: CellFormat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreezePanes {
    pub rows: usize,
    pub columns: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageLayout {
    pub paper_size: u8,
    pub orientation: String,
    pub margins: [f64; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRange {
    pub start_row: usize,
    pub start_column: usize,
    pub end_row: usize,
    pub end_column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetVisibility {
    Visible,
    Hidden,
    VeryHidden,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetProtection {
    pub(super) password: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SheetProtectionState {
    /// The source reader doesn't expose protection metadata for imported sheets.
    Unknown,
    Unprotected,
    Protected(SheetProtection),
}

#[derive(Debug, Clone)]
pub struct WorkbookSnapshot {
    pub workbook_id: String,
    pub file_path: Option<PathBuf>,
    pub sheets: Vec<WorkbookSheet>,
}

impl SheetVisibility {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "visible" => Ok(Self::Visible),
            "hidden" => Ok(Self::Hidden),
            "very_hidden" | "very hidden" | "veryhidden" => Ok(Self::VeryHidden),
            _ => Err(format!(
                "invalid_visibility: expected visible, hidden, or very_hidden; got {value}"
            )),
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Hidden => "hidden",
            Self::VeryHidden => "very_hidden",
        }
    }
}

pub(super) fn find_sheet<'a>(
    sheets: &'a [WorkbookSheet],
    name: &str,
) -> Result<(usize, &'a WorkbookSheet), String> {
    sheets
        .iter()
        .enumerate()
        .find(|(_, sheet)| sheet.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("sheet_not_found: {name}"))
}

pub(super) fn find_sheet_mut<'a>(
    sheets: &'a mut [WorkbookSheet],
    name: &str,
) -> Result<(usize, &'a mut WorkbookSheet), String> {
    sheets
        .iter_mut()
        .enumerate()
        .find(|(_, sheet)| sheet.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("sheet_not_found: {name}"))
}

pub(super) fn used_range(frame: &DataFrame) -> Option<String> {
    if frame.width() == 0 {
        return None;
    }
    Some(format!(
        "A1:{}{}",
        excel_column_name(frame.width()),
        frame.height() + 1
    ))
}

pub(super) fn sheet_protection_json(protection: &SheetProtectionState) -> Value {
    match protection {
        SheetProtectionState::Unknown => Value::Null,
        SheetProtectionState::Unprotected => Value::Bool(false),
        SheetProtectionState::Protected(_) => Value::Bool(true),
    }
}

pub(super) fn sheet_protection_state(protection: &SheetProtectionState) -> &'static str {
    match protection {
        SheetProtectionState::Unknown => "unknown",
        SheetProtectionState::Unprotected => "unprotected",
        SheetProtectionState::Protected(_) => "protected",
    }
}

pub(super) fn excel_column_name(mut column: usize) -> String {
    let mut name = Vec::new();
    while column > 0 {
        column -= 1;
        name.push((b'A' + (column % 26) as u8) as char);
        column /= 26;
    }
    name.iter().rev().collect()
}

pub(super) fn validate_sheet_names(names: &[String]) -> Result<(), String> {
    if names.is_empty() || names.len() > MAX_WORKBOOK_SHEETS {
        return Err("invalid_sheet_count: provide between 1 and 255 sheet names".into());
    }
    let mut unique = HashSet::new();
    for name in names {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.len() > 31
            || trimmed.starts_with('\'')
            || trimmed.ends_with('\'')
            || name
                .chars()
                .any(|ch| matches!(ch, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
        {
            return Err(format!("invalid_sheet_name: {name}"));
        }
        if !unique.insert(name.to_lowercase()) {
            return Err(format!("duplicate_sheet_name: {name}"));
        }
    }
    Ok(())
}

pub(super) fn select_sheets(
    sheets: &[WorkbookSheet],
    sheet_name: Option<&str>,
) -> Result<Vec<WorkbookSheet>, String> {
    match sheet_name {
        Some(name) => sheets
            .iter()
            .find(|sheet| sheet.name == name)
            .cloned()
            .map(|sheet| vec![sheet])
            .ok_or_else(|| format!("sheet_not_found: {name}")),
        None => Ok(sheets.to_vec()),
    }
}
