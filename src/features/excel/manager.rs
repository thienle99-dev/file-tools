use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use calamine::{open_workbook_auto, Reader, SheetVisible};
use polars::prelude::DataFrame;
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};
use crate::shared::polars_json::any_to_json;

use super::io::{range_to_frame, write_xlsx};
use super::ooxml::{self, CellValue, PartInfo, PartKind};
use super::types::{
    find_sheet, find_sheet_mut, select_sheets, sheet_protection_json, sheet_protection_state,
    used_range, validate_sheet_names, CellFormat, CellMetadata, CellRange, SheetProtection,
    SheetProtectionState, SheetVisibility, WorkbookSheet, WorkbookSnapshot, MAX_WORKBOOK_SHEETS,
};

/// Snapshot of the source XLSX package, captured at load time so a
/// format-preserving save can rewrite only the changed cells.
#[derive(Debug)]
pub(super) struct SourceWorkbook {
    /// BLAKE3 of the source file when it was loaded.
    pub(super) fingerprint: String,
    /// Every part of the package, with its kind and size.
    pub(super) parts: Vec<PartInfo>,
    /// Worksheet name -> part path (`xl/worksheets/sheetN.xml`).
    pub(super) sheet_parts: HashMap<String, String>,
    /// The sheets exactly as loaded, used to find what changed.
    pub(super) baseline: Vec<WorkbookSheet>,
}

#[derive(Debug)]
pub(super) struct WorkbookRecord {
    pub(super) workbook_id: String,
    pub(super) file_path: Option<PathBuf>,
    pub(super) sheets: Vec<WorkbookSheet>,
    pub(super) source: Option<SourceWorkbook>,
}

/// Largest number of cell changes listed by `preview_excel_changes`.
const MAX_PREVIEW_CELLS: usize = 1000;

/// One cell whose value changed since the workbook was loaded.
#[derive(Debug, Clone)]
pub(super) struct CellChange {
    pub(super) sheet: String,
    pub(super) row: usize,
    pub(super) column: usize,
    pub(super) old: Value,
    pub(super) new: Value,
    pub(super) value: CellValue,
}

#[derive(Debug, Default)]
pub(super) struct Changes {
    pub(super) cells: Vec<CellChange>,
    pub(super) unsupported: Vec<String>,
}

/// Features that a format-preserving save keeps but cannot edit.
fn unsupported_features(source: &SourceWorkbook) -> Vec<String> {
    let mut unsupported = Vec::new();
    for part in &source.parts {
        let label = match part.kind {
            PartKind::PivotTable | PartKind::PivotCache => Some("pivot_table"),
            PartKind::Table => Some("table"),
            PartKind::Chart => Some("chart"),
            PartKind::Image => Some("image"),
            PartKind::Vba => Some("vba"),
            PartKind::Comment => Some("comment"),
            _ => None,
        };
        if let Some(label) = label {
            let entry = format!("{label}: {}", part.name);
            if !unsupported.contains(&entry) {
                unsupported.push(entry);
            }
        }
    }
    unsupported
}

/// Converts a frame cell value into the value written back into the sheet.
fn json_to_cell_value(value: &Value) -> CellValue {
    match value {
        Value::Number(number) => CellValue::Number(number.as_f64().unwrap_or_default()),
        Value::String(text) => CellValue::Text(text.clone()),
        Value::Bool(flag) => CellValue::Bool(*flag),
        _ => CellValue::Blank,
    }
}

