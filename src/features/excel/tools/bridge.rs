//! Excel <-> CSV session bridge tools.

use crate::features::csv::engine::transformations as tf;
use polars::prelude::DataFrame;

use super::*;

/// Error envelope for a CSV service failure.
fn service_error(error: crate::features::csv::service::ServiceError) -> serde_json::Value {
    serde_json::json!({
        "success": false,
        "error": error.to_string(),
        "code": error.code(),
    })
}

#[tool_router(router = tool_router_excel_bridge, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Load an A1 range of an Excel worksheet into a CSV session. The first row of the range becomes the header unless header=false. Does not modify the workbook."
    )]
    async fn excel_range_to_session(
        &self,
        Parameters(p): Parameters<ExcelRangeToSessionParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(service_error(e)),
        };
        let header = p.header.unwrap_or(true);
        let (frame, warnings) = match self
            .excel
            .range_to_frame(&p.workbook_id, &p.sheet_name, &p.range, header)
            .await
        {
            Ok(result) => result,
            Err(error) => return Json(error_response(&error, "excel_read_error")),
        };
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(service_error(e));
        }
        let (session_id, newly_created) = match self.session_after_parse(p.session_id).await {
            Ok(session) => session,
            Err(e) => return Json(service_error(e)),
        };
        let rows = frame.height();
        let columns = frame.width();
        let column_names = frame
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>();
        let preview = tf::preview(&frame, 5);
        match self.csv.service.load(&session_id, frame, None).await {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "session_id": session_id,
                "newly_created": newly_created,
                "revision_id": result.revision_id,
                "workbook_id": p.workbook_id,
                "sheet_name": p.sheet_name,
                "range": p.range,
                "rows": rows,
                "columns": columns,
                "column_names": column_names,
                "preview": preview,
                "warnings": warnings,
            })),
            Err(e) => {
                if newly_created {
                    self.csv.sessions.close(&session_id).await;
                }
                Json(service_error(e))
            }
        }
    }

    #[tool(
        description = "Write a CSV session into an Excel worksheet starting at a cell. include_header=true needs a row-1 start cell; the workbook is not saved. Optionally write only the named columns."
    )]
    async fn session_to_excel_range(
        &self,
        Parameters(p): Parameters<SessionToExcelRangeParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(service_error(e)),
        };
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(service_error(e)),
        };
        // Optional column projection, in the requested order.
        let frame = match &p.columns {
            Some(columns) if !columns.is_empty() => {
                match frame.select(columns.iter().map(String::as_str).collect::<Vec<_>>()) {
                    Ok(selected) => selected,
                    Err(error) => {
                        return Json(serde_json::json!({
                            "success": false,
                            "error": format!("column_not_found: {error}"),
                            "code": "column_not_found",
                        }))
                    }
                }
            }
            _ => frame.as_ref().clone(),
        };
        let include_header = p.include_header.unwrap_or(true);
        match self
            .excel
            .write_frame(
                &p.workbook_id,
                &p.sheet_name,
                &p.start_cell,
                &frame,
                include_header,
            )
            .await
        {
            Ok((cells_written, used_range)) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "workbook_id": p.workbook_id,
                "sheet_name": p.sheet_name,
                "start_cell": p.start_cell,
                "rows_written": frame.height() + usize::from(include_header),
                "columns_written": frame.width(),
                "cells_written": cells_written,
                "used_range": used_range,
                "saved": false,
            })),
            Err(error) => Json(error_response(&error, "excel_cell_error")),
        }
    }

    #[tool(
        description = "Stack several worksheets of one workbook into a CSV session by column name. Missing columns become null; dtype mismatches warn unless strict_types=true."
    )]
    async fn combine_excel_sheets(
        &self,
        Parameters(p): Parameters<CombineExcelSheetsParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(service_error(e)),
        };
        if p.sheet_names.is_empty() {
            return Json(serde_json::json!({
                "success": false,
                "error": "invalid_request: sheet_names must not be empty",
                "code": "invalid_request",
            }));
        }
        let mut frames = Vec::with_capacity(p.sheet_names.len());
        for sheet_name in &p.sheet_names {
            match self.excel.sheet_to_frame(&p.workbook_id, sheet_name).await {
                Ok(frame) => frames.push(frame),
                Err(error) => return Json(error_response(&error, "excel_read_error")),
            }
        }
        let sources = p.sheet_names.clone();
        self.concat_into_session(frames, sources, p.session_id, p.strict_types)
            .await
    }

    #[tool(
        description = "Stack the same sheet from several workbook files into a CSV session by column name. Missing columns become null; dtype mismatches warn unless strict_types=true."
    )]
    async fn combine_excel_files(
        &self,
        Parameters(p): Parameters<CombineExcelFilesParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(service_error(e)),
        };
        if p.file_paths.is_empty() {
            return Json(serde_json::json!({
                "success": false,
                "error": "invalid_request: file_paths must not be empty",
                "code": "invalid_request",
            }));
        }
        let mut frames = Vec::with_capacity(p.file_paths.len());
        let mut sources = Vec::with_capacity(p.file_paths.len());
        for file_path in &p.file_paths {
            let path = std::path::Path::new(file_path);
            let snapshot = match self.excel.load(path, self.info.max_file_size_bytes).await {
                Ok(snapshot) => snapshot,
                Err(error) => return Json(error_response(&error, "excel_read_error")),
            };
            let workbook_id = snapshot.workbook_id.clone();
            let sheet_name = match &p.sheet_name {
                Some(name) => name.clone(),
                None => match snapshot.sheets.first() {
                    Some(sheet) => sheet.name.clone(),
                    None => {
                        self.excel.close(&workbook_id).await;
                        return Json(serde_json::json!({
                            "success": false,
                            "error": format!("empty_workbook: {file_path}"),
                            "code": "empty_workbook",
                        }));
                    }
                },
            };
            let frame = self.excel.sheet_to_frame(&workbook_id, &sheet_name).await;
            // The temporary workbook session is only needed to read the frame.
            self.excel.close(&workbook_id).await;
            match frame {
                Ok(frame) => {
                    frames.push(frame);
                    sources.push(format!("{file_path}#{sheet_name}"));
                }
                Err(error) => return Json(error_response(&error, "excel_read_error")),
            }
        }
        self.concat_into_session(frames, sources, p.session_id, p.strict_types)
            .await
    }

    #[tool(
        description = "Split a CSV session into one XLSX file per distinct value of a column. dry_run defaults to true and previews the groups and destinations."
    )]
    async fn split_excel_by_column(
        &self,
        Parameters(p): Parameters<SplitExcelByColumnParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(service_error(e)),
        };
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(service_error(e)),
        };
        let groups = match split_groups(&frame, &p.column) {
            Ok(groups) => groups,
            Err(error) => return Json(error_response(&error, "column_not_found")),
        };
        let pattern = p
            .file_name_pattern
            .clone()
            .unwrap_or_else(|| "{value}.xlsx".to_string());
        let directory = std::path::Path::new(&p.output_dir);
        let mut planned = Vec::with_capacity(groups.len());
        let mut seen = std::collections::HashSet::new();
        for (value, rows) in &groups {
            let file_name = pattern.replace("{value}", &sanitize_file_name(value));
            if !seen.insert(file_name.clone()) {
                return Json(serde_json::json!({
                    "success": false,
                    "error": format!("duplicate_target: {file_name}"),
                    "code": "duplicate_target",
                }));
            }
            planned.push(serde_json::json!({
                "value": value,
                "rows": rows,
                "file_path": directory.join(&file_name).to_string_lossy(),
            }));
        }
        let dry_run = p.dry_run.unwrap_or(true);
        if dry_run {
            return Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "column": p.column,
                "dry_run": true,
                "groups": planned,
                "group_count": planned.len(),
            }));
        }
        if let Err(error) = std::fs::create_dir_all(directory) {
            return Json(serde_json::json!({
                "success": false,
                "error": format!("io_error: {error}"),
                "code": "io_error",
            }));
        }
        let mut written = Vec::with_capacity(groups.len());
        for (value, _) in &groups {
            let file_name = pattern.replace("{value}", &sanitize_file_name(value));
            let path = directory.join(&file_name);
            let group = match filter_by_value(&frame, &p.column, value) {
                Ok(group) => group,
                Err(error) => return Json(service_error(error)),
            };
            match self.csv.service.export_frame_to_excel(&group, &path) {
                Ok(path) => written.push(serde_json::json!({
                    "value": value,
                    "file_path": path.to_string_lossy(),
                    "bytes": std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
                })),
                Err(error) => return Json(service_error(error)),
            }
        }
        Json(serde_json::json!({
            "success": true,
            "session_id": p.session_id,
            "column": p.column,
            "dry_run": false,
            "written": written,
            "file_count": written.len(),
        }))
    }
}

