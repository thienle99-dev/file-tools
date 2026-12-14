//! csv_transform rows tool group.

use super::*;
use crate::features::csv::engine::transformations as tf;

#[tool_router(router = tool_router_csv_rows, vis = "pub(crate)")]
impl FileToolsServer {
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
}
