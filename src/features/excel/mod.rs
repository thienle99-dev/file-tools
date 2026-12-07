//! Multi-sheet Excel workbook sessions and XLSX persistence.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use calamine::{open_workbook_auto, Data, Reader, SheetVisible};
use polars::prelude::{AnyValue, DataFrame, NamedFrom, Series};
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::features::csv::engine::transformations::any_to_json;
use crate::server::ToolRegistration;
use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

const MAX_WORKBOOK_SHEETS: usize = 255;
const MAX_COMPARE_CELLS: usize = 10_000_000;
const EXACT_INTEGER_LIMIT: u64 = 9_007_199_254_740_992;

#[derive(Debug, Clone)]
pub struct WorkbookSheet {
    pub name: String,
    pub frame: DataFrame,
    pub visibility: SheetVisibility,
    pub protection: SheetProtectionState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetVisibility {
    Visible,
    Hidden,
    VeryHidden,
}

#[derive(Debug, Clone)]
pub struct SheetProtection {
    password: Option<String>,
}

#[derive(Debug, Clone)]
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

#[derive(Debug)]
struct WorkbookRecord {
    workbook_id: String,
    file_path: Option<PathBuf>,
    sheets: Vec<WorkbookSheet>,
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
        let mut sheets = Vec::with_capacity(names.len());
        for name in names {
            let range = workbook
                .worksheet_range(&name)
                .map_err(|error| format!("excel_read_error: sheet {name}: {error}"))?;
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
            });
        }
        self.insert(Some(path.to_path_buf()), sheets).await
    }

    async fn insert(
        &self,
        file_path: Option<PathBuf>,
        sheets: Vec<WorkbookSheet>,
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

    async fn handle(&self, workbook_id: &str) -> Result<Arc<RwLock<WorkbookRecord>>, String> {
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

    pub async fn info(&self, workbook_id: &str) -> Result<Value, String> {
        let snapshot = self.get(workbook_id).await?;
        let file_bytes = snapshot
            .file_path
            .as_deref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|metadata| metadata.len());
        let sheets = snapshot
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
        Ok(json!({
            "workbook_id": snapshot.workbook_id,
            "file_path": snapshot.file_path,
            "file_bytes": file_bytes,
            "sheet_count": snapshot.sheets.len(),
            "sheets": sheets,
        }))
    }

    pub async fn list_sheets(&self, workbook_id: &str) -> Result<Value, String> {
        let snapshot = self.get(workbook_id).await?;
        Ok(json!({
            "workbook_id": workbook_id,
            "sheets": snapshot.sheets.iter().enumerate().map(|(index, sheet)| json!({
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
        let snapshot = self.get(workbook_id).await?;
        let (position, sheet) = find_sheet(&snapshot.sheets, sheet_name)?;
        Ok(json!({
            "workbook_id": workbook_id,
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

    pub async fn compare(
        &self,
        left_id: &str,
        right_id: &str,
        max_cells: usize,
    ) -> Result<Value, String> {
        if max_cells == 0 {
            return Err("invalid_max_cells: must be at least 1".into());
        }
        let left = self.get(left_id).await?;
        let right = self.get(right_id).await?;
        let left_names: HashSet<_> = left
            .sheets
            .iter()
            .map(|sheet| sheet.name.as_str())
            .collect();
        let right_names: HashSet<_> = right
            .sheets
            .iter()
            .map(|sheet| sheet.name.as_str())
            .collect();
        let mut added_sheets = right_names
            .difference(&left_names)
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>();
        let mut removed_sheets = left_names
            .difference(&right_names)
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>();
        added_sheets.sort();
        removed_sheets.sort();
        let sheet_order_changed = left
            .sheets
            .iter()
            .map(|sheet| sheet.name.as_str())
            .collect::<Vec<_>>()
            != right
                .sheets
                .iter()
                .map(|sheet| sheet.name.as_str())
                .collect::<Vec<_>>();
        let mut compared_cells = 0usize;
        let mut changed_cells = 0usize;
        let mut truncated = false;
        let mut sheet_diffs = Vec::new();
        let mut examples = Vec::new();
        for left_sheet in &left.sheets {
            let Some(right_sheet) = right
                .sheets
                .iter()
                .find(|sheet| sheet.name == left_sheet.name)
            else {
                continue;
            };
            let (max_rows, max_columns) = (
                left_sheet.frame.height().max(right_sheet.frame.height()) + 1,
                left_sheet.frame.width().max(right_sheet.frame.width()),
            );
            let before = changed_cells;
            'cells: for row in 0..max_rows {
                for column in 0..max_columns {
                    if compared_cells >= max_cells.min(MAX_COMPARE_CELLS) {
                        truncated = true;
                        break 'cells;
                    }
                    compared_cells += 1;
                    let left_value = cell_value(&left_sheet.frame, row, column);
                    let right_value = cell_value(&right_sheet.frame, row, column);
                    if left_value != right_value {
                        changed_cells += 1;
                        if examples.len() < 100 {
                            examples.push(json!({
                                "sheet": left_sheet.name,
                                "row": row + 1,
                                "column": column + 1,
                                "left": left_value,
                                "right": right_value,
                            }));
                        }
                    }
                }
                if truncated {
                    break;
                }
            }
            sheet_diffs.push(json!({
                "sheet": left_sheet.name,
                "left_rows": left_sheet.frame.height(),
                "right_rows": right_sheet.frame.height(),
                "left_columns": left_sheet.frame.width(),
                "right_columns": right_sheet.frame.width(),
                "changed_cells": changed_cells - before,
            }));
            if truncated {
                break;
            }
        }
        Ok(json!({
            "left_workbook_id": left_id,
            "right_workbook_id": right_id,
            "added_sheets": added_sheets,
            "removed_sheets": removed_sheets,
            "sheet_order_changed": sheet_order_changed,
            "sheets": sheet_diffs,
            "cells_compared": compared_cells,
            "changed_cells": changed_cells,
            "examples": examples,
            "truncated": truncated,
        }))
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

impl SheetVisibility {
    fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "visible" => Ok(Self::Visible),
            "hidden" => Ok(Self::Hidden),
            "very_hidden" | "very hidden" | "veryhidden" => Ok(Self::VeryHidden),
            _ => Err(format!(
                "invalid_visibility: expected visible, hidden, or very_hidden; got {value}"
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Hidden => "hidden",
            Self::VeryHidden => "very_hidden",
        }
    }
}

fn find_sheet<'a>(
    sheets: &'a [WorkbookSheet],
    name: &str,
) -> Result<(usize, &'a WorkbookSheet), String> {
    sheets
        .iter()
        .enumerate()
        .find(|(_, sheet)| sheet.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("sheet_not_found: {name}"))
}

fn find_sheet_mut<'a>(
    sheets: &'a mut [WorkbookSheet],
    name: &str,
) -> Result<(usize, &'a mut WorkbookSheet), String> {
    sheets
        .iter_mut()
        .enumerate()
        .find(|(_, sheet)| sheet.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("sheet_not_found: {name}"))
}

fn used_range(frame: &DataFrame) -> Option<String> {
    if frame.width() == 0 {
        return None;
    }
    Some(format!(
        "A1:{}{}",
        excel_column_name(frame.width()),
        frame.height() + 1
    ))
}

fn sheet_protection_json(protection: &SheetProtectionState) -> Value {
    match protection {
        SheetProtectionState::Unknown => Value::Null,
        SheetProtectionState::Unprotected => Value::Bool(false),
        SheetProtectionState::Protected(_) => Value::Bool(true),
    }
}

fn sheet_protection_state(protection: &SheetProtectionState) -> &'static str {
    match protection {
        SheetProtectionState::Unknown => "unknown",
        SheetProtectionState::Unprotected => "unprotected",
        SheetProtectionState::Protected(_) => "protected",
    }
}

fn excel_column_name(mut column: usize) -> String {
    let mut name = Vec::new();
    while column > 0 {
        column -= 1;
        name.push((b'A' + (column % 26) as u8) as char);
        column /= 26;
    }
    name.iter().rev().collect()
}

fn validate_sheet_names(names: &[String]) -> Result<(), String> {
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

fn select_sheets(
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

fn range_to_frame(range: &calamine::Range<Data>) -> Result<DataFrame, String> {
    let rows = range.rows().collect::<Vec<_>>();
    if rows.is_empty() {
        return Ok(DataFrame::empty());
    }
    let width = rows.iter().map(|row| row.len()).max().unwrap_or(0);
    if width == 0 {
        return Ok(DataFrame::empty());
    }
    let mut names = Vec::with_capacity(width);
    let mut unique = HashSet::new();
    for column in 0..width {
        let raw = rows[0].get(column).map(cell_to_string).unwrap_or_default();
        let base = if raw.trim().is_empty() {
            format!("column_{}", column + 1)
        } else {
            raw.trim().to_string()
        };
        let mut name = base.clone();
        let mut suffix = 2;
        while !unique.insert(name.to_lowercase()) {
            name = format!("{base}_{suffix}");
            suffix += 1;
        }
        names.push(name);
    }

    let mut columns = Vec::with_capacity(width);
    for (column_index, name) in names.into_iter().enumerate() {
        let values = rows
            .iter()
            .skip(1)
            .map(|row| row.get(column_index).unwrap_or(&Data::Empty))
            .collect::<Vec<_>>();
        let non_empty = values
            .iter()
            .filter(|value| !matches!(value, Data::Empty))
            .count();
        let all_numeric = values.iter().all(|value| {
            matches!(
                value,
                Data::Empty | Data::Int(_) | Data::Float(_) | Data::DateTime(_)
            )
        });
        let all_boolean = values
            .iter()
            .all(|value| matches!(value, Data::Empty | Data::Bool(_)));
        let has_float = values
            .iter()
            .any(|value| matches!(value, Data::Float(_) | Data::DateTime(_)));
        if all_numeric && non_empty > 0 && !has_float {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Int(number) => Some(*number),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else if all_numeric && non_empty > 0 {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Int(number) => Some(*number as f64),
                    Data::Float(number) => Some(*number),
                    Data::DateTime(number) => Some(number.as_f64()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else if all_boolean && non_empty > 0 {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Bool(value) => Some(*value),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Empty => None,
                    value => Some(cell_to_string(value)),
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        }
    }
    DataFrame::new(rows.len().saturating_sub(1), columns)
        .map_err(|error| format!("excel_sheet_error: {error}"))
}

fn cell_to_string(value: &Data) -> String {
    match value {
        Data::Empty => String::new(),
        Data::Int(value) => value.to_string(),
        Data::Float(value) => value.to_string(),
        Data::String(value) | Data::DateTimeIso(value) | Data::DurationIso(value) => value.clone(),
        Data::Bool(value) => value.to_string(),
        Data::DateTime(value) => value.as_f64().to_string(),
        Data::Error(value) => format!("{value:?}"),
    }
}

fn cell_value(frame: &DataFrame, row: usize, column: usize) -> Value {
    if row == 0 {
        return frame
            .columns()
            .get(column)
            .map(|series| Value::String(series.name().to_string()))
            .unwrap_or(Value::Null);
    }
    frame
        .columns()
        .get(column)
        .and_then(|series| series.get(row - 1).ok())
        .map(any_to_json)
        .unwrap_or(Value::Null)
}

fn write_xlsx(
    coordinator: &WriteCoordinator,
    path: &Path,
    sheets: &[WorkbookSheet],
    owner: &OwnerId,
    release_after: bool,
) -> Result<(), String> {
    if sheets.is_empty() {
        return Err("empty_workbook: at least one worksheet is required".into());
    }
    if !sheets
        .iter()
        .any(|sheet| sheet.visibility == SheetVisibility::Visible)
    {
        return Err("last_visible_sheet: at least one worksheet must remain visible".into());
    }
    let mut seen = HashSet::new();
    for sheet in sheets {
        validate_sheet_names(std::slice::from_ref(&sheet.name))?;
        if !seen.insert(sheet.name.to_lowercase()) {
            return Err(format!("duplicate_sheet_name: {}", sheet.name));
        }
        if sheet.frame.height() > 1_048_575 || sheet.frame.width() > 16_384 {
            return Err(format!("excel_dimensions_exceeded: {}", sheet.name));
        }
    }
    coordinator
        .write(path, owner, release_after, |file| {
            let mut workbook = rust_xlsxwriter::Workbook::new();
            for sheet in sheets {
                let worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(&sheet.name)
                    .map_err(std::io::Error::other)?;
                write_frame_to_worksheet(&sheet.frame, worksheet)?;
                match sheet.visibility {
                    SheetVisibility::Visible => {}
                    SheetVisibility::Hidden => {
                        worksheet.set_hidden(true);
                    }
                    SheetVisibility::VeryHidden => {
                        worksheet.set_very_hidden(true);
                    }
                }
                if let SheetProtectionState::Protected(protection) = &sheet.protection {
                    if let Some(password) = &protection.password {
                        worksheet.protect_with_password(password);
                    } else {
                        worksheet.protect();
                    }
                }
            }
            if let Some(index) = sheets
                .iter()
                .position(|sheet| sheet.visibility == SheetVisibility::Visible)
            {
                workbook
                    .worksheet_from_index(index)
                    .map_err(std::io::Error::other)?
                    .set_active(true);
            }
            workbook.save_to_writer(file).map_err(std::io::Error::other)
        })
        .map(|_| ())
        .map_err(|error| format!("excel_write_error: {error}"))
}

fn write_frame_to_worksheet(
    frame: &DataFrame,
    worksheet: &mut rust_xlsxwriter::Worksheet,
) -> std::io::Result<()> {
    for (column_index, column) in frame.columns().iter().enumerate() {
        worksheet
            .write_string(0, column_index as u16, column.name().as_str())
            .map_err(std::io::Error::other)?;
    }
    for row_index in 0..frame.height() {
        let excel_row = (row_index + 1) as u32;
        for (column_index, column) in frame.columns().iter().enumerate() {
            let value = column.get(row_index).map_err(std::io::Error::other)?;
            match value {
                AnyValue::Null => {}
                AnyValue::Boolean(value) => {
                    worksheet
                        .write_boolean(excel_row, column_index as u16, value)
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Int8(value) => {
                    write_number(worksheet, excel_row, column_index, f64::from(value))?
                }
                AnyValue::Int16(value) => {
                    write_number(worksheet, excel_row, column_index, f64::from(value))?
                }
                AnyValue::Int32(value) => {
                    write_number(worksheet, excel_row, column_index, f64::from(value))?
                }
                AnyValue::Int64(value) if value.unsigned_abs() <= EXACT_INTEGER_LIMIT => {
                    write_number(worksheet, excel_row, column_index, value as f64)?
                }
                AnyValue::UInt8(value) => {
                    write_number(worksheet, excel_row, column_index, f64::from(value))?
                }
                AnyValue::UInt16(value) => {
                    write_number(worksheet, excel_row, column_index, f64::from(value))?
                }
                AnyValue::UInt32(value) => {
                    write_number(worksheet, excel_row, column_index, f64::from(value))?
                }
                AnyValue::UInt64(value) if value <= EXACT_INTEGER_LIMIT => {
                    write_number(worksheet, excel_row, column_index, value as f64)?
                }
                AnyValue::Float32(value) if value.is_finite() => {
                    write_number(worksheet, excel_row, column_index, f64::from(value))?
                }
                AnyValue::Float64(value) if value.is_finite() => {
                    write_number(worksheet, excel_row, column_index, value)?
                }
                AnyValue::String(value) => {
                    worksheet
                        .write_string(excel_row, column_index as u16, value)
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::StringOwned(value) => {
                    worksheet
                        .write_string(excel_row, column_index as u16, value.as_str())
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::UInt64(value) => {
                    worksheet
                        .write_string(excel_row, column_index as u16, value.to_string())
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Int64(value) => {
                    worksheet
                        .write_string(excel_row, column_index as u16, value.to_string())
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Float32(_) | AnyValue::Float64(_) => {}
                other => {
                    worksheet
                        .write_string(excel_row, column_index as u16, other.str_value().as_ref())
                        .map_err(std::io::Error::other)?;
                }
            }
        }
    }
    Ok(())
}

fn write_number(
    worksheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    column: usize,
    value: f64,
) -> std::io::Result<()> {
    worksheet
        .write_number(row, column as u16, value)
        .map(|_| ())
        .map_err(std::io::Error::other)
}

pub fn registrations() -> Vec<ToolRegistration> {
    [
        "load_excel",
        "create_excel",
        "get_workbook_info",
        "save_excel",
        "export_excel",
        "close_excel",
        "clone_workbook",
        "compare_workbooks",
        "list_sheets",
        "get_sheet_info",
        "create_sheet",
        "delete_sheet",
        "rename_sheet",
        "copy_sheet",
        "move_sheet",
        "set_sheet_visibility",
        "protect_sheet",
        "unprotect_sheet",
    ]
    .into_iter()
    .map(|name| ToolRegistration {
        name: name.to_string(),
        feature: "excel".to_string(),
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_xlsxwriter::Workbook;

    fn write_fixture(path: &Path, value: i64) {
        let mut workbook = Workbook::new();
        let data = workbook.add_worksheet();
        data.set_name("Data").unwrap();
        data.write_string(0, 0, "id").unwrap();
        data.write_string(0, 1, "name").unwrap();
        data.write_number(1, 0, value as f64).unwrap();
        data.write_string(1, 1, "item").unwrap();
        let summary = workbook.add_worksheet();
        summary.set_name("Summary").unwrap();
        summary.write_string(0, 0, "count").unwrap();
        summary.write_number(1, 0, 1).unwrap();
        workbook.save(path).unwrap();
    }

    #[tokio::test]
    async fn manages_multi_sheet_workbooks_and_round_trips_xlsx() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.xlsx");
        let different = directory.path().join("different.xlsx");
        let saved = directory.path().join("saved.xlsx");
        let one_sheet = directory.path().join("one-sheet.xlsx");
        write_fixture(&source, 1);
        write_fixture(&different, 2);

        let manager = WorkbookManager::new(10, Arc::new(WriteCoordinator::new()));
        let left = manager.load(&source, 1_000_000).await.unwrap();
        let right = manager.load(&different, 1_000_000).await.unwrap();
        let info = manager.info(&left.workbook_id).await.unwrap();
        assert_eq!(info["sheet_count"], 2);
        assert_eq!(info["sheets"][0]["name"], "Data");
        assert_eq!(info["sheets"][0]["rows"], 1);
        assert_eq!(info["sheets"][0]["used_range"], "A1:B2");

        let comparison = manager
            .compare(&left.workbook_id, &right.workbook_id, 100)
            .await
            .unwrap();
        assert_eq!(comparison["changed_cells"], 1);
        assert_eq!(comparison["examples"][0]["row"], 2);

        let clone = manager.clone_workbook(&left.workbook_id).await.unwrap();
        assert_ne!(clone.workbook_id, left.workbook_id);
        let clone_comparison = manager
            .compare(&left.workbook_id, &clone.workbook_id, 100)
            .await
            .unwrap();
        assert_eq!(clone_comparison["changed_cells"], 0);

        manager
            .export(&left.workbook_id, &one_sheet, Some("Data"), false)
            .await
            .unwrap();
        let exported = manager.load(&one_sheet, 1_000_000).await.unwrap();
        assert_eq!(exported.sheets.len(), 1);
        assert_eq!(exported.sheets[0].name, "Data");

        manager
            .save(&left.workbook_id, Some(&saved), false)
            .await
            .unwrap();
        assert!(manager.close(&left.workbook_id).await);
        let reloaded = manager.load(&saved, 1_000_000).await.unwrap();
        assert_eq!(reloaded.sheets.len(), 2);
        assert!(manager.close(&clone.workbook_id).await);
        assert!(!manager.close("missing").await);
    }

    #[tokio::test]
    async fn creates_default_workbook_and_validates_sheet_names() {
        let manager = WorkbookManager::new(2, Arc::new(WriteCoordinator::new()));
        let created = manager.create(Vec::new()).await.unwrap();
        assert_eq!(created.sheets.len(), 1);
        assert_eq!(created.sheets[0].name, "Sheet1");
        assert!(manager
            .create(vec!["Data".into(), "data".into()])
            .await
            .unwrap_err()
            .starts_with("duplicate_sheet_name:"));
    }

    #[tokio::test]
    async fn manages_worksheet_order_visibility_and_protection() {
        let manager = WorkbookManager::new(4, Arc::new(WriteCoordinator::new()));
        let workbook = manager
            .create(vec!["Data".into(), "Notes".into()])
            .await
            .unwrap();

        let info = manager
            .get_sheet_info(&workbook.workbook_id, "data")
            .await
            .unwrap();
        assert!(info["used_range"].is_null());
        assert_eq!(info["position"], 1);

        manager
            .create_sheet(&workbook.workbook_id, "Audit".into())
            .await
            .unwrap();
        manager
            .rename_sheet(&workbook.workbook_id, "Audit", "Log".into())
            .await
            .unwrap();
        manager
            .copy_sheet(&workbook.workbook_id, "Data", "Data Copy".into())
            .await
            .unwrap();
        manager
            .move_sheet(&workbook.workbook_id, "Data Copy", 1)
            .await
            .unwrap();
        let sheets = manager.list_sheets(&workbook.workbook_id).await.unwrap();
        assert_eq!(sheets["sheets"][0]["name"], "Data Copy");
        assert_eq!(sheets["sheets"][0]["position"], 1);
        assert!(manager
            .delete_sheet(&workbook.workbook_id, "missing")
            .await
            .unwrap_err()
            .starts_with("sheet_not_found:"));

        manager
            .set_sheet_visibility(&workbook.workbook_id, "Data", "hidden")
            .await
            .unwrap();
        manager
            .set_sheet_visibility(&workbook.workbook_id, "Log", "hidden")
            .await
            .unwrap();
        manager
            .set_sheet_visibility(&workbook.workbook_id, "Notes", "very_hidden")
            .await
            .unwrap();
        assert!(manager
            .set_sheet_visibility(&workbook.workbook_id, "Data Copy", "hidden")
            .await
            .unwrap_err()
            .starts_with("last_visible_sheet:"));
        manager
            .protect_sheet(&workbook.workbook_id, "Data Copy", Some("secret".into()))
            .await
            .unwrap();
        assert!(manager
            .unprotect_sheet(&workbook.workbook_id, "Data Copy", Some("wrong".into()),)
            .await
            .unwrap_err()
            .starts_with("incorrect_password:"));
        assert!(
            manager
                .unprotect_sheet(&workbook.workbook_id, "Data Copy", Some("secret".into()),)
                .await
                .unwrap()["protected"]
                == false
        );
        manager
            .protect_sheet(&workbook.workbook_id, "Data Copy", None)
            .await
            .unwrap();

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sheets.xlsx");
        manager
            .save(&workbook.workbook_id, Some(&path), false)
            .await
            .unwrap();
        let loaded: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
        assert_eq!(loaded.sheets_metadata()[0].visible, SheetVisible::Visible);
        assert_eq!(loaded.sheets_metadata()[1].visible, SheetVisible::Hidden);
        assert_eq!(
            loaded.sheets_metadata()[2].visible,
            SheetVisible::VeryHidden
        );
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut worksheet_xml = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("xl/worksheets/sheet1.xml").unwrap(),
            &mut worksheet_xml,
        )
        .unwrap();
        assert!(worksheet_xml.contains("<sheetProtection"));

        manager
            .delete_sheet(&workbook.workbook_id, "Notes")
            .await
            .unwrap();
        assert_eq!(
            manager.list_sheets(&workbook.workbook_id).await.unwrap()["sheets"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert!(manager.close(&workbook.workbook_id).await);
    }
}
