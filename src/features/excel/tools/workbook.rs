//! excel_workbook tool group.

use super::*;

#[tool_router(router = tool_router_excel_workbook, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(description = "Load every worksheet from an Excel workbook into a multi-sheet session.")]
    async fn load_excel(
        &self,
        Parameters(p): Parameters<LoadExcelParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .load(
                std::path::Path::new(&p.file_path),
                self.info.max_file_size_bytes,
            )
            .await
        {
            Ok(snapshot) => match self.excel.info(&snapshot.workbook_id).await {
                Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
                Err(error) => Json(serde_json::json!({"success": false, "error": error})),
            },
            Err(error) => Json(error_response(&error, "excel_read_error")),
        }
    }

    #[tool(
        description = "Check that an Excel workbook opens without creating a session; reports sheets, dimensions, used ranges and merged-range counts."
    )]
    fn validate_excel(
        &self,
        Parameters(p): Parameters<ValidateExcelParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::excel::validate::validate_workbook(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(report) => Json(serde_json::json!({"success": true, "report": report})),
            Err(error) => Json(error_response(&error, "excel_read_error")),
        }
    }

    #[tool(description = "Create an in-memory workbook session with one or more empty sheets.")]
    async fn create_excel(
        &self,
        Parameters(p): Parameters<CreateExcelParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.create(p.sheet_names).await {
            Ok(snapshot) => match self.excel.info(&snapshot.workbook_id).await {
                Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
                Err(error) => Json(serde_json::json!({"success": false, "error": error})),
            },
            Err(error) => Json(error_response(&error, "excel_error")),
        }
    }

    #[tool(description = "Get workbook file metadata and per-sheet dimensions and columns.")]
    async fn get_workbook_info(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.info(&p.workbook_id).await {
            Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": "invalid_workbook",
            })),
        }
    }

    #[tool(description = "Save every sheet in a workbook session to an XLSX file.")]
    async fn save_excel(
        &self,
        Parameters(p): Parameters<SaveExcelParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .save(
                &p.workbook_id,
                p.file_path.as_deref().map(std::path::Path::new),
                p.overwrite.unwrap_or(false),
            )
            .await
        {
            Ok((path, bytes)) => Json(serde_json::json!({
                "success": true,
                "workbook_id": p.workbook_id,
                "file_path": path.to_string_lossy(),
                "bytes": bytes,
            })),
            Err(error) => Json(error_response(&error, "excel_write_error")),
        }
    }

    #[tool(
        description = "List the parts of the source XLSX (charts, images, pivot tables, VBA, ...) and which features a format-preserving save keeps."
    )]
    async fn inspect_workbook_features(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.inspect_features(&p.workbook_id).await {
            Ok(info) => Json(
                serde_json::json!({"success": true, "workbook_id": p.workbook_id, "inspection": info}),
            ),
            Err(error) => Json(error_response(&error, "not_preservable")),
        }
    }

    #[tool(
        description = "Preview the cell changes a format-preserving save would write, plus any change it cannot preserve."
    )]
    async fn preview_excel_changes(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.preview_changes(&p.workbook_id).await {
            Ok(info) => Json(
                serde_json::json!({"success": true, "workbook_id": p.workbook_id, "preview": info}),
            ),
            Err(error) => Json(error_response(&error, "not_preservable")),
        }
    }

    #[tool(
        description = "Report whether the pending changes can be saved while keeping every other part of the source workbook."
    )]
    async fn check_excel_fidelity(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.check_fidelity(&p.workbook_id).await {
            Ok(info) => Json(
                serde_json::json!({"success": true, "workbook_id": p.workbook_id, "fidelity": info}),
            ),
            Err(error) => Json(error_response(&error, "not_preservable")),
        }
    }

    #[tool(
        description = "Save by patching only the changed cell values in the source XLSX, keeping charts, images, pivot tables, tables, VBA and every other part byte for byte."
    )]
    async fn save_excel_preserving_format(
        &self,
        Parameters(p): Parameters<SavePreservingParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .save_preserving_format(
                &p.workbook_id,
                p.file_path.as_deref().map(std::path::Path::new),
                p.overwrite.unwrap_or(false),
            )
            .await
        {
            Ok(info) => {
                let mut body = info;
                if let Some(object) = body.as_object_mut() {
                    object.insert("success".to_string(), serde_json::Value::Bool(true));
                    object.insert(
                        "workbook_id".to_string(),
                        serde_json::Value::String(p.workbook_id.clone()),
                    );
                }
                Json(body)
            }
            Err(error) => Json(error_response(&error, "excel_write_error")),
        }
    }

    #[tool(description = "Export all sheets or one named sheet to a separate XLSX file.")]
    async fn export_excel(
        &self,
        Parameters(p): Parameters<ExportExcelParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .export(
                &p.workbook_id,
                std::path::Path::new(&p.file_path),
                p.sheet_name.as_deref(),
                p.overwrite.unwrap_or(false),
            )
            .await
        {
            Ok(bytes) => Json(serde_json::json!({
                "success": true,
                "workbook_id": p.workbook_id,
                "file_path": p.file_path,
                "sheet_name": p.sheet_name,
                "bytes": bytes,
            })),
            Err(error) => Json(error_response(&error, "excel_export_error")),
        }
    }

    #[tool(description = "Close a workbook session and release its in-memory sheets.")]
    async fn close_excel(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        let closed = self.excel.close(&p.workbook_id).await;
        Json(serde_json::json!({
            "success": closed,
            "workbook_id": p.workbook_id,
            "closed": closed,
        }))
    }

    #[tool(description = "Clone a workbook session, including every worksheet and its data.")]
    async fn clone_workbook(
        &self,
        Parameters(p): Parameters<CloneWorkbookParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.clone_workbook(&p.workbook_id).await {
            Ok(snapshot) => match self.excel.info(&snapshot.workbook_id).await {
                Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
                Err(error) => Json(serde_json::json!({"success": false, "error": error})),
            },
            Err(error) => Json(error_response(&error, "invalid_workbook")),
        }
    }

    #[tool(
        description = "Compare worksheet names, dimensions, and cell values between workbook sessions."
    )]
    async fn compare_workbooks(
        &self,
        Parameters(p): Parameters<CompareWorkbooksParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .compare(
                &p.left_workbook_id,
                &p.right_workbook_id,
                p.max_cells.unwrap_or(1_000_000),
            )
            .await
        {
            Ok(comparison) => Json(serde_json::json!({"success": true, "comparison": comparison})),
            Err(error) => Json(error_response(&error, "excel_compare_error")),
        }
    }

    #[tool(
        description = "List workbook worksheets in their current order with size and state metadata."
    )]
    async fn list_sheets(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.list_sheets(&p.workbook_id).await {
            Ok(sheets) => Json(serde_json::json!({"success": true, "result": sheets})),
            Err(error) => Json(error_response(&error, "invalid_workbook")),
        }
    }

    #[tool(
        description = "Get a worksheet's used range, dimensions, columns, visibility, and protection state."
    )]
    async fn get_sheet_info(
        &self,
        Parameters(p): Parameters<SheetNameParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .get_sheet_info(&p.workbook_id, &p.sheet_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_not_found")),
        }
    }

    #[tool(description = "Create an empty worksheet in a workbook.")]
    async fn create_sheet(
        &self,
        Parameters(p): Parameters<CreateSheetParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.create_sheet(&p.workbook_id, p.sheet_name).await {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "excel_error")),
        }
    }

    #[tool(
        description = "Delete a worksheet; at least one worksheet must remain and one must be visible."
    )]
    async fn delete_sheet(
        &self,
        Parameters(p): Parameters<SheetNameParams>,
    ) -> Json<serde_json::Value> {
        match self.excel.delete_sheet(&p.workbook_id, &p.sheet_name).await {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_not_found")),
        }
    }

    #[tool(description = "Rename a worksheet while preserving its data and settings.")]
    async fn rename_sheet(
        &self,
        Parameters(p): Parameters<RenameSheetParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .rename_sheet(&p.workbook_id, &p.old_name, p.new_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_error")),
        }
    }

    #[tool(
        description = "Copy a worksheet, including its cell data, visibility, and protection settings."
    )]
    async fn copy_sheet(
        &self,
        Parameters(p): Parameters<CopySheetParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .copy_sheet(&p.workbook_id, &p.source_name, p.new_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_error")),
        }
    }

    #[tool(description = "Move a worksheet to a one-based position in the workbook.")]
    async fn move_sheet(
        &self,
        Parameters(p): Parameters<MoveSheetParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .move_sheet(&p.workbook_id, &p.sheet_name, p.position)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_error")),
        }
    }

    #[tool(
        description = "Set a worksheet to visible, hidden, or very_hidden. A workbook must keep a visible sheet."
    )]
    async fn set_sheet_visibility(
        &self,
        Parameters(p): Parameters<SetSheetVisibilityParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .set_sheet_visibility(&p.workbook_id, &p.sheet_name, &p.visibility)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_error")),
        }
    }

    #[tool(
        description = "Protect a worksheet with an optional password. Worksheet protection does not encrypt workbook data."
    )]
    async fn protect_sheet(
        &self,
        Parameters(p): Parameters<SheetProtectionParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .protect_sheet(&p.workbook_id, &p.sheet_name, p.password)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_error")),
        }
    }

    #[tool(
        description = "Remove worksheet protection when the supplied password matches the session setting."
    )]
    async fn unprotect_sheet(
        &self,
        Parameters(p): Parameters<SheetProtectionParams>,
    ) -> Json<serde_json::Value> {
        match self
            .excel
            .unprotect_sheet(&p.workbook_id, &p.sheet_name, p.password)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(error_response(&error, "sheet_error")),
        }
    }
}
