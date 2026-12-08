//! State of one CSV session: DataFrame, revision and unsaved state.

use std::collections::VecDeque;
use std::sync::Arc;

use polars::prelude::DataFrame;

use crate::features::csv::autosave::config::AutoSaveConfig;
use crate::features::csv::autosave::scheduler::SharedScheduler;
use crate::features::csv::history::checkpoint::Manifest;

/// Maximum audit entries kept per session. Oldest entries are dropped first.
pub const MAX_AUDIT_ENTRIES: usize = 100;

/// One read-only audit entry. Audit never creates a revision, cuts the redo
/// branch, triggers auto-save or writes a file.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
pub struct AuditEntry {
    /// Monotonic sequence number within the session.
    pub seq: u64,
    /// Operation class, e.g. `ANALYZE`, `PROFILE`, `VALIDATE`.
    pub operation: String,
    /// Tool name and normalized arguments.
    pub details: serde_json::Value,
    /// Wall-clock time in milliseconds since the Unix epoch.
    pub timestamp_ms: u64,
}

/// A consistent revision of the session.
#[derive(Debug, Clone)]
pub struct Revision {
    /// Revision sequence number, monotonically increasing.
    pub seq: u64,
    /// Operation type that created the revision.
    pub operation: String,
    /// Frame after the operation.
    pub frame: Arc<DataFrame>,
}

/// State of one session.
#[derive(Debug)]
pub struct SessionState {
    pub session_id: String,
    /// Write target tied to the session, if any.
    pub file_path: Option<String>,
    /// Current revision.
    pub current: Option<Revision>,
    /// Revision committed but not yet saved successfully.
    pub dirty_revision: Option<u64>,
    /// Auto-save configuration. Off by default.
    pub autosave: AutoSaveConfig,
    /// Periodic auto-save timer.
    pub scheduler: SharedScheduler,
    /// Number of committed revisions, used for backup/version names.
    pub revision_seq: u64,
    /// Manifest for checkpoint persistence.
    pub manifest: Option<Manifest>,
    /// A manifest replacement may have succeeded while its final directory
    /// fsync failed. Mutations must reconcile it before proceeding.
    pub checkpoint_durability_uncertain: bool,
    /// Maximum history size (for retention).
    pub max_history: usize,
    /// Read-only audit trail, newest last, bounded by `MAX_AUDIT_ENTRIES`.
    pub audit: VecDeque<AuditEntry>,
    /// Monotonic audit sequence number.
    pub audit_seq: u64,
}

impl SessionState {
    pub fn new(session_id: impl Into<String>, max_history: usize) -> Self {
        Self {
            session_id: session_id.into(),
            file_path: None,
            current: None,
            dirty_revision: None,
            autosave: AutoSaveConfig::default(),
            scheduler: Arc::new(crate::features::csv::autosave::scheduler::Scheduler::new()),
            revision_seq: 0,
            manifest: None,
            checkpoint_durability_uncertain: false,
            max_history,
            audit: VecDeque::new(),
            audit_seq: 0,
        }
    }

    /// Record a read-only audit entry, dropping the oldest when full.
    pub fn record_audit(&mut self, operation: impl Into<String>, details: serde_json::Value) {
        self.audit_seq += 1;
        let timestamp_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.audit.push_back(AuditEntry {
            seq: self.audit_seq,
            operation: operation.into(),
            details,
            timestamp_ms,
        });
        while self.audit.len() > MAX_AUDIT_ENTRIES {
            self.audit.pop_front();
        }
    }

    /// Audit entries in insertion order.
    pub fn audit_view(&self) -> Vec<AuditEntry> {
        self.audit.iter().cloned().collect()
    }

    /// Row count and column count of the current frame.
    pub fn shape(&self) -> Option<(usize, usize)> {
        self.current.as_ref().map(|r| r.frame.shape())
    }
}
