//! csv_history tool group.

use super::*;

#[tool_router(router = tool_router_csv_history, vis = "pub(crate)")]
impl FileToolsServer {
    /// Undo one operation.
    #[tool(description = "Undo the last operation in a session.")]
    async fn undo(&self, Parameters(p): Parameters<SessionIdParams>) -> Json<serde_json::Value> {
        match self.csv.service.undo(&p.session_id).await {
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

    /// Redo one operation.
    #[tool(description = "Redo a previously undone operation.")]
    async fn redo(&self, Parameters(p): Parameters<SessionIdParams>) -> Json<serde_json::Value> {
        match self.csv.service.redo(&p.session_id).await {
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

    /// Revision history of a session.
    #[tool(description = "Get operation history for a session.")]
    async fn get_history(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.csv.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        Json(serde_json::json!(HistoryResult {
            success: true,
            session_id: p.session_id,
            revisions: s.history.list(None),
            audit: s.state.audit_view(),
        }))
    }

    /// Restore the session to a specific revision.
    #[tool(description = "Restore the session to the state after a specific revision.")]
    async fn restore_to_operation(
        &self,
        Parameters(p): Parameters<RestoreParams>,
    ) -> Json<serde_json::Value> {
        match self
            .csv
            .service
            .restore_to_operation(&p.session_id, &p.operation_id)
            .await
        {
            Ok(r) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "revision_id": r.revision_id,
                "rows": r.rows,
                "columns": r.columns,
                "save": save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Clear undo/redo while keeping the current frame.
    #[tool(description = "Clear undo/redo history while keeping the current data.")]
    async fn clear_history(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        match self.csv.service.clear_history(&p.session_id).await {
            Ok(r) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "revision_id": r.revision_id,
                "rows": r.rows,
                "columns": r.columns,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Export the session history to JSON or CSV.
    #[tool(description = "Export the session history to a JSON or CSV file.")]
    async fn export_history(
        &self,
        Parameters(p): Parameters<ExportHistoryParams>,
    ) -> Json<serde_json::Value> {
        let path = std::path::PathBuf::from(&p.file_path);
        match self
            .csv
            .service
            .export_history(&p.session_id, &path, &p.format)
            .await
        {
            Ok(key) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "file_path": key.to_string_lossy(),
                "format": p.format,
            })),
            Err(e) => Json(err(e)),
        }
    }
}