/// Compares the loaded baseline with the current sheets.
///
/// Cell value changes are supported; anything the cell patcher cannot rewrite
/// (structure, formats, new formulas, new sheets) is reported as unsupported.
pub(super) fn diff_changes(record: &WorkbookRecord) -> Result<Changes, String> {
    let source = record.source.as_ref().ok_or_else(|| {
        "not_preservable: this workbook has no XLSX source; use save_excel".to_string()
    })?;
    let mut changes = Changes::default();
    let baseline = &source.baseline;
    if baseline.len() != record.sheets.len() {
        changes.unsupported.push(format!(
            "sheet_count_changed: {} -> {}",
            baseline.len(),
            record.sheets.len()
        ));
        return Ok(changes);
    }
    for (old, new) in baseline.iter().zip(record.sheets.iter()) {
        let sheet = &new.name;
        if old.name != new.name {
            changes
                .unsupported
                .push(format!("sheet_renamed: {} -> {}", old.name, new.name));
            continue;
        }
        if old.visibility != new.visibility {
            changes
                .unsupported
                .push(format!("visibility_changed: {sheet}"));
        }
        if old.protection != new.protection {
            changes
                .unsupported
                .push(format!("protection_changed: {sheet}"));
        }
        if old.merged_ranges != new.merged_ranges {
            changes
                .unsupported
                .push(format!("merged_ranges_changed: {sheet}"));
        }
        if old.row_heights != new.row_heights
            || old.column_widths != new.column_widths
            || old.hidden_rows != new.hidden_rows
            || old.hidden_columns != new.hidden_columns
        {
            changes.unsupported.push(format!("layout_changed: {sheet}"));
        }
        if old.conditional_formats != new.conditional_formats
            || old.freeze_panes != new.freeze_panes
            || old.page_layout != new.page_layout
            || old.print_area != new.print_area
        {
            changes
                .unsupported
                .push(format!("view_settings_changed: {sheet}"));
        }
        // Formats are carried by the style attribute, which the patcher keeps.
        if old.cell_metadata != new.cell_metadata {
            for (key, new_meta) in &new.cell_metadata {
                let old_meta = old.cell_metadata.get(key);
                let old_format = old_meta.and_then(|meta| meta.format.as_ref());
                if new_meta.format.as_ref() != old_format {
                    changes.unsupported.push(format!(
                        "format_change: {sheet}!{}{}",
                        ooxml::column_name(key.1),
                        key.0
                    ));
                }
                let old_formula = old_meta.and_then(|meta| meta.formula.as_ref());
                if new_meta.formula.is_some() && new_meta.formula.as_ref() != old_formula {
                    changes.unsupported.push(format!(
                        "formula_change: {sheet}!{}{}",
                        ooxml::column_name(key.1),
                        key.0
                    ));
                }
            }
        }
        // Cell values: compare column by column so unchanged columns are skipped.
        if old.frame.width() != new.frame.width() || old.frame.height() != new.frame.height() {
            changes
                .unsupported
                .push(format!("dimensions_changed: {sheet}"));
            continue;
        }
        if old.frame.get_column_names() != new.frame.get_column_names() {
            changes
                .unsupported
                .push(format!("columns_changed: {sheet}"));
            continue;
        }
        for (index, (old_column, new_column)) in old
            .frame
            .columns()
            .iter()
            .zip(new.frame.columns().iter())
            .enumerate()
        {
            if old_column.equals(new_column) {
                continue;
            }
            for row in 0..new.frame.height() {
                let old_value = old_column.get(row).map(any_to_json).ok();
                let new_value = new_column.get(row).map(any_to_json).ok();
                if old_value == new_value {
                    continue;
                }
                let old_json = old_value.unwrap_or(Value::Null);
                let new_json = new_value.unwrap_or(Value::Null);
                changes.cells.push(CellChange {
                    sheet: sheet.clone(),
                    row: row + 2,
                    column: index + 1,
                    value: json_to_cell_value(&new_json),
                    old: old_json,
                    new: new_json,
                });
            }
        }
    }
    Ok(changes)
}

#[derive(Debug)]
pub struct WorkbookManager {
    sessions: RwLock<HashMap<String, Arc<RwLock<WorkbookRecord>>>>,
    max_sessions: usize,
    coordinator: Arc<WriteCoordinator>,
}

