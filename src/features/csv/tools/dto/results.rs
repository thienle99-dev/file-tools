use schemars::JsonSchema;
use serde::Serialize;

/// Common result for a mutation.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MutationResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Save status after a mutation.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveInfo {
    pub success: bool,
    pub dirty: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// Result of `load_csv`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LoadResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    pub column_names: Vec<String>,
    /// First 5 rows.
    pub preview: Vec<serde_json::Value>,
}

/// Session information.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SessionInfoResult {
    pub success: bool,
    pub session_id: String,
    pub rows: usize,
    pub columns: usize,
    pub column_names: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    pub revisions: usize,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Result of `filter_rows`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FilterResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows_before: usize,
    pub rows_after: usize,
    pub rows_filtered: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Result of `group_by_aggregate`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GroupResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: Vec<String>,
    pub data: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Result of `save_csv`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveResult {
    pub success: bool,
    pub session_id: String,
    pub file_path: String,
    pub bytes: u64,
}

/// Result of `get_history`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HistoryResult {
    pub success: bool,
    pub session_id: String,
    pub revisions: Vec<crate::features::csv::history::RevisionView>,
    /// Read-only audit trail, oldest first.
    pub audit: Vec<crate::features::csv::session::state::AuditEntry>,
}

/// Error returned to the client.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ErrorResult {
    pub success: bool,
    pub error: String,
    pub code: String,
}
