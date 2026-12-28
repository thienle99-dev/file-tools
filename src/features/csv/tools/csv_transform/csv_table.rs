//! csv_transform table tool group: concat, unpivot, split, transpose and row CRUD.

use super::*;
use crate::features::csv::engine::transformations as tf;
use polars::prelude::DataFrame;
use std::collections::BTreeMap;

/// Largest number of groups `split_session` will create.
const MAX_SPLIT_GROUPS: usize = 50;

#[tool_router(router = tool_router_csv_table, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Stack several CSV sessions into a new session by column name. Missing columns become null; dtype mismatches warn unless strict_types=true."
    )]
    async fn concat_sessions(
        &self,
        Parameters(p): Parameters<ConcatSessionsParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        if p.session_ids.is_empty() {
            return Json(serde_json::json!({
                "success": false,
                "error": "invalid_request: session_ids must not be empty",
                "code": "invalid_request",
            }));
        }
        let mut frames = Vec::with_capacity(p.session_ids.len());
        for session_id in &p.session_ids {
            match self.csv.service.frame(session_id).await {
                Ok(frame) => frames.push(frame.as_ref().clone()),
                Err(e) => return Json(err(e)),
            }
        }
        let (frame, warnings) = match tf::concat_frames(&frames, p.strict_types.unwrap_or(false)) {
            Ok(result) => result,
            Err(e) => return Json(err(e)),
        };
        self.store_derived_session(frame, warnings, "concat", None)
            .await
    }

    #[tool(
        description = "Unpivot (melt) a session from wide to long into a new session: id columns repeat, a variable column holds the source column name and a value column holds the value."
    )]
    async fn unpivot_table(
        &self,
        Parameters(p): Parameters<UnpivotTableParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let variable_name = p.variable_name.unwrap_or_else(|| "variable".to_string());
        let value_name = p.value_name.unwrap_or_else(|| "value".to_string());
        let (long, warnings) = match tf::unpivot_frame(
            &frame,
            &p.id_columns,
            &p.value_columns,
            &variable_name,
            &value_name,
        ) {
            Ok(result) => result,
            Err(e) => return Json(err(e)),
        };
        self.store_derived_session(long, warnings, "unpivot", Some(p.session_id))
            .await
    }

    #[tool(
        description = "Transpose a session into a new session: rows become columns. keep_names_as names the column that receives the original column names."
    )]
    async fn transpose_data(
        &self,
        Parameters(p): Parameters<TransposeDataParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let transposed = match tf::transpose_frame(&frame, p.keep_names_as.as_deref()) {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        self.store_derived_session(transposed, Vec::new(), "transpose", Some(p.session_id))
            .await
    }

    #[tool(
        description = "Split a session into one new session per distinct value of a column. Returns the new session ids; capped at 50 groups."
    )]
    async fn split_session(
        &self,
        Parameters(p): Parameters<SplitSessionParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let groups = match split_values(&frame, &p.column) {
            Ok(groups) => groups,
            Err(e) => return Json(err(e)),
        };
        if groups.len() > MAX_SPLIT_GROUPS {
            return Json(err(ServiceError::ResultTooLarge(format!(
                "{} groups > {MAX_SPLIT_GROUPS}",
                groups.len()
            ))));
        }
        let mut created = Vec::with_capacity(groups.len());
        for (value, rows) in &groups {
            let part = match tf::filter_rows(
                &frame,
                &[(
                    p.column.clone(),
                    "==".to_string(),
                    Some(serde_json::Value::String(value.clone())),
                )],
                "and",
            ) {
                Ok(part) => part,
                Err(e) => {
                    close_sessions(self, &created).await;
                    return Json(err(e));
                }
            };
            let session_id = match self.csv.sessions.create().await {
                Ok(id) => id,
                Err(e) => {
                    close_sessions(self, &created).await;
                    return Json(err(ServiceError::Session(e)));
                }
            };
            match self.csv.service.load(&session_id, part, None).await {
                Ok(result) => created.push(serde_json::json!({
                    "value": value,
                    "session_id": session_id,
                    "revision_id": result.revision_id,
                    "rows": result.rows,
                })),
                Err(e) => {
                    self.csv.sessions.close(&session_id).await;
                    close_sessions(self, &created).await;
                    return Json(err(e));
                }
            }
            let _ = rows;
        }
        Json(serde_json::json!({
            "success": true,
            "source_session_id": p.session_id,
            "column": p.column,
            "group_count": created.len(),
            "sessions": created,
        }))
    }

    #[tool(description = "Insert rows into a session at the end or at a zero-based position.")]
    async fn insert_rows(
        &self,
        Parameters(p): Parameters<InsertRowsParams>,
    ) -> Json<serde_json::Value> {
        let rows = p.rows.clone();
        let position = p.position;
        let log = crate::features::csv::history::operation::record(
            "insert_rows",
            serde_json::json!({"rows": rows, "position": position}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "insert_rows", log, move |df| {
                tf::insert_rows(df, &rows, position)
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

    #[tool(description = "Delete rows that match every condition.")]
    async fn delete_rows(
        &self,
        Parameters(p): Parameters<DeleteRowsParams>,
    ) -> Json<serde_json::Value> {
        let conditions: Vec<(String, String, Option<serde_json::Value>)> = p
            .conditions
            .iter()
            .map(|c| (c.column.clone(), c.operator.clone(), c.value.clone()))
            .collect();
        let mode = p.mode.clone().unwrap_or_else(|| "and".to_string());
        let log = crate::features::csv::history::operation::record(
            "delete_rows",
            serde_json::json!({"conditions": conditions, "mode": mode}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "delete_rows", log, move |df| {
                tf::delete_rows(df, &conditions, &mode)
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

    #[tool(description = "Set column values on the rows that match every condition.")]
    async fn update_rows(
        &self,
        Parameters(p): Parameters<UpdateRowsParams>,
    ) -> Json<serde_json::Value> {
        let conditions: Vec<(String, String, Option<serde_json::Value>)> = p
            .conditions
            .iter()
            .map(|c| (c.column.clone(), c.operator.clone(), c.value.clone()))
            .collect();
        let mode = p.mode.clone().unwrap_or_else(|| "and".to_string());
        let updates: Vec<(String, serde_json::Value)> = p
            .updates
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let log = crate::features::csv::history::operation::record(
            "update_rows",
            serde_json::json!({"conditions": conditions, "mode": mode, "updates": updates}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "update_rows", log, move |df| {
                tf::update_rows(df, &conditions, &mode, &updates)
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

    #[tool(
        description = "Upsert rows by key: replace the rows whose key matches an incoming row, then append the rest. Null or duplicate incoming keys are rejected."
    )]
    async fn upsert_rows(
        &self,
        Parameters(p): Parameters<UpsertRowsParams>,
    ) -> Json<serde_json::Value> {
        let rows = p.rows.clone();
        let keys = p.key_columns.clone();
        let log = crate::features::csv::history::operation::record(
            "upsert_rows",
            serde_json::json!({"rows": rows, "key_columns": keys}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "upsert_rows", log, move |df| {
                tf::upsert_rows(df, &rows, &keys)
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
}

impl FileToolsServer {
    /// Installs a derived frame in a new (or given) session and reports it.
    async fn store_derived_session(
        &self,
        frame: DataFrame,
        warnings: Vec<String>,
        operation: &str,
        source_session_id: Option<String>,
    ) -> Json<serde_json::Value> {
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(err(e));
        }
        let session_id = match self.csv.sessions.create().await {
            Ok(id) => id,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let rows = frame.height();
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
                "source_session_id": source_session_id,
                "operation": operation,
                "rows": rows,
                "columns": column_names,
                "warnings": warnings,
            })),
            Err(e) => {
                self.csv.sessions.close(&session_id).await;
                Json(err(e))
            }
        }
    }
}

/// Distinct string values of `column` with their row counts, in first-seen order.
fn split_values(frame: &DataFrame, column: &str) -> Result<Vec<(String, usize)>, ServiceError> {
    let series = frame
        .column(column)
        .map_err(|error| ServiceError::ColumnNotFound(format!("{column}: {error}")))?;
    let mut order: Vec<String> = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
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

/// Closes sessions created before a failure so no quota is leaked.
async fn close_sessions(server: &FileToolsServer, created: &[serde_json::Value]) {
    for entry in created {
        if let Some(session_id) = entry["session_id"].as_str() {
            server.csv.sessions.close(session_id).await;
        }
    }
}
