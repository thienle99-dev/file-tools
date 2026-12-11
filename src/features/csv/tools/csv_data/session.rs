//! csv_data session tool group.

use super::*;

#[tool_router(router = tool_router_csv_session, vis = "pub(crate)")]
impl FileToolsServer {
    /// Information about a session.
    #[tool(description = "Get information about a specific session.")]
    async fn get_session_info(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.csv.sessions.get(&p.session_id).await {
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

    /// Lists open sessions.
    #[tool(description = "List all active sessions.")]
    async fn list_sessions(
        &self,
        Parameters(_): Parameters<EmptyParams>,
    ) -> Json<serde_json::Value> {
        let ids = self.csv.sessions.ids().await;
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
        let closed = self.csv.sessions.close(&p.session_id).await;
        Json(serde_json::json!({
            "success": closed,
            "session_id": p.session_id,
            "message": if closed { "session closed" } else { "session not found" },
        }))
    }
}