impl WorkbookManager {
    pub fn new(max_sessions: usize, coordinator: Arc<WriteCoordinator>) -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            max_sessions: max_sessions.max(1),
            coordinator,
        }
    }

    pub async fn create(&self, sheet_names: Vec<String>) -> Result<WorkbookSnapshot, String> {
        let names = if sheet_names.is_empty() {
            vec!["Sheet1".to_string()]
        } else {
            sheet_names
        };
        validate_sheet_names(&names)?;
        let sheets = names
            .into_iter()
            .map(|name| WorkbookSheet {
                name,
                frame: DataFrame::empty(),
                visibility: SheetVisibility::Visible,
                protection: SheetProtectionState::Unprotected,
                cell_metadata: Default::default(),
                merged_ranges: Vec::new(),
                row_heights: Default::default(),
                column_widths: Default::default(),
                hidden_rows: Default::default(),
                hidden_columns: Default::default(),
                conditional_formats: Vec::new(),
                freeze_panes: None,
                page_layout: None,
                print_area: None,
            })
            .collect();
        self.insert(None, sheets).await
    }

    pub async fn load(&self, path: &Path, max_bytes: u64) -> Result<WorkbookSnapshot, String> {
        let metadata = std::fs::metadata(path).map_err(|error| format!("io_error: {error}"))?;
        if !metadata.is_file() {
            return Err("not_a_file: expected an Excel workbook".into());
        }
        if metadata.len() > max_bytes {
            return Err(format!("file_too_large: exceeds {max_bytes} bytes"));
        }
        let mut workbook =
            open_workbook_auto(path).map_err(|error| format!("excel_read_error: {error}"))?;
        let metadata = workbook.sheets_metadata().to_vec();
        let names = workbook.sheet_names();
        if names.is_empty() {
            return Err("empty_workbook: workbook has no worksheets".into());
        }
        if names.len() > MAX_WORKBOOK_SHEETS {
            return Err("too_many_sheets: Excel supports up to 255 worksheets".into());
        }

        // `DataFrame` uses the first Excel row as column names. Metadata keeps
        // absolute, one-based Excel coordinates so the cell tools can address
        // formulas and styles with the same A1 coordinates as the source file.
        let mut merged_by_sheet = HashMap::<String, Vec<CellRange>>::new();
        let is_xlsx = path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("xlsx") || ext.eq_ignore_ascii_case("xlsm")
        });
        if is_xlsx {
            let mut xlsx: calamine::Xlsx<_> = calamine::open_workbook(path)
                .map_err(|error| format!("excel_read_error: {error}"))?;
            for sheet_name in &names {
                let ranges = xlsx
                    .merge_cells_by_sheet_name(sheet_name)
                    .map_err(|error| {
                        format!("excel_read_error: merged ranges for {sheet_name}: {error}")
                    })?;
                merged_by_sheet.insert(
                    sheet_name.clone(),
                    ranges
                        .into_iter()
                        .map(|range| CellRange {
                            start_row: range.start.0 as usize + 1,
                            start_column: range.start.1 as usize + 1,
                            end_row: range.end.0 as usize + 1,
                            end_column: range.end.1 as usize + 1,
                        })
                        .collect(),
                );
            }
        }
        // Capture the package once so a format-preserving save can patch it.
        let source = if is_xlsx {
            let parts = ooxml::read_parts_meta(path)?;
            let sheet_parts = ooxml::sheet_part_map(path)?;
            let fingerprint = ooxml::fingerprint(path)?;
            Some((parts, sheet_parts, fingerprint))
        } else {
            None
        };

        let mut sheets = Vec::with_capacity(names.len());
        for name in names {
            let range = workbook
                .worksheet_range(&name)
                .map_err(|error| format!("excel_read_error: sheet {name}: {error}"))?;
            let formulas = workbook
                .worksheet_formula(&name)
                .map_err(|error| format!("excel_read_error: formulas for {name}: {error}"))?;
            let formula_start = formulas.start().unwrap_or((0, 0));
            let mut cell_metadata = std::collections::BTreeMap::new();
            for (row, column, formula) in formulas.used_cells() {
                if !formula.is_empty() {
                    let formula = if formula.starts_with('=') {
                        formula.clone()
                    } else {
                        format!("={formula}")
                    };
                    cell_metadata.insert(
                        (
                            formula_start.0 as usize + row + 1,
                            formula_start.1 as usize + column + 1,
                        ),
                        CellMetadata {
                            formula: Some(formula),
                            format: None,
                        },
                    );
                }
            }

            let styles = workbook
                .worksheet_style(&name)
                .map_err(|error| format!("excel_read_error: styles for {name}: {error}"))?;
            for (row, column, style) in styles.cells() {
                if style.is_empty() {
                    continue;
                }
                let format = CellFormat {
                    bold: style.font.as_ref().is_some_and(|font| font.is_bold()),
                    italic: style.font.as_ref().is_some_and(|font| font.is_italic()),
                    number_format: style
                        .number_format
                        .as_ref()
                        .map(|number_format| number_format.format_code.clone()),
                    background_color: style
                        .fill
                        .as_ref()
                        .and_then(|fill| fill.get_color())
                        .map(|color| color.to_string()),
                    font_color: style
                        .font
                        .as_ref()
                        .and_then(|font| font.color)
                        .map(|color| color.to_string()),
                    font_name: style.font.as_ref().and_then(|font| font.name.clone()),
                    font_size: style.font.as_ref().and_then(|font| font.size),
                    border: style.borders.as_ref().and_then(|borders| {
                        [&borders.top, &borders.bottom, &borders.left, &borders.right]
                            .into_iter()
                            .find(|border| border.is_visible())
                            .map(|border| format!("{:?}", border.style).to_ascii_lowercase())
                    }),
                    border_color: style.borders.as_ref().and_then(|borders| {
                        [&borders.top, &borders.bottom, &borders.left, &borders.right]
                            .into_iter()
                            .find(|border| border.is_visible())
                            .and_then(|border| border.color)
                            .map(|color| color.to_string())
                    }),
                    alignment: style.alignment.as_ref().map(|alignment| {
                        match alignment.horizontal {
                            calamine::HorizontalAlignment::Left => "left",
                            calamine::HorizontalAlignment::Center => "center",
                            calamine::HorizontalAlignment::Right => "right",
                            _ => match alignment.vertical {
                                calamine::VerticalAlignment::Top => "top",
                                calamine::VerticalAlignment::Center => "vertical_center",
                                _ => "general",
                            },
                        }
                        .to_string()
                    }),
                    wrap_text: style
                        .alignment
                        .as_ref()
                        .is_some_and(|alignment| alignment.wrap_text),
                };
                cell_metadata
                    .entry((row as usize + 1, column as usize + 1))
                    .or_insert_with(CellMetadata::default)
                    .format = Some(format);
            }

            let merged_ranges = merged_by_sheet.remove(&name).unwrap_or_default();
            sheets.push(WorkbookSheet {
                visibility: match metadata
                    .iter()
                    .find(|sheet| sheet.name == name)
                    .map(|sheet| sheet.visible)
                    .unwrap_or(SheetVisible::Visible)
                {
                    SheetVisible::Visible => SheetVisibility::Visible,
                    SheetVisible::Hidden => SheetVisibility::Hidden,
                    SheetVisible::VeryHidden => SheetVisibility::VeryHidden,
                },
                name,
                frame: range_to_frame(&range)?,
                protection: SheetProtectionState::Unknown,
                cell_metadata,
                merged_ranges,
                row_heights: Default::default(),
                column_widths: Default::default(),
                hidden_rows: Default::default(),
                hidden_columns: Default::default(),
                conditional_formats: Vec::new(),
                freeze_panes: None,
                page_layout: None,
                print_area: None,
            });
        }
        let source = source.map(|(parts, sheet_parts, fingerprint)| SourceWorkbook {
            fingerprint,
            parts,
            sheet_parts,
            baseline: sheets.clone(),
        });
        self.insert_with_source(Some(path.to_path_buf()), sheets, source)
            .await
    }

    async fn insert(
        &self,
        file_path: Option<PathBuf>,
        sheets: Vec<WorkbookSheet>,
    ) -> Result<WorkbookSnapshot, String> {
        self.insert_with_source(file_path, sheets, None).await
    }

    async fn insert_with_source(
        &self,
        file_path: Option<PathBuf>,
        sheets: Vec<WorkbookSheet>,
        source: Option<SourceWorkbook>,
    ) -> Result<WorkbookSnapshot, String> {
        let mut sessions = self.sessions.write().await;
        if sessions.len() >= self.max_sessions {
            return Err(format!(
                "workbook_session_limit: maximum {}",
                self.max_sessions
            ));
        }
        let workbook_id = uuid::Uuid::new_v4().to_string();
        let record = WorkbookRecord {
            workbook_id: workbook_id.clone(),
            file_path: file_path.clone(),
            sheets,
            source,
        };
        if let Some(path) = file_path.as_deref() {
            let owner = OwnerId(format!("excel:{workbook_id}"));
            self.coordinator
                .acquire(path, &owner)
                .map_err(|error| format!("file_conflict: {error}"))?;
            if let Err(error) = self.coordinator.remember(path) {
                self.coordinator.release(path, &owner);
                return Err(format!("excel_read_error: {error}"));
            }
        }
        let snapshot = snapshot(&record);
        sessions.insert(workbook_id, Arc::new(RwLock::new(record)));
        Ok(snapshot)
    }

    pub async fn get(&self, workbook_id: &str) -> Result<WorkbookSnapshot, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        Ok(snapshot(&record))
    }

    pub(super) async fn handle(
        &self,
        workbook_id: &str,
    ) -> Result<Arc<RwLock<WorkbookRecord>>, String> {
        self.sessions
            .read()
            .await
            .get(workbook_id)
            .cloned()
            .ok_or_else(|| format!("invalid_workbook: {workbook_id}"))
    }

    pub async fn close(&self, workbook_id: &str) -> bool {
        let record = self.sessions.write().await.remove(workbook_id);
        if let Some(record) = record {
            if let Some(path) = &record.read().await.file_path {
                self.coordinator
                    .release(path, &OwnerId(format!("excel:{workbook_id}")));
            }
            true
        } else {
            false
        }
    }

    pub async fn clone_workbook(&self, workbook_id: &str) -> Result<WorkbookSnapshot, String> {
        let source = self.get(workbook_id).await?;
        self.insert(None, source.sheets).await
    }

    pub async fn save(
        &self,
        workbook_id: &str,
        file_path: Option<&Path>,
        overwrite: bool,
    ) -> Result<(PathBuf, u64), String> {
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        let path = file_path
            .map(Path::to_path_buf)
            .or_else(|| record.file_path.clone())
            .ok_or_else(|| "missing_file_path: provide a path for a new workbook".to_string())?;
        if path
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("xlsx"))
        {
            return Err("unsupported_format: workbooks can be saved as .xlsx".into());
        }
        let same_as_source = record
            .file_path
            .as_deref()
            .is_some_and(|source| same_path(source, &path));
        if path.exists() && !same_as_source && !overwrite {
            return Err("destination_exists: overwrite must be enabled".into());
        }
        let owner = OwnerId(format!("excel:{}", record.workbook_id));
        let old_path = record.file_path.clone();
        if !same_as_source {
            self.coordinator
                .acquire(&path, &owner)
                .map_err(|error| format!("file_conflict: {error}"))?;
            if let Err(error) = self.coordinator.remember(&path) {
                self.coordinator.release(&path, &owner);
                return Err(format!("excel_write_error: {error}"));
            }
        }
        if let Err(error) = write_xlsx(&self.coordinator, &path, &record.sheets, &owner, false) {
            if !same_as_source {
                self.coordinator.release(&path, &owner);
            }
            return Err(error);
        }
        if let Some(old) = old_path.filter(|old| !same_path(old, &path)) {
            self.coordinator.release(&old, &owner);
        }
        let bytes = std::fs::metadata(&path)
            .map_err(|error| format!("io_error: {error}"))?
            .len();
        record.file_path = Some(path.clone());
        Ok((path, bytes))
    }

    pub async fn export(
        &self,
        workbook_id: &str,
        file_path: &Path,
        sheet_name: Option<&str>,
        overwrite: bool,
    ) -> Result<u64, String> {
        if file_path
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("xlsx"))
        {
            return Err("unsupported_format: export target must be .xlsx".into());
        }
        if file_path.exists() && !overwrite {
            return Err("destination_exists: overwrite must be enabled".into());
        }
        let snapshot = self.get(workbook_id).await?;
        let sheets = select_sheets(&snapshot.sheets, sheet_name)?;
        let owner = OwnerId(format!("excel-export:{}", uuid::Uuid::new_v4()));
        write_xlsx(&self.coordinator, file_path, &sheets, &owner, true)?;
        std::fs::metadata(file_path)
            .map(|metadata| metadata.len())
            .map_err(|error| format!("io_error: {error}"))
    }

    /// Reads an A1 range of a sheet into a DataFrame for a CSV session.
    pub async fn range_to_frame(
        &self,
        workbook_id: &str,
        sheet_name: &str,
        range: &str,
        header: bool,
    ) -> Result<(DataFrame, Vec<String>), String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        let (_, sheet) = find_sheet(&record.sheets, sheet_name)?;
        super::bridge::range_to_dataframe(sheet, range, header)
    }

    /// Reads a whole sheet into a DataFrame (header = first sheet row).
    pub async fn sheet_to_frame(
        &self,
        workbook_id: &str,
        sheet_name: &str,
    ) -> Result<DataFrame, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        let (_, sheet) = find_sheet(&record.sheets, sheet_name)?;
        let range = used_range(&sheet.frame)
            .ok_or_else(|| format!("empty_sheet: {sheet_name} has no cells"))?;
        super::bridge::range_to_dataframe(sheet, &range, true).map(|(frame, _)| frame)
    }

    /// Writes a DataFrame into a sheet starting at `start_cell`; does not save.
    pub async fn write_frame(
        &self,
        workbook_id: &str,
        sheet_name: &str,
        start_cell: &str,
        frame: &DataFrame,
        include_header: bool,
    ) -> Result<(usize, String), String> {
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        let (_, sheet) = find_sheet_mut(&mut record.sheets, sheet_name)?;
        super::bridge::write_frame_to_sheet(sheet, start_cell, frame, include_header)
    }

    /// Lists the parts of the source package and the features they carry.
    pub async fn inspect_features(&self, workbook_id: &str) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        let source = record.source.as_ref().ok_or_else(|| {
            "not_preservable: this workbook has no XLSX source file to inspect".to_string()
        })?;
        let mut counts: HashMap<&'static str, usize> = HashMap::new();
        for part in &source.parts {
            *counts.entry(part.kind.as_str()).or_default() += 1;
        }
        let parts = source
            .parts
            .iter()
            .map(|part| {
                json!({
                    "name": part.name,
                    "kind": part.kind.as_str(),
                    "bytes": part.bytes,
                })
            })
            .collect::<Vec<_>>();
        let count = |kind: &str| counts.get(kind).copied().unwrap_or(0);
        Ok(json!({
            "file_path": record.file_path,
            "parts": parts,
            "summary": {
                "worksheets": count("worksheet"),
                "charts": count("chart"),
                "images": count("image"),
                "pivot_tables": count("pivot_table"),
                "pivot_caches": count("pivot_cache"),
                "tables": count("table"),
                "drawings": count("drawing"),
                "vba": count("vba"),
                "comments": count("comment"),
            },
            "unsupported": unsupported_features(source),
        }))
    }

    /// Lists the cell changes a format-preserving save would write.
    pub async fn preview_changes(&self, workbook_id: &str) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        let changes = diff_changes(&record)?;
        let truncated = changes.cells.len() > MAX_PREVIEW_CELLS;
        let cells = changes
            .cells
            .iter()
            .take(MAX_PREVIEW_CELLS)
            .map(|change| {
                json!({
                    "sheet": change.sheet,
                    "cell": format!("{}{}", ooxml::column_name(change.column), change.row),
                    "old": change.old,
                    "new": change.new,
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({
            "supported": changes.unsupported.is_empty(),
            "changes": cells,
            "change_count": changes.cells.len(),
            "truncated": truncated,
            "unsupported": changes.unsupported,
        }))
    }

    /// Reports which package parts a format-preserving save would keep.
    pub async fn check_fidelity(&self, workbook_id: &str) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        let source = record
            .source
            .as_ref()
            .ok_or_else(|| "not_preservable: this workbook has no XLSX source file".to_string())?;
        let changes = diff_changes(&record)?;
        let mut counts: HashMap<&'static str, usize> = HashMap::new();
        for part in &source.parts {
            *counts.entry(part.kind.as_str()).or_default() += 1;
        }
        let mut parts = counts
            .into_iter()
            .map(|(kind, count)| json!({"kind": kind, "count": count, "preserved": true}))
            .collect::<Vec<_>>();
        parts.sort_by(|left, right| {
            left["kind"]
                .as_str()
                .unwrap_or_default()
                .cmp(right["kind"].as_str().unwrap_or_default())
        });
        Ok(json!({
            "preservable": changes.unsupported.is_empty(),
            "parts": parts,
            "patched_cells": changes.cells.len(),
            "blockers": changes.unsupported,
        }))
    }

    /// Saves by patching only the changed cells, keeping every other part.
    pub async fn save_preserving_format(
        &self,
        workbook_id: &str,
        file_path: Option<&Path>,
        overwrite: bool,
    ) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        let (source_path, fingerprint, sheet_parts) = {
            let source = record.source.as_ref().ok_or_else(|| {
                "not_preservable: this workbook has no XLSX source; use save_excel".to_string()
            })?;
            let source_path = record.file_path.clone().ok_or_else(|| {
                "not_preservable: the source workbook path is unknown".to_string()
            })?;
            (
                source_path,
                source.fingerprint.clone(),
                source.sheet_parts.clone(),
            )
        };
        let changes = diff_changes(&record)?;
        if !changes.unsupported.is_empty() {
            return Err(format!(
                "unsupported_change: {}",
                changes.unsupported.join("; ")
            ));
        }
        // Refuse to write over a source that changed on disk since it was loaded.
        if ooxml::fingerprint(&source_path)? != fingerprint {
            return Err(
                "source_conflict: the source workbook changed on disk since it was loaded".into(),
            );
        }
        let target = file_path
            .map(Path::to_path_buf)
            .unwrap_or_else(|| source_path.clone());
        if target
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("xlsx"))
        {
            return Err("unsupported_format: workbooks can be saved as .xlsx".into());
        }
        let same_as_source = same_path(&source_path, &target);
        if target.exists() && !same_as_source && !overwrite {
            return Err("destination_exists: overwrite must be enabled".into());
        }

        // Group the cell changes by worksheet part.
        let mut patches: HashMap<String, HashMap<(usize, usize), CellValue>> = HashMap::new();
        for change in &changes.cells {
            let part = sheet_parts.get(&change.sheet).ok_or_else(|| {
                format!(
                    "invalid_reference: no worksheet part for sheet {}",
                    change.sheet
                )
            })?;
            patches
                .entry(part.clone())
                .or_default()
                .insert((change.row, change.column), change.value.clone());
        }

        let owner = OwnerId(format!("excel:{}", record.workbook_id));
        let old_path = record.file_path.clone();
        if !same_as_source {
            self.coordinator
                .acquire(&target, &owner)
                .map_err(|error| format!("file_conflict: {error}"))?;
            if let Err(error) = self.coordinator.remember(&target) {
                self.coordinator.release(&target, &owner);
                return Err(format!("excel_write_error: {error}"));
            }
        }
        let mut patched_cells = 0usize;
        let mut preserved_parts = 0usize;
        let result = self.coordinator.write(&target, &owner, false, |file| {
            let (patched, preserved) = ooxml::write_preserving(&source_path, file, &patches)
                .map_err(std::io::Error::other)?;
            patched_cells = patched;
            preserved_parts = preserved;
            Ok(())
        });
        if let Err(error) = result {
            if !same_as_source {
                self.coordinator.release(&target, &owner);
            }
            return Err(format!("excel_write_error: {error}"));
        }
        if let Some(old) = old_path.filter(|old| !same_path(old, &target)) {
            self.coordinator.release(&old, &owner);
        }
        let bytes = std::fs::metadata(&target)
            .map_err(|error| format!("io_error: {error}"))?
            .len();
        record.file_path = Some(target.clone());
        // The file on disk now matches the session, so refresh the baseline.
        let sheets = record.sheets.clone();
        if let Some(source) = record.source.as_mut() {
            source.fingerprint = ooxml::fingerprint(&target)?;
            source.baseline = sheets;
        }
        Ok(json!({
            "file_path": target.to_string_lossy(),
            "bytes": bytes,
            "patched_cells": patched_cells,
            "preserved_parts": preserved_parts,
        }))
    }

    pub async fn info(&self, workbook_id: &str) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        let file_path = record.file_path.clone();
        let record_id = record.workbook_id.clone();
        let sheet_count = record.sheets.len();
        let sheets = record
            .sheets
            .iter()
            .map(|sheet| {
                json!({
                    "name": sheet.name,
                    "rows": sheet.frame.height(),
                    "columns": sheet.frame.width(),
                    "used_range": used_range(&sheet.frame),
                    "visibility": sheet.visibility.as_str(),
                    "protected": sheet_protection_json(&sheet.protection),
                    "protection_state": sheet_protection_state(&sheet.protection),
                    "column_names": sheet.frame.get_column_names().iter().map(|name| name.to_string()).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        drop(record);
        let file_bytes = file_path
            .as_deref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|metadata| metadata.len());
        Ok(json!({
            "workbook_id": record_id,
            "file_path": file_path,
            "file_bytes": file_bytes,
            "sheet_count": sheet_count,
            "sheets": sheets,
        }))
    }

    pub async fn list_sheets(&self, workbook_id: &str) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        Ok(json!({
            "workbook_id": workbook_id,
            "sheets": record.sheets.iter().enumerate().map(|(index, sheet)| json!({
                "name": sheet.name,
                "position": index + 1,
                "rows": sheet.frame.height(),
                "columns": sheet.frame.width(),
                "used_range": used_range(&sheet.frame),
                "visibility": sheet.visibility.as_str(),
                "protected": sheet_protection_json(&sheet.protection),
                "protection_state": sheet_protection_state(&sheet.protection),
            })).collect::<Vec<_>>(),
        }))
    }

    pub async fn get_sheet_info(
        &self,
        workbook_id: &str,
        sheet_name: &str,
    ) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let record = handle.read().await;
        let (position, sheet) = find_sheet(&record.sheets, sheet_name)?;
        Ok(json!({
            "workbook_id": record.workbook_id,
            "name": sheet.name,
            "position": position + 1,
            "rows": sheet.frame.height(),
            "columns": sheet.frame.width(),
            "used_range": used_range(&sheet.frame),
            "visibility": sheet.visibility.as_str(),
            "protected": sheet_protection_json(&sheet.protection),
            "protection_state": sheet_protection_state(&sheet.protection),
            "column_names": sheet.frame.get_column_names().iter().map(|name| name.to_string()).collect::<Vec<_>>(),
        }))
    }

    pub async fn create_sheet(
        &self,
        workbook_id: &str,
        sheet_name: String,
    ) -> Result<Value, String> {
        validate_sheet_names(std::slice::from_ref(&sheet_name))?;
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        if record.sheets.len() >= MAX_WORKBOOK_SHEETS {
            return Err("too_many_sheets: Excel supports up to 255 worksheets".into());
        }
        if record
            .sheets
            .iter()
            .any(|sheet| sheet.name.eq_ignore_ascii_case(&sheet_name))
        {
            return Err(format!("duplicate_sheet_name: {sheet_name}"));
        }
        record.sheets.push(WorkbookSheet {
            name: sheet_name.clone(),
            frame: DataFrame::empty(),
            visibility: SheetVisibility::Visible,
            protection: SheetProtectionState::Unprotected,
            cell_metadata: Default::default(),
            merged_ranges: Vec::new(),
            row_heights: Default::default(),
            column_widths: Default::default(),
            hidden_rows: Default::default(),
            hidden_columns: Default::default(),
            conditional_formats: Vec::new(),
            freeze_panes: None,
            page_layout: None,
            print_area: None,
        });
        Ok(json!({"workbook_id": workbook_id, "name": sheet_name, "position": record.sheets.len()}))
    }

    pub async fn delete_sheet(&self, workbook_id: &str, sheet_name: &str) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        if record.sheets.len() <= 1 {
            return Err("last_sheet: a workbook must retain at least one worksheet".into());
        }
        let (index, target) = find_sheet(&record.sheets, sheet_name)?;
        if target.visibility == SheetVisibility::Visible
            && !record
                .sheets
                .iter()
                .enumerate()
                .any(|(other_index, sheet)| {
                    other_index != index && sheet.visibility == SheetVisibility::Visible
                })
        {
            return Err("last_visible_sheet: at least one worksheet must remain visible".into());
        }
        let removed = record.sheets.remove(index);
        Ok(json!({"workbook_id": workbook_id, "deleted_sheet": removed.name}))
    }

    pub async fn rename_sheet(
        &self,
        workbook_id: &str,
        old_name: &str,
        new_name: String,
    ) -> Result<Value, String> {
        validate_sheet_names(std::slice::from_ref(&new_name))?;
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        let (index, _) = find_sheet(&record.sheets, old_name)?;
        if record
            .sheets
            .iter()
            .enumerate()
            .any(|(other_index, sheet)| {
                other_index != index && sheet.name.eq_ignore_ascii_case(&new_name)
            })
        {
            return Err(format!("duplicate_sheet_name: {new_name}"));
        }
        record.sheets[index].name = new_name.clone();
        Ok(json!({"workbook_id": workbook_id, "old_name": old_name, "new_name": new_name}))
    }

    pub async fn copy_sheet(
        &self,
        workbook_id: &str,
        source_name: &str,
        new_name: String,
    ) -> Result<Value, String> {
        validate_sheet_names(std::slice::from_ref(&new_name))?;
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        if record.sheets.len() >= MAX_WORKBOOK_SHEETS {
            return Err("too_many_sheets: Excel supports up to 255 worksheets".into());
        }
        if record
            .sheets
            .iter()
            .any(|sheet| sheet.name.eq_ignore_ascii_case(&new_name))
        {
            return Err(format!("duplicate_sheet_name: {new_name}"));
        }
        let (_, source) = find_sheet(&record.sheets, source_name)?;
        let copied = WorkbookSheet {
            name: new_name.clone(),
            frame: source.frame.clone(),
            visibility: source.visibility,
            protection: source.protection.clone(),
            cell_metadata: source.cell_metadata.clone(),
            merged_ranges: source.merged_ranges.clone(),
            row_heights: source.row_heights.clone(),
            column_widths: source.column_widths.clone(),
            hidden_rows: source.hidden_rows.clone(),
            hidden_columns: source.hidden_columns.clone(),
            conditional_formats: source.conditional_formats.clone(),
            freeze_panes: source.freeze_panes,
            page_layout: source.page_layout.clone(),
            print_area: source.print_area,
        };
        record.sheets.push(copied);
        Ok(
            json!({"workbook_id": workbook_id, "source_name": source_name, "name": new_name, "position": record.sheets.len()}),
        )
    }

    pub async fn move_sheet(
        &self,
        workbook_id: &str,
        sheet_name: &str,
        position: usize,
    ) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        if position == 0 || position > record.sheets.len() {
            return Err(format!(
                "invalid_position: expected 1..={}",
                record.sheets.len()
            ));
        }
        let (old_index, _) = find_sheet(&record.sheets, sheet_name)?;
        let sheet = record.sheets.remove(old_index);
        record.sheets.insert(position - 1, sheet);
        Ok(json!({"workbook_id": workbook_id, "sheet_name": sheet_name, "position": position}))
    }

    pub async fn set_sheet_visibility(
        &self,
        workbook_id: &str,
        sheet_name: &str,
        visibility: &str,
    ) -> Result<Value, String> {
        let visibility = SheetVisibility::parse(visibility)?;
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        let (index, _) = find_sheet(&record.sheets, sheet_name)?;
        let visible_count = record
            .sheets
            .iter()
            .filter(|sheet| sheet.visibility == SheetVisibility::Visible)
            .count();
        if visibility != SheetVisibility::Visible
            && record.sheets[index].visibility == SheetVisibility::Visible
            && visible_count <= 1
        {
            return Err("last_visible_sheet: at least one worksheet must remain visible".into());
        }
        record.sheets[index].visibility = visibility;
        Ok(
            json!({"workbook_id": workbook_id, "sheet_name": sheet_name, "visibility": visibility.as_str()}),
        )
    }

    pub async fn protect_sheet(
        &self,
        workbook_id: &str,
        sheet_name: &str,
        password: Option<String>,
    ) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        let (_, sheet) = find_sheet_mut(&mut record.sheets, sheet_name)?;
        if matches!(sheet.protection, SheetProtectionState::Protected(_)) {
            return Err(format!("sheet_already_protected: {sheet_name}"));
        }
        sheet.protection = SheetProtectionState::Protected(SheetProtection { password });
        Ok(json!({"workbook_id": workbook_id, "sheet_name": sheet_name, "protected": true}))
    }

    pub async fn unprotect_sheet(
        &self,
        workbook_id: &str,
        sheet_name: &str,
        password: Option<String>,
    ) -> Result<Value, String> {
        let handle = self.handle(workbook_id).await?;
        let mut record = handle.write().await;
        let (_, sheet) = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let protection = match &sheet.protection {
            SheetProtectionState::Protected(protection) => protection,
            SheetProtectionState::Unknown => {
                return Err(format!("protection_state_unknown: {sheet_name}"));
            }
            SheetProtectionState::Unprotected => {
                return Err(format!("sheet_not_protected: {sheet_name}"));
            }
        };
        if protection.password.as_deref() != password.as_deref() {
            return Err("incorrect_password: password does not match".into());
        }
        sheet.protection = SheetProtectionState::Unprotected;
        Ok(json!({"workbook_id": workbook_id, "sheet_name": sheet_name, "protected": false}))
    }
}

fn snapshot(record: &WorkbookRecord) -> WorkbookSnapshot {
    WorkbookSnapshot {
        workbook_id: record.workbook_id.clone(),
        file_path: record.file_path.clone(),
        sheets: record.sheets.clone(),
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    std::fs::canonicalize(left)
        .ok()
        .zip(std::fs::canonicalize(right).ok())
        .is_some_and(|(left, right)| left == right)
        || left == right
}
