//! csv_transform SQL tool group: read-only SQL over session snapshots.

use super::*;
use crate::features::csv::engine::sql;
use crate::features::csv::engine::transformations as tf;

#[tool_router(router = tool_router_csv_sql, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Run one read-only SELECT over CSV sessions registered as tables. Supports WHERE, JOIN, GROUP BY, ORDER BY and LIMIT; writes, other tables and unknown functions are rejected. Returns a preview, or a new session when create_session=true."
    )]
    async fn query_sql(
        &self,
        Parameters(p): Parameters<QuerySqlParams>,
    ) -> Json<serde_json::Value> {
        let _permit = match self.heavy_permit().await {
            Ok(permit) => permit,
            Err(e) => return Json(err(e)),
        };
        if p.tables.is_empty() {
            return Json(serde_json::json!({
                "success": false,
                "error": "invalid_sql: tables must not be empty",
                "code": "invalid_sql",
            }));
        }
        // Validate the query before reading any data.
        let aliases = p.tables.keys().cloned().collect::<Vec<_>>();
        if let Err(e) = sql::validate_query(&p.query, &aliases) {
            return Json(err(e));
        }

        // Snapshot every registered table; source sessions are never modified.
        let mut tables = Vec::with_capacity(p.tables.len());
        for (alias, session_id) in &p.tables {
            match self.csv.service.frame(session_id).await {
                Ok(frame) => tables.push((alias.clone(), frame.as_ref().clone())),
                Err(e) => return Json(err(e)),
            }
        }

        let max_rows = p.max_rows.unwrap_or(100_000).clamp(1, 10_000_000);
        let preview_rows = p.preview_rows.unwrap_or(20).clamp(1, 1_000);
        let lazy = match sql::run_query(&tables, &p.query) {
            Ok(lazy) => lazy,
            Err(e) => return Json(err(e)),
        };

        // Collect with a hard row ceiling plus one row to detect truncation.
        let collected = match lazy
            .slice(0, (max_rows + 1) as polars::prelude::IdxSize)
            .collect()
        {
            Ok(frame) => frame,
            Err(error) => {
                return Json(serde_json::json!({
                    "success": false,
                    "error": format!("invalid_sql: {error}"),
                    "code": "invalid_sql",
                }))
            }
        };
        let truncated = collected.height() > max_rows;
        let frame = if truncated {
            collected.slice(0, max_rows)
        } else {
            collected
        };

        let rows = frame.height();
        let columns = frame.width();
        let column_names = frame
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>();
        let preview = tf::preview(&frame, preview_rows);

        // Without create_session the query is read-only: report the preview only.
        if !p.create_session.unwrap_or(false) {
            return Json(serde_json::json!({
                "success": true,
                "tables": p.tables,
                "query": p.query,
                "rows": rows,
                "columns": columns,
                "column_names": column_names,
                "preview": preview,
                "truncated": truncated,
                "created_session": false,
            }));
        }

        // Create a session holding the result.
        if let Err(e) = self.check_session_memory(&frame) {
            return Json(err(e));
        }
        let (session_id, newly_created) = match self.session_after_parse(p.session_id).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        match self.csv.service.load(&session_id, frame, None).await {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "tables": p.tables,
                "query": p.query,
                "session_id": session_id,
                "newly_created": newly_created,
                "revision_id": result.revision_id,
                "rows": rows,
                "columns": columns,
                "column_names": column_names,
                "preview": preview,
                "truncated": truncated,
                "created_session": true,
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
