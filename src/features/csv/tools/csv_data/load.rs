//! csv_data load tool group.

use super::loaders::*;
use super::*;
use crate::features::csv::engine::transformations as tf;

#[tool_router(router = tool_router_csv_load, vis = "pub(crate)")]
impl FileToolsServer {
    /// Loads a CSV file into a session.
    #[tool(description = "Load a CSV file into a session.")]
    async fn load_csv(&self, Parameters(p): Parameters<LoadCsvParams>) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        // Check the size ceiling before parsing.
        match std::fs::metadata(&p.file_path) {
            Ok(m) if m.len() > self.info.max_file_size_bytes => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: format!("file vượt trần {} byte", self.info.max_file_size_bytes),
                    code: "file_too_large".to_string(),
                }));
            }
            Ok(_) => {}
            Err(e) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: e.to_string(),
                    code: "io_error".to_string(),
                }));
            }
        }

        // A supplied ID must exist, while a new slot is reserved only after parse.
        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };

        // Parse first; only write into the session after success.
        let frame = match read_csv_file(&p.file_path, &delimiter) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(err(e));
        }
        let (session_id, newly_created) = match self.session_after_parse(existing_session).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        match self
            .csv
            .service
            .load(&session_id, frame, Some(p.file_path.into()))
            .await
        {
            Ok(r) => Json(serde_json::json!(LoadResult {
                success: true,
                session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                column_names,
                preview,
            })),
            Err(e) => {
                if newly_created {
                    self.csv.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }

    /// Loads CSV from string content.
    #[tool(description = "Load CSV data from string content.")]
    async fn load_csv_from_content(
        &self,
        Parameters(p): Parameters<LoadContentParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        if p.content.len() as u64 > self.info.max_file_size_bytes {
            return Json(serde_json::json!(ErrorResult {
                success: false,
                error: format!("content vượt trần {} byte", self.info.max_file_size_bytes),
                code: "file_too_large".to_string(),
            }));
        }

        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };

        let frame = match read_csv_content(&p.content, &delimiter, p.has_header) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(err(e));
        }
        let (session_id, newly_created) = match self.session_after_parse(existing_session).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        match self.csv.service.load(&session_id, frame, None).await {
            Ok(r) => Json(serde_json::json!(LoadResult {
                success: true,
                session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                column_names,
                preview,
            })),
            Err(e) => {
                if newly_created {
                    self.csv.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }

    /// Loads CSV from a URL.
    #[tool(description = "Load CSV data from a URL.")]
    async fn load_csv_from_url(
        &self,
        Parameters(p): Parameters<LoadUrlParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        // A session ID that is given but does not exist must return an error.
        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };

        // Fetch first (bounded by the size ceiling), then decode and parse; only
        // write into the session after both succeed.
        let encoding = p
            .encoding
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .unwrap_or("utf-8");
        if !is_supported_import_encoding(encoding) {
            return Json(err(ServiceError::UnsupportedEncoding(encoding.to_string())));
        }
        let bytes = match fetch_url_bytes(&p.url, self.info.max_file_size_bytes).await {
            Ok(bytes) => bytes,
            Err(e) => return Json(err(e)),
        };
        let text = match decode_bytes(&bytes, encoding) {
            Ok(text) => text,
            Err(e) => return Json(err(e)),
        };
        let frame = match read_csv_content(&text, &delimiter, true) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(err(e));
        }
        let (session_id, newly_created) = match self.session_after_parse(existing_session).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        // Loading from a URL drops any previous overwrite target (contract §7.10).
        match self.csv.service.load(&session_id, frame, None).await {
            Ok(r) => Json(serde_json::json!({
                "success": true,
                "session_id": session_id,
                "revision_id": r.revision_id,
                "rows": r.rows,
                "columns": r.columns,
                "column_names": column_names,
                "source_url": p.url,
                "preview": preview,
            })),
            Err(e) => {
                if newly_created {
                    self.csv.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }

    /// Loads CSV, TSV, JSON Lines or Parquet into a session.
    #[tool(description = "Load a CSV, TSV, JSON Lines or Parquet file into a session.")]
    async fn load_data_file(
        &self,
        Parameters(p): Parameters<LoadDataFileParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let format = match resolve_data_format(&p.file_path, p.format.as_deref()) {
            Ok(format) => format,
            Err(e) => return Json(err(e)),
        };
        // The encoding parameter only applies to the text formats CSV and TSV.
        let encoding = p
            .encoding
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty());
        if let Some(encoding) = encoding {
            match format {
                DataFormat::Csv | DataFormat::Tsv => {
                    if !is_supported_import_encoding(encoding) {
                        return Json(err(ServiceError::UnsupportedEncoding(encoding.to_string())));
                    }
                }
                DataFormat::Jsonl | DataFormat::Parquet => {
                    return Json(err(ServiceError::UnsupportedEncoding(format!(
                        "encoding does not apply to {format:?}"
                    ))));
                }
            }
        }
        match std::fs::metadata(&p.file_path) {
            Ok(metadata) if metadata.len() > self.info.max_file_size_bytes => {
                return Json(err(ServiceError::FileTooLarge(
                    self.info.max_file_size_bytes,
                )));
            }
            Ok(_) => {}
            Err(e) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: e.to_string(),
                    code: "io_error".to_string(),
                }))
            }
        }
        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };
        let frame = match match (format, encoding) {
            // A non-UTF-8 encoding decodes bytes before parsing; UTF-8 keeps the
            // existing reader path.
            (DataFormat::Csv | DataFormat::Tsv, Some(encoding))
                if normalize_encoding(encoding) != "utf-8"
                    && normalize_encoding(encoding) != "utf8" =>
            {
                let delimiter = p.delimiter.clone().unwrap_or_else(|| {
                    if format == DataFormat::Tsv {
                        "\t".into()
                    } else {
                        ",".into()
                    }
                });
                read_csv_file_with_encoding(
                    &p.file_path,
                    &delimiter,
                    encoding,
                    self.info.max_file_size_bytes,
                    true,
                )
            }
            _ => read_data_file(&p.file_path, format, p.delimiter.as_deref()),
        } {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(err(e));
        }
        let (session_id, newly_created) = match self.session_after_parse(existing_session).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);
        match self
            .csv
            .service
            .load(&session_id, frame, Some(p.file_path.into()))
            .await
        {
            Ok(result) => Json(serde_json::json!(LoadResult {
                success: true,
                session_id,
                revision_id: result.revision_id,
                rows: result.rows,
                columns: result.columns,
                column_names,
                preview,
            })),
            Err(e) => {
                if newly_created {
                    self.csv.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }
}