impl FileToolsServer {
    /// Concatenates frames and installs the result in a CSV session.
    async fn concat_into_session(
        &self,
        frames: Vec<DataFrame>,
        sources: Vec<String>,
        session_id: Option<String>,
        strict_types: Option<bool>,
    ) -> Json<serde_json::Value> {
        let (frame, warnings) = match tf::concat_frames(&frames, strict_types.unwrap_or(false)) {
            Ok(result) => result,
            Err(error) => return Json(service_error(error)),
        };
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(service_error(e));
        }
        let (session_id, newly_created) = match self.session_after_parse(session_id).await {
            Ok(session) => session,
            Err(e) => return Json(service_error(e)),
        };
        let rows = frame.height();
        let columns = frame.width();
        let column_names = frame
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>();
        match self.csv.service.load(&session_id, frame, None).await {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "session_id": session_id,
                "newly_created": newly_created,
                "revision_id": result.revision_id,
                "sources": sources,
                "rows": rows,
                "columns": columns,
                "column_names": column_names,
                "warnings": warnings,
            })),
            Err(e) => {
                if newly_created {
                    self.csv.sessions.close(&session_id).await;
                }
                Json(service_error(e))
            }
        }
    }
}

/// Distinct values of `column` with their row counts, in first-seen order.
fn split_groups(frame: &DataFrame, column: &str) -> Result<Vec<(String, usize)>, String> {
    let series = frame
        .column(column)
        .map_err(|error| format!("column_not_found: {column}: {error}"))?;
    let mut order: Vec<String> = Vec::new();
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for value in series.as_materialized_series().iter() {
        let key = crate::shared::polars_json::any_to_json(value).to_string();
        let key = key.trim_matches('"').to_string();
        if !counts.contains_key(&key) {
            order.push(key.clone());
        }
        *counts.entry(key).or_default() += 1;
    }
    Ok(order
        .into_iter()
        .map(|key| {
            let rows = counts[&key];
            (key, rows)
        })
        .collect())
}

/// Rows of `frame` whose `column` equals `value`.
fn filter_by_value(
    frame: &DataFrame,
    column: &str,
    value: &str,
) -> Result<DataFrame, crate::features::csv::service::ServiceError> {
    use polars::prelude::*;

    let series = frame.column(column).map_err(|error| {
        crate::features::csv::service::ServiceError::ColumnNotFound(format!("{column}: {error}"))
    })?;
    let mut mask = Vec::with_capacity(frame.height());
    for cell in series.as_materialized_series().iter() {
        let key = crate::shared::polars_json::any_to_json(cell).to_string();
        mask.push(key.trim_matches('"') == value);
    }
    frame
        .filter(&BooleanChunked::from_slice("mask".into(), &mask))
        .map_err(|error| crate::features::csv::service::ServiceError::Engine(error.to_string()))
}

/// Makes a group value safe to use as a file name.
fn sanitize_file_name(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "empty".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}
