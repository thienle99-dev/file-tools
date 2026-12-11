//! Read-only workbook validation: can the server open this file?
//!
//! Unlike `WorkbookManager::load`, this never creates a session and never
//! builds DataFrames, so it is cheap enough to run on a suspect file. It
//! reports the same structural facts `load_excel` would need to succeed:
//! sheet names, dimensions, used ranges, visibility and merged-range counts.

use std::collections::HashMap;
use std::path::Path;

use calamine::{open_workbook_auto, Reader, SheetVisible};
use serde_json::{json, Value};

use super::types::{excel_column_name, MAX_WORKBOOK_SHEETS};

/// Opens a workbook without creating a session and reports what was found.
///
/// Errors use the same stable codes as `load_excel`: `io_error`,
/// `not_a_file`, `file_too_large`, `excel_read_error`, `empty_workbook`,
/// `too_many_sheets`.
pub(super) fn validate_workbook(path: &Path, max_bytes: u64) -> Result<Value, String> {
    let metadata = std::fs::metadata(path).map_err(|error| format!("io_error: {error}"))?;
    if !metadata.is_file() {
        return Err("not_a_file: expected an Excel workbook".into());
    }
    if metadata.len() > max_bytes {
        return Err(format!("file_too_large: exceeds {max_bytes} bytes"));
    }
    let file_bytes = metadata.len();

    // calamine can panic on malformed XML; a validator must report that as an
    // error instead of taking the server down. No locks are held here, so
    // catching the panic cannot leave shared state inconsistent.
    let (sheet_count, sheets) =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inspect(path)))
            .map_err(|_| "excel_read_error: parser panicked on this file".to_string())??;

    Ok(json!({
        "openable": true,
        "file_path": path.to_string_lossy(),
        "file_bytes": file_bytes,
        "sheet_count": sheet_count,
        "sheets": sheets,
    }))
}

fn inspect(path: &Path) -> Result<(usize, Vec<Value>), String> {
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

    // Merged ranges are a cheap structural check for XLSX packages: a broken
    // merge table is one of the things that makes Excel ask for recovery.
    let is_xlsx = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx") || ext.eq_ignore_ascii_case("xlsm"));
    let mut merged_counts = HashMap::<String, usize>::new();
    if is_xlsx {
        let mut xlsx: calamine::Xlsx<_> =
            calamine::open_workbook(path).map_err(|error| format!("excel_read_error: {error}"))?;
        for sheet_name in &names {
            let ranges = xlsx
                .merge_cells_by_sheet_name(sheet_name)
                .map_err(|error| {
                    format!("excel_read_error: merged ranges for {sheet_name}: {error}")
                })?;
            merged_counts.insert(sheet_name.clone(), ranges.len());
        }
    }

    let mut sheets = Vec::with_capacity(names.len());
    for name in names {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|error| format!("excel_read_error: sheet {name}: {error}"))?;
        let (height, width) = range.get_size();
        let visibility = metadata
            .iter()
            .find(|sheet| sheet.name == name)
            .map(|sheet| match sheet.visible {
                SheetVisible::Visible => "visible",
                SheetVisible::Hidden => "hidden",
                SheetVisible::VeryHidden => "very_hidden",
            })
            .unwrap_or("visible");
        sheets.push(json!({
            "name": name,
            // `load_excel` treats the first row as column names, so data rows
            // are one fewer than the raw range height.
            "rows": height.saturating_sub(1),
            "columns": width,
            "used_range": if width == 0 {
                Value::Null
            } else {
                json!(format!("A1:{}{}", excel_column_name(width), height))
            },
            "visibility": visibility,
            "merged_ranges": merged_counts.get(&name).copied().unwrap_or(0),
        }));
    }
    Ok((sheets.len(), sheets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_xlsxwriter::Workbook;

    fn write_fixture(path: &Path) {
        let mut workbook = Workbook::new();
        let data = workbook.add_worksheet();
        data.set_name("Data").unwrap();
        data.write_string(0, 0, "id").unwrap();
        data.write_string(0, 1, "name").unwrap();
        data.write_number(1, 0, 1.0).unwrap();
        data.write_string(1, 1, "item").unwrap();
        data.merge_range(3, 0, 3, 1, "merged", &Default::default())
            .unwrap();
        let summary = workbook.add_worksheet();
        summary.set_name("Summary").unwrap();
        summary.write_string(0, 0, "count").unwrap();
        summary.write_number(1, 0, 1.0).unwrap();
        workbook.save(path).unwrap();
    }

    #[test]
    fn reports_sheets_dimensions_and_merges() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ok.xlsx");
        write_fixture(&path);

        let report = validate_workbook(&path, 1_000_000).unwrap();
        assert_eq!(report["openable"], true);
        assert_eq!(report["sheet_count"], 2);
        assert_eq!(report["sheets"][0]["name"], "Data");
        assert_eq!(report["sheets"][0]["rows"], 3);
        assert_eq!(report["sheets"][0]["columns"], 2);
        assert_eq!(report["sheets"][0]["used_range"], "A1:B4");
        assert_eq!(report["sheets"][0]["merged_ranges"], 1);
        assert_eq!(report["sheets"][1]["name"], "Summary");
        assert_eq!(report["sheets"][1]["used_range"], "A1:A2");
    }

    #[test]
    fn rejects_missing_file_directory_and_garbage() {
        let directory = tempfile::tempdir().unwrap();

        let missing = directory.path().join("missing.xlsx");
        assert!(validate_workbook(&missing, 1_000_000)
            .unwrap_err()
            .starts_with("io_error"));

        assert!(validate_workbook(directory.path(), 1_000_000)
            .unwrap_err()
            .starts_with("not_a_file"));

        let garbage = directory.path().join("garbage.xlsx");
        std::fs::write(&garbage, b"not a zip package").unwrap();
        assert!(validate_workbook(&garbage, 1_000_000)
            .unwrap_err()
            .starts_with("excel_read_error"));

        let tiny = directory.path().join("ok.xlsx");
        write_fixture(&tiny);
        assert!(validate_workbook(&tiny, 10)
            .unwrap_err()
            .starts_with("file_too_large"));
    }
}
