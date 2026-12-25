//! csv_transform aggregate tool group.

use super::*;
use crate::features::csv::engine::transformations as tf;

#[tool_router(router = tool_router_csv_aggregate, vis = "pub(crate)")]
impl FileToolsServer {
    /// Group by and aggregate.
    #[tool(description = "Group data and apply aggregation functions.")]
    async fn group_by_aggregate(
        &self,
        Parameters(p): Parameters<GroupByParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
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

    /// Joins two sessions into a new session.
    #[tool(
        description = "Join two CSV sessions on key columns into a new session (inner, left, full, semi, anti)."
    )]
    async fn join_sessions(
        &self,
        Parameters(p): Parameters<JoinSessionsParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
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
        // Forecast the row count from per-key counts before materialising the
        // join, so a many-to-many join over the limit is rejected up front.
        let estimated = match tf::estimate_join_rows(&left, &right, &how, &p.left_on, &p.right_on) {
            Ok(rows) => rows,
            Err(e) => return Json(err(e)),
        };
        if estimated > max_rows as u64 {
            return Json(err(ServiceError::ResultTooLarge(format!(
                "estimated {estimated} rows > {max_rows}"
            ))));
        }
        if let Some(budget) = self.info.max_memory_bytes {
            let projected = estimated.saturating_mul((left.width() + right.width()) as u64 * 8);
            if projected > budget {
                return Json(err(ServiceError::MemoryBudgetExceeded(format!(
                    "join projected {projected} byte > {budget} byte"
                ))));
            }
        }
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
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        let frame = match self.csv.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let max_columns = p.max_columns.unwrap_or(1_000).min(10_000);
        // Forecast the pivot shape before running it, so too many columns are
        // rejected up front instead of after the pivot work.
        if let Err(e) =
            tf::estimate_pivot_shape(&frame, &p.index, &p.columns, &p.values, max_columns)
        {
            return Json(err(e));
        }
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
