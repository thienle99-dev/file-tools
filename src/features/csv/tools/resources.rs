//! csv resources and server metrics tool group.
//!
//! Read-only tools that report measured process memory, per-session data and
//! checkpoint sizes, and per-tool call counters. Estimates are labelled as such:
//! they do not promise an absolute RSS ceiling.

use super::*;
use crate::shared::sys;

/// Checkpoint directory used by the session manager.
const CHECKPOINT_DIR: &str = ".csv_checkpoints";

#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct SessionMemoryRow {
    session_id: String,
    rows: usize,
    columns: usize,
    estimated_bytes: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct ToolMetricRow {
    name: String,
    calls: u64,
    errors: u64,
    total_ms: f64,
    avg_ms: f64,
}

#[tool_router(router = tool_router_csv_resources, vis = "pub(crate)")]
impl FileToolsServer {
    /// Reports process memory and per-session data estimates.
    #[tool(
        description = "Report measured process RSS and estimated DataFrame sizes per session. Estimates do not guarantee an absolute RSS ceiling."
    )]
    async fn get_memory_usage(
        &self,
        Parameters(_): Parameters<EmptyParams>,
    ) -> Json<serde_json::Value> {
        let mut sessions = Vec::new();
        let mut total_estimated = 0usize;
        for id in self.csv.sessions.ids().await {
            let Ok(handle) = self.csv.sessions.get(&id).await else {
                continue;
            };
            let session = handle.read().await;
            let Some(frame) = session
                .state
                .current
                .as_ref()
                .map(|revision| revision.frame.clone())
            else {
                continue;
            };
            let estimated = frame.estimated_size();
            total_estimated = total_estimated.saturating_add(estimated);
            sessions.push(SessionMemoryRow {
                session_id: id,
                rows: frame.height(),
                columns: frame.width(),
                estimated_bytes: estimated,
            });
        }
        Json(serde_json::json!({
            "success": true,
            "rss_bytes": sys::current_rss_bytes(),
            "rss_peak_bytes": sys::peak_rss_bytes(),
            "sessions": sessions,
            "total_estimated_bytes": total_estimated,
            "note": "rss_bytes is the process peak RSS on this platform; DataFrame sizes are estimates and do not guarantee an absolute RSS ceiling.",
        }))
    }

    /// Reports one session's data, history and checkpoint footprint.
    #[tool(
        description = "Report one session's data size, history length and on-disk checkpoint footprint."
    )]
    async fn get_session_resources(
        &self,
        Parameters(p): Parameters<SessionResourcesParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.csv.sessions.get(&p.session_id).await {
            Ok(handle) => handle,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let session = handle.read().await;
        let (rows, columns, estimated) = match session.state.current.as_ref() {
            Some(revision) => (
                revision.frame.height(),
                revision.frame.width(),
                revision.frame.estimated_size(),
            ),
            None => (0, 0, 0),
        };
        // History length is the number of retained revisions; `revision_seq` only
        // tracks checkpoint naming and is not a commit counter.
        let history_entries = session.history.len();
        let current_revision = session.history.current_id().map(str::to_string);
        let (checkpoint_bytes, checkpoint_files) = checkpoint_footprint(&p.session_id);
        Json(serde_json::json!({
            "success": true,
            "session_id": p.session_id,
            "rows": rows,
            "columns": columns,
            "estimated_bytes": estimated,
            "history_entries": history_entries,
            "current_revision": current_revision,
            "checkpoint_bytes": checkpoint_bytes,
            "checkpoint_files": checkpoint_files,
        }))
    }

    /// Reports per-tool call counts, errors and latency.
    #[tool(
        description = "Report per-tool call counts, error counts and latency, plus process uptime."
    )]
    fn get_server_metrics(
        &self,
        Parameters(p): Parameters<ServerMetricsParams>,
    ) -> Json<serde_json::Value> {
        let limit = p.limit.unwrap_or(50).clamp(1, 500);
        let metrics = self
            .registry
            .metrics
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut rows: Vec<ToolMetricRow> = metrics
            .iter()
            .map(|(name, m)| {
                let total_ms = m.total_ns as f64 / 1_000_000.0;
                let avg_ms = if m.calls == 0 {
                    0.0
                } else {
                    total_ms / m.calls as f64
                };
                ToolMetricRow {
                    name: name.clone(),
                    calls: m.calls,
                    errors: m.errors,
                    total_ms,
                    avg_ms,
                }
            })
            .collect();
        rows.sort_by(|a, b| b.calls.cmp(&a.calls).then_with(|| a.name.cmp(&b.name)));
        let total_calls: u64 = rows.iter().map(|row| row.calls).sum();
        let total_errors: u64 = rows.iter().map(|row| row.errors).sum();
        rows.truncate(limit);
        Json(serde_json::json!({
            "success": true,
            "tools": rows,
            "total_calls": total_calls,
            "total_errors": total_errors,
            "uptime_seconds": self.registry.started.elapsed().as_secs(),
        }))
    }
}

/// Sums the checkpoint files that belong to one session in `.csv_checkpoints`.
fn checkpoint_footprint(session_id: &str) -> (u64, usize) {
    let dir = std::path::Path::new(CHECKPOINT_DIR);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut bytes = 0u64;
    let mut files = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(session_id) {
            continue;
        }
        if let Ok(metadata) = entry.metadata() {
            if metadata.is_file() {
                bytes = bytes.saturating_add(metadata.len());
                files += 1;
            }
        }
    }
    (bytes, files)
}
