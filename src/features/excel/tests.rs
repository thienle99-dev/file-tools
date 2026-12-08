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
