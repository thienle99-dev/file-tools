use std::path::Path;
use std::sync::Arc;

use crate::shared::file_io::write_coordinator::WriteCoordinator;
use calamine::{Reader, SheetVisible};
use rust_xlsxwriter::Workbook;

use super::*;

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
    let loaded = manager.get(&left.workbook_id).await.unwrap();
    let ids = loaded.sheets[0].frame.column("id").unwrap();
    assert!(ids.dtype().is_float());
    assert_eq!(ids.get(0).unwrap().try_extract::<f64>().unwrap(), 1.0);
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
async fn formula_dependencies_report_pairwise_references_and_dependents() {
    let manager = WorkbookManager::new(2, Arc::new(WriteCoordinator::new()));
    let workbook = manager.create(Vec::new()).await.unwrap();
    manager
        .set_formula(&workbook.workbook_id, "Sheet1", "B1", "=A1+1")
        .await
        .unwrap();
    manager
        .set_formula(&workbook.workbook_id, "Sheet1", "C1", "=B1+1")
        .await
        .unwrap();

    let result = manager
        .get_formula_dependencies(&workbook.workbook_id, "Sheet1", "B1")
        .await
        .unwrap();
    assert_eq!(result["dependencies"][0]["cell"], "A1");
    assert_eq!(result["dependencies"][0]["is_formula"], false);
    assert_eq!(result["dependents"][0]["cell"], "C1");
    assert_eq!(result["dependents"][0]["formula"], "=B1+1");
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

#[tokio::test]
async fn row_and_column_edits_shift_stored_formulas() {
    fn formula_at(formulas: &serde_json::Value, cell: &str) -> Option<String> {
        formulas["formulas"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["cell"] == cell)
            .map(|entry| entry["formula"].as_str().unwrap().to_string())
    }

    let manager = WorkbookManager::new(2, Arc::new(WriteCoordinator::new()));
    let workbook = manager.create(Vec::new()).await.unwrap();
    let id = &workbook.workbook_id;
    for (cell, value) in [("A1", 10), ("A2", 20), ("A3", 30)] {
        manager
            .write_cell(id, "Sheet1", cell, serde_json::json!(value), None)
            .await
            .unwrap();
    }
    // B2 references the row below it; E1 references row 3 from a row that the
    // deletion below will not remove, so its reference can become #REF!.
    manager
        .set_formula(id, "Sheet1", "B2", "=A2*2")
        .await
        .unwrap();
    manager
        .set_formula(id, "Sheet1", "E1", "=A3+1")
        .await
        .unwrap();
    // D1 sums a range that the row edits below will shrink and grow.
    manager
        .set_formula(id, "Sheet1", "D1", "=SUM(A1:A3)")
        .await
        .unwrap();

    // Insert one row at row 2: B2 -> B3 with =A3*2; E1 stays put with =A4+1.
    manager
        .edit_excel_rows(id, "Sheet1", 2, 1, true)
        .await
        .unwrap();
    let formulas = manager
        .get_formulas(id, Some("Sheet1"), None)
        .await
        .unwrap();
    assert_eq!(formula_at(&formulas, "B3").as_deref(), Some("=A3*2"));
    assert_eq!(formula_at(&formulas, "E1").as_deref(), Some("=A4+1"));
    assert_eq!(formula_at(&formulas, "D1").as_deref(), Some("=SUM(A1:A4)"));

    // Delete row 4 (the A3 data row): B3 is above it and stays put; E1
    // survives but its A4 reference is gone; the D1 range shrinks back.
    manager
        .edit_excel_rows(id, "Sheet1", 4, 1, false)
        .await
        .unwrap();
    let formulas = manager
        .get_formulas(id, Some("Sheet1"), None)
        .await
        .unwrap();
    assert_eq!(formula_at(&formulas, "B3").as_deref(), Some("=A3*2"));
    assert_eq!(formula_at(&formulas, "E1").as_deref(), Some("=#REF!+1"));
    assert_eq!(formula_at(&formulas, "D1").as_deref(), Some("=SUM(A1:A3)"));

    // Insert a column at B: B3 -> C3, E1 -> F1 and D1 -> E1; the A references
    // and the A1:A3 range stay put.
    manager
        .edit_excel_columns(id, "Sheet1", 2, 1, true)
        .await
        .unwrap();
    let formulas = manager
        .get_formulas(id, Some("Sheet1"), None)
        .await
        .unwrap();
    assert_eq!(formula_at(&formulas, "F1").as_deref(), Some("=#REF!+1"));
    assert_eq!(formula_at(&formulas, "C3").as_deref(), Some("=A3*2"));
    assert_eq!(formula_at(&formulas, "E1").as_deref(), Some("=SUM(A1:A3)"));
}

/// A workbook whose package carries a chart part that a full rewrite drops.
fn write_chart_fixture(path: &Path) {
    use rust_xlsxwriter::{Chart, ChartType};

    let mut workbook = Workbook::new();
    let data = workbook.add_worksheet();
    data.set_name("Data").unwrap();
    data.write_string(0, 0, "id").unwrap();
    data.write_string(0, 1, "name").unwrap();
    data.write_number(1, 0, 1.0).unwrap();
    data.write_string(1, 1, "item").unwrap();
    data.write_number(2, 0, 2.0).unwrap();
    data.write_string(2, 1, "other").unwrap();
    let mut chart = Chart::new(ChartType::Column);
    chart.add_series().set_values("Data!$A$2:$A$3");
    data.insert_chart(0, 3, &chart).unwrap();
    workbook.save(path).unwrap();
}

/// Reads one part of a package as text.
fn part_text(path: &Path, name: &str) -> Option<String> {
    let parts = super::ooxml::read_parts(path).ok()?;
    parts
        .into_iter()
        .find(|(info, _)| info.name == name)
        .map(|(_, bytes)| String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn preserving_save_keeps_the_chart_and_patches_one_cell() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.xlsx");
    let output = directory.path().join("output.xlsx");
    write_chart_fixture(&source);

    let manager = WorkbookManager::new(10, Arc::new(WriteCoordinator::new()));
    let snapshot = manager.load(&source, 1_000_000).await.unwrap();
    let id = snapshot.workbook_id.clone();

    // The inspection sees the chart a full rewrite would drop.
    let inspection = manager.inspect_features(&id).await.unwrap();
    assert_eq!(
        inspection["summary"]["charts"].as_u64(),
        Some(1),
        "{inspection}"
    );
    assert!(
        inspection["unsupported"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry.as_str().unwrap().starts_with("chart:")),
        "{inspection}"
    );

    // Change one cell value.
    manager
        .write_cell(&id, "Data", "A2", serde_json::json!(99), None)
        .await
        .unwrap();

    let preview = manager.preview_changes(&id).await.unwrap();
    assert_eq!(preview["supported"], true, "{preview}");
    let changes = preview["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{preview}");
    assert_eq!(changes[0]["sheet"], "Data");
    assert_eq!(changes[0]["cell"], "A2");
    assert_eq!(changes[0]["new"], serde_json::json!(99.0));

    let fidelity = manager.check_fidelity(&id).await.unwrap();
    assert_eq!(fidelity["preservable"], true, "{fidelity}");

    // Save preserving: only the cell is rewritten, the chart part survives.
    let result = manager
        .save_preserving_format(&id, Some(&output), false)
        .await
        .unwrap();
    assert_eq!(result["patched_cells"], 1, "{result}");
    assert!(result["preserved_parts"].as_u64().unwrap() > 1);

    let parts = super::ooxml::read_parts(&output).unwrap();
    assert!(
        parts
            .iter()
            .any(|(info, _)| info.kind == super::ooxml::PartKind::Chart),
        "the chart part must survive a preserving save"
    );
    let sheet = part_text(&output, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.contains("<c r=\"A2\"><v>99</v></c>"), "{sheet}");
    // Untouched cells keep their original XML, including shared-string refs.
    assert!(
        sheet.contains("<c r=\"B1\" t=\"s\"><v>1</v></c>"),
        "{sheet}"
    );
    assert!(sheet.contains("<c r=\"A3\"><v>2</v></c>"), "{sheet}");
    // Parts outside the patched sheet are copied byte for byte.
    let source_strings = super::ooxml::read_parts(&source)
        .unwrap()
        .into_iter()
        .find(|(info, _)| info.kind == super::ooxml::PartKind::SharedStrings)
        .map(|(_, bytes)| bytes);
    let output_strings = super::ooxml::read_parts(&output)
        .unwrap()
        .into_iter()
        .find(|(info, _)| info.kind == super::ooxml::PartKind::SharedStrings)
        .map(|(_, bytes)| bytes);
    assert_eq!(
        source_strings, output_strings,
        "sharedStrings must be unchanged"
    );

    // Reloading the saved file shows the new value through the normal reader.
    manager.close(&id).await;
    let fresh = WorkbookManager::new(10, Arc::new(WriteCoordinator::new()));
    let reloaded = fresh.load(&output, 1_000_000).await.unwrap();
    let ids = reloaded.sheets[0].frame.column("id").unwrap();
    assert_eq!(
        crate::shared::polars_json::any_to_json(ids.get(0).unwrap()),
        serde_json::json!(99.0)
    );
}

#[tokio::test]
async fn preserving_save_refuses_structural_changes() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.xlsx");
    write_chart_fixture(&source);

    let manager = WorkbookManager::new(10, Arc::new(WriteCoordinator::new()));
    let snapshot = manager.load(&source, 1_000_000).await.unwrap();
    let id = snapshot.workbook_id.clone();

    // A new sheet is outside the first release's cell-only patching.
    manager
        .create_sheet(&id, "Extra".to_string())
        .await
        .unwrap();
    let preview = manager.preview_changes(&id).await.unwrap();
    assert_eq!(preview["supported"], false, "{preview}");

    let output = directory.path().join("output.xlsx");
    let error = manager
        .save_preserving_format(&id, Some(&output), false)
        .await
        .unwrap_err();
    assert!(error.starts_with("unsupported_change:"), "{error}");
    assert!(!output.exists(), "a refused save must not write a file");
}

#[tokio::test]
async fn preserving_save_detects_an_externally_modified_source() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.xlsx");
    write_chart_fixture(&source);

    let manager = WorkbookManager::new(10, Arc::new(WriteCoordinator::new()));
    let snapshot = manager.load(&source, 1_000_000).await.unwrap();
    let id = snapshot.workbook_id.clone();
    manager
        .write_cell(&id, "Data", "A2", serde_json::json!(5), None)
        .await
        .unwrap();

    // Rewrite the source behind the session's back.
    write_fixture(&source, 42);

    let output = directory.path().join("output.xlsx");
    let error = manager
        .save_preserving_format(&id, Some(&output), false)
        .await
        .unwrap_err();
    assert!(error.starts_with("source_conflict:"), "{error}");
}

#[tokio::test]
async fn preserving_save_needs_an_xlsx_source() {
    let manager = WorkbookManager::new(10, Arc::new(WriteCoordinator::new()));
    let created = manager.create(vec!["Sheet1".to_string()]).await.unwrap();
    let id = created.workbook_id;

    let error = manager.inspect_features(&id).await.unwrap_err();
    assert!(error.starts_with("not_preservable:"), "{error}");

    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("output.xlsx");
    let error = manager
        .save_preserving_format(&id, Some(&output), false)
        .await
        .unwrap_err();
    assert!(error.starts_with("not_preservable:"), "{error}");
}
