//! State of one CSV session: DataFrame, revision and unsaved state.

use std::sync::Arc;

use polars::prelude::DataFrame;

use crate::features::csv::autosave::config::AutoSaveConfig;
use crate::features::csv::autosave::scheduler::SharedScheduler;
use crate::features::csv::history::checkpoint::Manifest;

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
        }
    }

    /// Row count and column count of the current frame.
    pub fn shape(&self) -> Option<(usize, usize)> {
        self.current.as_ref().map(|r| r.frame.shape())
    }
}
