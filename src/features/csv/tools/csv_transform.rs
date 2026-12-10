//! csv_transform tool group.

use super::*;
use crate::features::csv::engine::transformations as tf;

#[tool_router(router = tool_router_csv_transform, vis = "pub(crate)")]
impl FileToolsServer {
    /// Filters rows by conditions.
    #[tool(description = "Filter rows based on conditions.")]
    async fn filter_rows(
        &self,
        Parameters(p): Parameters<FilterRowsParams>,
    ) -> Json<serde_json::Value> {
        let before = match self.csv.service.frame(&p.session_id).await {
            Ok(f) => f.height(),
            Err(e) => return Json(err(e)),
        };
        let conditions: Vec<(String, String, Option<serde_json::Value>)> = p
            .conditions
            .iter()
            .map(|c| (c.column.clone(), c.operator.clone(), c.value.clone()))
            .collect();
        let mode = p.mode.clone();
        let log = crate::features::csv::history::operation::record(
            "filter",
            serde_json::json!({"conditions": conditions, "mode": mode}),
        );

        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "filter", log, move |df| {
                tf::filter_rows(df, &conditions, &mode)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(FilterResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows_before: before,
                rows_after: r.rows,
                rows_filtered: before.saturating_sub(r.rows),
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Sort multiple columns.
    #[tool(description = "Sort data by columns.")]
    async fn sort_data(
        &self,
        Parameters(p): Parameters<SortDataParams>,
    ) -> Json<serde_json::Value> {
        let specs: Vec<(String, bool)> = p
            .columns
            .iter()
            .map(|s| (s.column.clone(), s.ascending))
            .collect();
        let log = crate::features::csv::history::operation::record(
            "sort",
            serde_json::json!({"specs": specs}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "sort", log, move |df| {
                tf::sort_data(df, &specs)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Selects columns.
    #[tool(description = "Select specific columns from the dataframe.")]
    async fn select_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "select",
            serde_json::json!({"columns": cols}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "select", log, move |df| {
                tf::select_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Renames columns.
    #[tool(description = "Rename columns in the dataframe.")]
    async fn rename_columns(
        &self,
        Parameters(p): Parameters<RenameColumnsParams>,
    ) -> Json<serde_json::Value> {
        let mapping = p.mapping.clone();
        let log = crate::features::csv::history::operation::record(
            "rename",
            serde_json::json!({"mapping": mapping}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "rename", log, move |df| {
                tf::rename_columns(df, &mapping)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Removes columns.
    #[tool(description = "Remove columns from the dataframe.")]
    async fn remove_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "remove_column",
            serde_json::json!({"columns": cols}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "remove_column", log, move |df| {
                tf::remove_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Adds a constant column or one from a formula.
    #[tool(description = "Add a new column to the dataframe.")]
    async fn add_column(
        &self,
        Parameters(p): Parameters<AddColumnParams>,
    ) -> Json<serde_json::Value> {
        // A formula is parsed against the closed grammar and compiled to a Polars
        // expression before the mutation runs.
        if let Some(formula) = &p.formula {
            let frame = match self.csv.service.frame(&p.session_id).await {
                Ok(f) => f,
                Err(e) => return Json(err(e)),
            };
            let columns: Vec<String> = frame
                .get_column_names()
                .iter()
                .map(|c| c.to_string())
                .collect();
            let expr =
                match crate::features::csv::engine::expressions::compile_formula(formula, &columns)
                {
                    Ok(e) => e,
                    Err(e) => {
                        return Json(serde_json::json!(ErrorResult {
                            success: false,
                            error: e.to_string(),
                            code: crate::error::codes::UNSUPPORTED_EXPRESSION.to_string(),
                        }));
                    }
                };
            let name = p.name.clone();
            let log = crate::features::csv::history::operation::record(
                "add_column",
                serde_json::json!({"column": name, "formula": formula}),
            );
            return match self
                .csv
                .service
                .commit_with_log(&p.session_id, "add_column", log, move |df| {
                    tf::add_formula_column(df, &name, expr)
                })
                .await
            {
                Ok(r) => Json(serde_json::json!(MutationResult {
                    success: true,
                    session_id: p.session_id,
                    revision_id: r.revision_id,
                    rows: r.rows,
                    columns: r.columns,
                    save: save_info(r.save),
                })),
                Err(e) => Json(err(e)),
            };
        }

        let name = p.name.clone();
        let value = p.value.clone().unwrap_or(serde_json::Value::Null);
        let log = crate::features::csv::history::operation::record(
            "add_column",
            serde_json::json!({"column": name, "value": value}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "add_column", log, move |df| {
                tf::add_constant_column(df, &name, &value)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Group by and aggregate.
    #[tool(description = "Group data and apply aggregation functions.")]
    async fn group_by_aggregate(
        &self,
        Parameters(p): Parameters<GroupByParams>,
    ) -> Json<serde_json::Value> {
        let group_by = p.group_by.clone();
        let aggs = p.aggregations.clone();
        let log = crate::features::csv::history::operation::record(
            "group_by",
            serde_json::json!({"group_by": group_by, "aggregations": aggs}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "group_by", log, move |df| {
                tf::group_by_aggregate(df, &group_by, &aggs)
            })
            .await
        {
            Ok(r) => {
                let frame = match self.csv.service.frame(&p.session_id).await {
                    Ok(f) => f,
                    Err(e) => return Json(err(e)),
                };
                Json(serde_json::json!(GroupResult {
                    success: true,
                    session_id: p.session_id,
                    revision_id: r.revision_id,
                    rows: r.rows,
                    columns: frame
                        .get_column_names()
                        .iter()
                        .map(|c| c.to_string())
                        .collect(),
                    data: tf::preview(&frame, 100),
                    save: save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Change a column's data type.
    #[tool(description = "Change the data type of a column.")]
    async fn change_column_type(
        &self,
        Parameters(p): Parameters<ChangeColumnTypeParams>,
    ) -> Json<serde_json::Value> {
        let column = p.column.clone();
        let dtype = p.dtype.clone();
        let errors = p.errors.clone();
        let log = crate::features::csv::history::operation::record(
            "change_type",
            serde_json::json!({"column": column, "dtype": dtype, "errors": errors}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "change_type", log, move |df| {
                let (out, change) = tf::change_column_type(df, &column, &dtype, &errors)?;
                *info_c.lock().unwrap() = Some(change);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let change = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("change info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "column": p.column,
                    "original_type": change.original_type,
                    "new_type": change.new_type,
                    "null_count_before": change.null_count_before,
                    "null_count_after": change.null_count_after,
                    "conversion_errors": change.conversion_errors,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Fill or remove missing values.
    #[tool(description = "Fill or remove missing values in a session.")]
    async fn fill_missing_values(
        &self,
        Parameters(p): Parameters<FillMissingParams>,
    ) -> Json<serde_json::Value> {
        let strategy = p.strategy.clone();
        let value = p.value.clone();
        let columns = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "fill_missing",
            serde_json::json!({"strategy": strategy, "value": value, "columns": columns}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "fill_missing", log, move |df| {
                let (out, fill) =
                    tf::fill_missing_values(df, &strategy, value.as_ref(), columns.as_deref())?;
                *info_c.lock().unwrap() = Some(fill);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let fill = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("fill info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "strategy": p.strategy,
                    "rows_before": fill.rows_before,
                    "rows_after": fill.rows_after,
                    "null_counts_before": fill.null_counts_before,
                    "null_counts_after": fill.null_counts_after,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Remove duplicate rows.
    #[tool(description = "Remove duplicate rows from a session.")]
    async fn remove_duplicates(
        &self,
        Parameters(p): Parameters<RemoveDuplicatesParams>,
    ) -> Json<serde_json::Value> {
        let subset = p.subset.clone();
        let keep = p.keep.clone();
        let log = crate::features::csv::history::operation::record(
            "remove_duplicates",
            serde_json::json!({"subset": subset, "keep": keep}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "remove_duplicates", log, move |df| {
                let (out, dedup) = tf::remove_duplicates(df, subset.as_deref(), &keep)?;
                *info_c.lock().unwrap() = Some(dedup);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let dedup = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("dedup info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "rows_before": dedup.rows_before,
                    "rows_after": dedup.rows_after,
                    "duplicates_removed": dedup.rows_before.saturating_sub(dedup.rows_after),
                    "subset": p.subset,
                    "keep": p.keep,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Update values in a column.
    #[tool(description = "Update values in a specific column.")]
    async fn update_column(
        &self,
        Parameters(p): Parameters<UpdateColumnParams>,
    ) -> Json<serde_json::Value> {
        let column = p.column.clone();
        let operation = p.operation.clone();
        let value = p.value.clone();
        let pattern = p.pattern.clone();
        let replacement = p.replacement.clone();
        let log = crate::features::csv::history::operation::record(
            "update_column",
            serde_json::json!({"column": column, "operation": operation, "value": value, "pattern": pattern, "replacement": replacement}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "update_column", log, move |df| {
                let (out, update) = tf::update_column(
                    df,
                    &column,
                    &operation,
                    value.as_ref(),
                    pattern.as_deref(),
                    replacement.as_deref(),
                )?;
                *info_c.lock().unwrap() = Some(update);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let update = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("update info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "column": p.column,
                    "operation": p.operation,
                    "original_sample": update.original_sample,
                    "updated_sample": update.updated_sample,
                    "rows_updated": update.rows_updated,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Joins two sessions into a new session.
    #[tool(
        description = "Join two CSV sessions on key columns into a new session (inner, left, full, semi, anti)."
    )]
    async fn join_sessions(
        &self,
        Parameters(p): Parameters<JoinSessionsParams>,
    ) -> Json<serde_json::Value> {
        let left = match self.csv.service.frame(&p.left_session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let right = match self.csv.service.frame(&p.right_session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let how = p.how.clone().unwrap_or_else(|| "inner".to_string());
        let suffix = p.suffix.clone().unwrap_or_else(|| "_right".to_string());
        let max_rows = p.max_rows.unwrap_or(1_000_000).min(10_000_000);
        let frame = match tf::join_frames(
            &left,
            &right,
            &how,
            &p.left_on,
            &p.right_on,
            &suffix,
            max_rows,
        ) {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let mut warnings: Vec<String> = Vec::new();
        if frame.height() > left.height() + right.height() {
            warnings.push("row_count_grew: duplicate keys expanded the join".to_string());
        }
        let session_id = match self.csv.sessions.create().await {
            Ok(id) => id,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect();
        match self.csv.service.load(&session_id, frame, None).await {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "session_id": session_id,
                "revision_id": result.revision_id,
                "rows": result.rows,
                "columns": column_names,
                "how": how,
                "warnings": warnings,
            })),
            Err(e) => {
                self.csv.sessions.close(&session_id).await;
                Json(err(e))
            }
        }
    }

    /// Pivots one session into a new session.
    #[tool(description = "Pivot a CSV session from long to wide format into a new session.")]
    async fn pivot_table(
        &self,
        Parameters(p): Parameters<PivotTableParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let max_columns = p.max_columns.unwrap_or(1_000).min(10_000);
        let pivoted = match tf::pivot_frame(
            &frame,
            &p.index,
            &p.columns,
            &p.values,
            &p.aggregation,
            max_columns,
        ) {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let session_id = match self.csv.sessions.create().await {
            Ok(id) => id,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let column_names: Vec<String> = pivoted
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect();
        match self.csv.service.load(&session_id, pivoted, None).await {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "session_id": session_id,
                "revision_id": result.revision_id,
                "rows": result.rows,
                "columns": column_names,
                "aggregation": p.aggregation,
            })),
            Err(e) => {
                self.csv.sessions.close(&session_id).await;
                Json(err(e))
            }
        }
    }
}
