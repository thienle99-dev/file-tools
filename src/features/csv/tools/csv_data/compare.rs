//! csv_data compare tool group.

use super::*;
use crate::features::csv::analysis::compare::{compare_sessions, diff_frame, CompareOptions};

#[tool_router(router = tool_router_csv_compare, vis = "pub(crate)")]
impl FileToolsServer {
    /// Compares two sessions by key columns.
    #[tool(
        description = "Compare two CSV sessions by key columns and report added, removed and changed rows."
    )]
    async fn compare_csv_sessions(
        &self,
        Parameters(p): Parameters<CompareSessionsParams>,
    ) -> Json<serde_json::Value> {
        let left = match self.csv.service.frame(&p.left_session_id).await {
            Ok(frame) => frame,
            Err(e) => return Json(err(e)),
        };
        let right = match self.csv.service.frame(&p.right_session_id).await {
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
            let session_id = match self.csv.sessions.create().await {
                Ok(id) => id,
                Err(e) => return Json(err(ServiceError::Session(e))),
            };
            match self.csv.service.load(&session_id, frame, None).await {
                Ok(result) => {
                    response["diff_session_id"] = serde_json::json!(session_id);
                    response["diff_revision_id"] = serde_json::json!(result.revision_id);
                }
                Err(e) => {
                    self.csv.sessions.close(&session_id).await;
                    return Json(err(e));
                }
            }
        }
        Json(response)
    }
}
