use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `configure_auto_save`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConfigureAutoSaveParams {
    pub session_id: String,
    /// Enable or disable. Off by default for new sessions.
    pub enabled: bool,
    /// `disabled`, `after_operation`, `periodic`, `hybrid`.
    #[serde(default)]
    pub mode: Option<String>,
    /// `overwrite`, `backup`, `versioned`, `custom`.
    #[serde(default)]
    pub strategy: Option<String>,
    /// Interval for periodic/hybrid, in seconds.
    #[serde(default)]
    pub interval_seconds: Option<u64>,
    /// Number of backup/version files to keep.
    #[serde(default)]
    pub max_backups: Option<usize>,
    /// Directory for backup/versioned.
    #[serde(default)]
    pub backup_dir: Option<String>,
    /// Target for the custom strategy.
    #[serde(default)]
    pub custom_path: Option<String>,
}

/// Result of `configure_auto_save` and `get_auto_save_status`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AutoSaveStatusResult {
    pub success: bool,
    pub session_id: String,
    pub enabled: bool,
    pub mode: String,
    pub strategy: String,
    pub interval_seconds: u64,
    pub max_backups: usize,
    pub backup_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_path: Option<String>,
    pub timer_running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty_revision: Option<u64>,
}
