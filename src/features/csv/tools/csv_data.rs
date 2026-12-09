//! csv_data tool group.

use super::loaders::*;
use super::*;

#[tool_router(router = tool_router_csv_data, vis = "pub(crate)")]
impl CsvServer {
    /// Loads a CSV file into a session.
    #[tool(description = "Load a CSV file into a session.")]
    async fn load_csv(&self, Parameters(p): Parameters<LoadCsvParams>) -> Json<serde_json::Value> {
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
                    self.sessions.close(&session_id).await;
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

        match self.service.load(&session_id, frame, None).await {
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
                    self.sessions.close(&session_id).await;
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
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        // A session ID that is given but does not exist must return an error.
        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };

        // Fetch first (bounded by the size ceiling), then parse; only write into
        // the session after both succeed.
        let text = match fetch_url_text(&p.url, self.info.max_file_size_bytes).await {
            Ok(t) => t,
            Err(e) => return Json(err(e)),
        };
        let frame = match read_csv_content(&text, &delimiter, true) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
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
        match self.service.load(&session_id, frame, None).await {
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
                    self.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }

    /// Information about a session.
    #[tool(description = "Get information about a specific session.")]
    async fn get_session_info(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        let frame = match s.frame() {
            Some(f) => f,
            None => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: "no data loaded".to_string(),
                    code: "empty_dataframe".to_string(),
                }));
            }
        };
        let (rows, columns) = frame.shape();
        Json(serde_json::json!(SessionInfoResult {
            success: true,
            session_id: p.session_id,
            rows,
            columns,
            column_names: frame
                .get_column_names()
                .iter()
                .map(|c| c.to_string())
                .collect(),
            file_path: s.state.file_path.clone(),
            revisions: s.history.len(),
            can_undo: s.history.can_undo(),
            can_redo: s.history.can_redo(),
        }))
    }

    #[tool(
        description = "Preview CSV rows with head, tail, pagination, and optional column selection."
    )]
    async fn preview_data(
        &self,
        Parameters(p): Parameters<PreviewDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::preview_data(
            &frame,
            p.columns.as_deref(),
            p.offset.unwrap_or(0),
            p.limit.unwrap_or(20),
            p.head_rows.unwrap_or(5),
            p.tail_rows.unwrap_or(5),
        ) {
            Ok(data) => {
                Json(serde_json::json!({"success": true, "session_id": p.session_id, "data": data}))
            }
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(
        description = "Return column names, Polars dtypes, and observed nullability for a session."
    )]
    async fn get_schema(
        &self,
        Parameters(p): Parameters<GetSchemaParams>,
    ) -> Json<serde_json::Value> {
        match self.service.frame(&p.session_id).await {
            Ok(frame) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "schema": crate::features::csv::analysis::inspection::get_schema(&frame),
            })),
            Err(error) => Json(err(error)),
        }
    }

    #[tool(
        description = "Compute per-column descriptive statistics on the first bounded number of rows."
    )]
    async fn describe_data(
        &self,
        Parameters(p): Parameters<DescribeDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::describe_data(
            &frame,
            p.max_rows.unwrap_or(100_000),
        ) {
            Ok(description) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "description": description,
            })),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(description = "List distinct values and occurrence counts for one column.")]
    async fn get_unique_values(
        &self,
        Parameters(p): Parameters<GetUniqueValuesParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::get_unique_values(
            &frame,
            &p.column,
            p.max_values.unwrap_or(100),
            p.include_frequency.unwrap_or(true),
        ) {
            Ok(values) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "result": values,
            })),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(description = "Compute descriptive statistics for numeric columns.")]
    async fn get_statistics(
        &self,
        Parameters(p): Parameters<GetStatisticsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_statistics(
            &frame,
            p.columns.as_deref(),
            p.include_percentiles,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_statistics")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "statistics": result["statistics"], "columns_analyzed": result["columns_analyzed"], "total_rows": result["total_rows"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Compute descriptive statistics for one column.")]
    async fn get_column_statistics(
        &self,
        Parameters(p): Parameters<GetColumnStatisticsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_column_statistics(&frame, &p.column) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_column_statistics")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "statistics": result["statistics"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Compute Pearson, Spearman, or Kendall tau-b correlations for numeric columns."
    )]
    async fn get_correlation_matrix(
        &self,
        Parameters(p): Parameters<GetCorrelationMatrixParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_correlation_matrix(
            &frame,
            &p.method,
            p.columns.as_deref(),
            p.min_correlation,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_correlation_matrix")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "method": result["method"], "correlation_matrix": result["correlation_matrix"], "high_correlations": result["high_correlations"], "columns_analyzed": result["columns_analyzed"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Count typed values and a distinct null bucket for one column.")]
    async fn get_value_counts(
        &self,
        Parameters(p): Parameters<GetValueCountsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::get_value_counts(
            &frame,
            &p.column,
            p.normalize,
            p.sort,
            p.ascending,
            p.top_n,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "get_value_counts")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "column": result["column"], "value_counts": result["value_counts"], "unique_values": result["unique_values"], "null_count": result["null_count"], "total_count": result["total_count"], "normalized": result["normalized"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Find numeric outliers using the IQR or z-score method.")]
    async fn detect_outliers(
        &self,
        Parameters(p): Parameters<DetectOutliersParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::analytics::detect_outliers(
            &frame,
            p.columns.as_deref(),
            &p.method,
            p.threshold,
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANALYZE", "detect_outliers")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "method": result["method"], "threshold": result["threshold"], "outliers": result["outliers"], "total_outliers": result["total_outliers"], "columns_analyzed": result["columns_analyzed"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Profile nulls, duplicate rows, distinct counts, and common values on a bounded sample."
    )]
    async fn profile_data(
        &self,
        Parameters(p): Parameters<ProfileDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::inspection::profile_data(
            &frame,
            p.max_rows.unwrap_or(100_000),
            p.include_correlations,
            p.include_outliers,
        ) {
            Ok(profile) => {
                self.record_audit(&p.session_id, "PROFILE", "profile_data")
                    .await;
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "profile": profile,
                }))
            }
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(description = "Validate a session against per-column schema rules.")]
    async fn validate_schema(
        &self,
        Parameters(p): Parameters<ValidateSchemaParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::validation::validate_schema(&frame, &p.schema) {
            Ok(result) => {
                self.record_audit(&p.session_id, "VALIDATE", "validate_schema")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "is_valid": result["is_valid"], "summary": result["summary"], "validation_errors": result["validation_errors"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Check data quality using the selected validation rules.")]
    async fn check_data_quality(
        &self,
        Parameters(p): Parameters<CheckDataQualityParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::validation::check_data_quality(
            &frame,
            p.rules.as_deref(),
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "QUALITY_CHECK", "check_data_quality")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "quality_results": result["quality_results"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Find missing, statistical, and unusual-pattern anomalies in selected columns."
    )]
    async fn find_anomalies(
        &self,
        Parameters(p): Parameters<FindAnomaliesParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analysis::validation::find_anomalies(
            &frame,
            p.columns.as_deref(),
            p.sensitivity.unwrap_or(0.95),
            p.methods.as_deref(),
        ) {
            Ok(result) => {
                self.record_audit(&p.session_id, "ANOMALY_DETECTION", "find_anomalies")
                    .await;
                Json(
                    serde_json::json!({"success": true, "session_id": p.session_id, "anomalies": result["anomalies"], "columns_analyzed": result["columns_analyzed"], "methods_used": result["methods_used"], "sensitivity": result["sensitivity"]}),
                )
            }
            Err(error) => Json(validation_error(error)),
        }
    }

    /// Lists open sessions.
    #[tool(description = "List all active sessions.")]
    async fn list_sessions(
        &self,
        Parameters(_): Parameters<EmptyParams>,
    ) -> Json<serde_json::Value> {
        let ids = self.sessions.ids().await;
        Json(serde_json::json!({
            "success": true,
            "sessions": ids,
            "count": ids.len(),
        }))
    }

    /// Closes a session.
    #[tool(description = "Close and clean up a session.")]
    async fn close_session(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let closed = self.sessions.close(&p.session_id).await;
        Json(serde_json::json!({
            "success": closed,
            "session_id": p.session_id,
            "message": if closed { "session closed" } else { "session not found" },
        }))
    }

    /// Compares two sessions by key columns.
    #[tool(
        description = "Compare two CSV sessions by key columns and report added, removed and changed rows."
    )]
    async fn compare_csv_sessions(
        &self,
        Parameters(p): Parameters<CompareSessionsParams>,
    ) -> Json<serde_json::Value> {
        let left = match self.service.frame(&p.left_session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let right = match self.service.frame(&p.right_session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let max_examples = p.max_examples.unwrap_or(100).min(1000);
        let options = CompareOptions {
            keys: &p.keys,
            columns: p.columns.as_deref(),
            max_examples,
        };
        let mut response = match compare_sessions(&left, &right, &options) {
            Ok(value) => value,
            Err(e) => return Json(err(e)),
        };
        self.record_audit(&p.left_session_id, "COMPARE", "compare_csv_sessions")
            .await;
        if p.create_diff_session.unwrap_or(false) {
            let frame = match diff_frame(&left, &right, &options) {
                Ok(frame) => frame,
                Err(e) => return Json(err(e)),
            };
            let session_id = match self.sessions.create().await {
                Ok(id) => id,
                Err(e) => return Json(err(ServiceError::Session(e))),
            };
            match self.service.load(&session_id, frame, None).await {
                Ok(result) => {
                    response["diff_session_id"] = serde_json::json!(session_id);
                    response["diff_revision_id"] = serde_json::json!(result.revision_id);
                }
                Err(e) => {
                    self.sessions.close(&session_id).await;
                    return Json(err(e));
                }
            }
        }
        Json(response)
    }

    /// Loads CSV, TSV, JSON Lines or Parquet into a session.
    #[tool(description = "Load a CSV, TSV, JSON Lines or Parquet file into a session.")]
    async fn load_data_file(
        &self,
        Parameters(p): Parameters<LoadDataFileParams>,
    ) -> Json<serde_json::Value> {
        let format = match resolve_data_format(&p.file_path, p.format.as_deref()) {
            Ok(format) => format,
            Err(e) => return Json(err(e)),
        };
        if let Some(encoding) = p.encoding.as_deref() {
            if !matches!(encoding.to_ascii_lowercase().as_str(), "utf-8" | "utf8") {
                return Json(err(ServiceError::UnsupportedEncoding(encoding.to_string())));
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
        let frame = match read_data_file(&p.file_path, format, p.delimiter.as_deref()) {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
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
                    self.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }
}
