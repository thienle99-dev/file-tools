//! CSV use case: mutation → history → auto-save.
//!
//! Every mutation goes through `commit` to keep revision, history and
//! auto-save consistent. Reads and exports also go through the service to get
//! a consistent revision.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use polars::prelude::DataFrame;

use crate::error::Error;
use crate::features::csv::history::checkpoint as cp;
use crate::features::csv::session::manager::{Session, SessionError, SessionManager};
use crate::shared::file_io::write_coordinator::{
    Fingerprint, OwnerId, WriteCoordinator, WriteTiming,
};

/// CSV service error.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Io(#[from] Error),
    #[error("column_not_found: {0}")]
    ColumnNotFound(String),
    #[error("empty_dataframe")]
    EmptyDataFrame,
    #[error("unsupported_expression: {0}")]
    UnsupportedExpression(String),
    #[error("duplicate_column_names: {0:?}")]
    DuplicateColumnNames(Vec<String>),
    #[error("format_mismatch: {0}")]
    FormatMismatch(String),
    #[error("file_too_large: vượt trần {0} byte")]
    FileTooLarge(u64),
    #[error("checkpoint_durability_uncertain: {0}")]
    CheckpointDurabilityUncertain(String),
    #[error("no_operations_to_undo")]
    NoUndo,
    #[error("no_operations_to_redo")]
    NoRedo,
    #[error("engine: {0}")]
    Engine(String),
}

impl ServiceError {
    /// Stable error code for MCP responses.
    pub fn code(&self) -> &'static str {
        match self {
            ServiceError::Session(SessionError::InvalidSession(_)) => {
                crate::error::codes::INVALID_SESSION
            }
            ServiceError::Session(SessionError::QuotaExceeded(_)) => "session_quota_exceeded",
            ServiceError::Io(e) => e.code(),
            ServiceError::ColumnNotFound(_) => crate::error::codes::COLUMN_NOT_FOUND,
            ServiceError::EmptyDataFrame => crate::error::codes::EMPTY_DATAFRAME,
            ServiceError::UnsupportedExpression(_) => crate::error::codes::UNSUPPORTED_EXPRESSION,
            ServiceError::DuplicateColumnNames(_) => crate::error::codes::DUPLICATE_COLUMN_NAMES,
            ServiceError::FormatMismatch(_) => crate::error::codes::FORMAT_MISMATCH,
            ServiceError::FileTooLarge(_) => "file_too_large",
            ServiceError::CheckpointDurabilityUncertain(_) => "checkpoint_durability_uncertain",
            ServiceError::NoUndo => crate::error::codes::NO_OPERATIONS_TO_UNDO,
            ServiceError::NoRedo => crate::error::codes::NO_OPERATIONS_TO_REDO,
            ServiceError::Engine(_) => "engine_error",
        }
    }
}

/// Result of a committed mutation.
#[derive(Debug, Clone)]
pub struct CommitResult {
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    /// Save status if auto-save is enabled.
    pub save: Option<SaveStatus>,
}

/// Save status after a mutation.
#[derive(Debug, Clone)]
pub struct SaveStatus {
    pub success: bool,
    pub dirty: bool,
    pub error: Option<String>,
    pub code: Option<String>,
    /// Internal timing breakdown; adapters do not expose this to MCP clients.
    pub write_timing: Option<WriteTiming>,
}

/// Internal breakdown for CSV load benchmarks.
#[derive(Debug, Clone, Default)]
pub struct LoadTiming {
    pub session: Duration,
    pub fingerprint: Duration,
}

struct CheckpointSnapshot<'a> {
    seq: u64,
    operation: &'a str,
    revision_id: &'a str,
    dirty_revision: Option<u64>,
    retained_revision_ids: &'a [String],
    reset_history: bool,
    frame: &'a DataFrame,
    parent_revision_id: &'a str,
    persisted_operation: Option<&'a cp::PersistedOperation>,
}

/// Service CSV.
#[derive(Debug)]
pub struct CsvService {
    sessions: Arc<SessionManager>,
    coordinator: Arc<WriteCoordinator>,
}

impl CsvService {
    pub fn new(sessions: Arc<SessionManager>, coordinator: Arc<WriteCoordinator>) -> Self {
        Self {
            sessions,
            coordinator,
        }
    }

    pub fn sessions(&self) -> &Arc<SessionManager> {
        &self.sessions
    }

    /// Load a frame into the session. This is the root revision, not undoable.
    pub async fn load(
        &self,
        session_id: &str,
        frame: DataFrame,
        file_path: Option<PathBuf>,
    ) -> Result<CommitResult, ServiceError> {
        self.load_with_timing(session_id, frame, file_path)
            .await
            .map(|(result, _)| result)
    }

    /// Load CSV into a session and return internal timing breakdown for benchmarks.
    pub async fn load_with_timing(
        &self,
        session_id: &str,
        frame: DataFrame,
        file_path: Option<PathBuf>,
    ) -> Result<(CommitResult, LoadTiming), ServiceError> {
        self.load_with_timing_and_fingerprint(session_id, frame, file_path, None)
            .await
    }

    /// Load using a fingerprint already computed while checking a read cache.
    pub(crate) async fn load_with_timing_and_fingerprint(
        &self,
        session_id: &str,
        frame: DataFrame,
        file_path: Option<PathBuf>,
        known_fingerprint: Option<Fingerprint>,
    ) -> Result<(CommitResult, LoadTiming), ServiceError> {
        let started = Instant::now();
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        let frame = Arc::new(frame);
        let (rows, columns) = frame.shape();
        let mut history =
            crate::features::csv::history::History::new(session_id, session.state.max_history);
        let revision_id = session.history.next_revision_id();
        let retained_revision_ids = vec![revision_id.clone()];
        self.persist_checkpoint(
            &mut session,
            CheckpointSnapshot {
                seq: 0,
                operation: "load",
                revision_id: &revision_id,
                dirty_revision: None,
                retained_revision_ids: &retained_revision_ids,
                reset_history: true,
                frame: &frame,
                parent_revision_id: "",
                persisted_operation: None,
            },
        )?;
        history.push_with_id(revision_id.clone(), "load", frame.clone());
        session.history = history;
        session.state.revision_seq = 0;
        session.state.dirty_revision = None;
        session.state.current = Some(crate::features::csv::session::state::Revision {
            seq: 0,
            operation: "load".to_string(),
            frame: frame.clone(),
        });
        session.state.file_path = file_path.as_ref().map(|p| p.to_string_lossy().to_string());
        let session_time = started.elapsed();

        // Record the source file fingerprint to detect external modification.
        let fingerprint_started = Instant::now();
        if let Some(path) = &file_path {
            if let Some(fingerprint) = known_fingerprint {
                self.coordinator
                    .remember_with_fingerprint(path, fingerprint);
            } else {
                let _ = self.coordinator.remember(path);
            }
        }
        let timing = LoadTiming {
            session: session_time,
            fingerprint: fingerprint_started.elapsed(),
        };

        Ok((
            CommitResult {
                revision_id,
                rows,
                columns,
                save: None,
            },
            timing,
        ))
    }

    /// Commit a mutation: update the frame, record the revision, then auto-save.
    ///
    /// `apply` takes the current frame and returns a new frame. If `apply`
    /// fails, the frame and history stay unchanged.
    pub async fn commit<F>(
        &self,
        session_id: &str,
        operation: &str,
        apply: F,
    ) -> Result<CommitResult, ServiceError>
    where
        F: FnOnce(&DataFrame) -> Result<DataFrame, ServiceError> + Send + 'static,
    {
        self.commit_inner(session_id, operation, None, apply).await
    }

    /// Commit a mutation with the normalized arguments needed for deterministic
    /// restart replay. `commit` remains available for internal/test operations
    /// that are persisted as full checkpoints.
    pub async fn commit_with_log<F>(
        &self,
        session_id: &str,
        operation: &str,
        persisted_operation: cp::PersistedOperation,
        apply: F,
    ) -> Result<CommitResult, ServiceError>
    where
        F: FnOnce(&DataFrame) -> Result<DataFrame, ServiceError> + Send + 'static,
    {
        self.commit_inner(session_id, operation, Some(persisted_operation), apply)
            .await
    }

    async fn commit_inner<F>(
        &self,
        session_id: &str,
        operation: &str,
        persisted_operation: Option<cp::PersistedOperation>,
        apply: F,
    ) -> Result<CommitResult, ServiceError>
    where
        F: FnOnce(&DataFrame) -> Result<DataFrame, ServiceError> + Send + 'static,
    {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        let current = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        // Polars transformations are synchronous and may be CPU-heavy. Keep
        // the session mutation lock held, but run the work on Tokio's blocking
        // pool so it does not occupy an async executor worker.
        let next = tokio::task::spawn_blocking(move || apply(&current))
            .await
            .map_err(|error| ServiceError::Engine(format!("mutation_worker_failed: {error}")))??;
        let frame = Arc::new(next);
        let (rows, columns) = frame.shape();

        let next_seq = session.state.revision_seq + 1;
        let revision_id = session.history.next_revision_id();
        let parent_revision_id = session.history.current_id().unwrap_or_default().to_string();
        let mut retained_ids = session.history.current_branch_ids();
        retained_ids.push(revision_id.clone());
        if retained_ids.len() > session.state.max_history {
            retained_ids.drain(..retained_ids.len() - session.state.max_history);
        }
        self.persist_checkpoint(
            &mut session,
            CheckpointSnapshot {
                seq: next_seq,
                operation,
                revision_id: &revision_id,
                dirty_revision: Some(next_seq),
                retained_revision_ids: &retained_ids,
                reset_history: false,
                frame: &frame,
                parent_revision_id: &parent_revision_id,
                persisted_operation: persisted_operation.as_ref(),
            },
        )?;
        session
            .history
            .push_with_id(revision_id.clone(), operation, frame.clone());
        session.state.revision_seq = next_seq;
        session.state.dirty_revision = Some(next_seq);
        session.state.current = Some(crate::features::csv::session::state::Revision {
            seq: session.state.revision_seq,
            operation: operation.to_string(),
            frame: frame.clone(),
        });

        // Auto-save runs AFTER the revision is committed.
        let save = self.autosave_after_commit(&mut session).await;

        Ok(CommitResult {
            revision_id,
            rows,
            columns,
            save,
        })
    }

    /// Save the current frame if auto-save is enabled for after-operation mode.
    ///
    /// A save failure does not corrupt the committed mutation; it returns a
    /// status so the caller can report the revision as dirty.
    async fn autosave_after_commit(&self, session: &mut Session) -> Option<SaveStatus> {
        if !session.state.autosave.saves_after_operation() {
            return None;
        }
        let frame = session.frame()?;
        let seq = session.state.revision_seq;
        let source = session.state.file_path.clone().map(PathBuf::from);
        let target =
            session
                .state
                .autosave
                .target_for(&session.state.session_id, source.as_deref(), seq)?;
        let owner = OwnerId::csv_session(&session.state.session_id);

        // Ensure the backup directory exists before writing.
        let _ = std::fs::create_dir_all(&session.state.autosave.backup_dir);

        let mut status = match self.write_frame(&target, &owner, &frame) {
            Ok((_, write_timing)) => {
                session.state.dirty_revision = None;
                // Enforce retention for backup/versioned strategies.
                let _ = session.state.autosave.prune_backups(
                    &session.state.session_id,
                    session.state.autosave.max_backups,
                );
                SaveStatus {
                    success: true,
                    dirty: false,
                    error: None,
                    code: None,
                    write_timing: Some(write_timing),
                }
            }
            Err(e) => {
                session.state.dirty_revision = Some(seq);
                SaveStatus {
                    success: false,
                    dirty: true,
                    error: Some(e.to_string()),
                    code: Some(e.code().to_string()),
                    write_timing: None,
                }
            }
        };
        if let Err(error) = self.persist_manifest_state(session) {
            status.success = false;
            status.dirty = true;
            status.error = Some(format!("checkpoint_state_persist_failed: {error}"));
            status.code = Some("checkpoint_persist_failed".to_string());
        }
        Some(status)
    }

    /// Persist a revision artifact, then atomically replace its manifest. Full
    /// IPC checkpoints are written every `CHECKPOINT_INTERVAL`; intervening
    /// edits write normalized operation records that replay from their parent.
    fn persist_checkpoint(
        &self,
        session: &mut Session,
        snapshot: CheckpointSnapshot<'_>,
    ) -> Result<(), ServiceError> {
        let checkpoint_dir = PathBuf::from(".csv_checkpoints");
        let session_id = session.state.session_id.clone();

        // Build or load the manifest.
        let mut manifest =
            cp::load_or_create_manifest(&checkpoint_dir, &session_id, session.state.max_history);
        if snapshot.reset_history {
            manifest.revision_seq = 0;
            manifest.checkpoints.clear();
            manifest.operation_logs.clear();
        }

        let checkpoint_due = snapshot.reset_history
            || snapshot.persisted_operation.is_none()
            || snapshot.seq % cp::CHECKPOINT_INTERVAL == 0;
        if checkpoint_due {
            let entry = cp::write_checkpoint_artifact(
                &checkpoint_dir,
                &session_id,
                snapshot.seq,
                snapshot.operation,
                snapshot.revision_id,
                snapshot.frame,
            )
            .map_err(|e| ServiceError::Engine(format!("checkpoint_persist_failed: {e}")))?;
            manifest.operation_logs.remove(&snapshot.seq);
            manifest.checkpoints.insert(snapshot.seq, entry);
        } else {
            let payload = snapshot
                .persisted_operation
                .ok_or_else(|| ServiceError::Engine("operation_log_payload_missing".to_string()))?;
            let entry = cp::write_operation_log_artifact(
                &checkpoint_dir,
                &session_id,
                snapshot.seq,
                snapshot.operation,
                snapshot.revision_id,
                snapshot.parent_revision_id,
                payload,
            )
            .map_err(|e| ServiceError::Engine(format!("operation_log_persist_failed: {e}")))?;
            manifest.checkpoints.remove(&snapshot.seq);
            manifest.operation_logs.insert(snapshot.seq, entry);
        }

        manifest.retained_revision_ids = snapshot.retained_revision_ids.to_vec();
        // Retain every visible revision and the parent chain back to its nearest
        // full checkpoint. That checkpoint is the replay anchor for the oldest
        // retained operation, even when it is no longer exposed to undo.
        let mut needed = std::collections::HashSet::new();
        for visible_id in &manifest.retained_revision_ids {
            let mut id = visible_id.as_str();
            loop {
                if !needed.insert(id.to_string()) {
                    break;
                }
                if manifest
                    .checkpoints
                    .values()
                    .any(|entry| entry.revision_id == id)
                {
                    break;
                }
                let parent = manifest
                    .operation_logs
                    .values()
                    .find(|entry| entry.revision_id == id)
                    .map(|entry| entry.parent_revision_id.as_str())
                    .filter(|parent| !parent.is_empty())
                    .ok_or_else(|| {
                        ServiceError::Engine(format!("operation_log_parent_missing: {id}"))
                    })?;
                id = parent;
            }
        }
        manifest
            .checkpoints
            .retain(|_, entry| needed.contains(&entry.revision_id));
        manifest
            .operation_logs
            .retain(|_, entry| needed.contains(&entry.revision_id));

        manifest.current_seq = snapshot.seq;
        manifest.revision_seq = manifest.revision_seq.max(snapshot.seq);
        manifest.dirty_revision = snapshot.dirty_revision;
        let manifest_path = checkpoint_dir.join(format!("{session_id}.manifest.json"));
        if let Err(error) = cp::write_manifest(&manifest_path, &manifest) {
            let visible_manifest = cp::read_manifest(&manifest_path);
            let new_revision_is_visible = visible_manifest.as_ref().is_some_and(|visible| {
                visible.current_seq == snapshot.seq
                    && (visible
                        .checkpoints
                        .get(&snapshot.seq)
                        .is_some_and(|entry| entry.revision_id == snapshot.revision_id)
                        || visible
                            .operation_logs
                            .get(&snapshot.seq)
                            .is_some_and(|entry| entry.revision_id == snapshot.revision_id))
            });
            if visible_manifest.is_none() || new_revision_is_visible {
                session.state.checkpoint_durability_uncertain = true;
                return Err(ServiceError::CheckpointDurabilityUncertain(format!(
                    "manifest replace/sync failed: {error}"
                )));
            }
            return Err(ServiceError::Engine(format!(
                "checkpoint_manifest_commit_failed: {error}"
            )));
        }
        session.state.manifest = Some(manifest.clone());
        if let Ok(_removed) = cp::cleanup_unreferenced_checkpoint_files(&checkpoint_dir, &manifest)
        {
            // Cleanup follows the commit point. A cleanup error must not make a
            // committed mutation appear to have failed.
        }
        Ok(())
    }

    /// Re-read and re-sync an uncertain manifest before allowing the next
    /// state-changing operation. The visible manifest is authoritative once
    /// its referenced history is validated and the directory sync succeeds.
    fn reconcile_checkpoint_durability(&self, session: &mut Session) -> Result<(), ServiceError> {
        if !session.state.checkpoint_durability_uncertain {
            return Ok(());
        }
        let dir = PathBuf::from(".csv_checkpoints");
        let path = dir.join(format!("{}.manifest.json", session.state.session_id));
        let manifest = cp::read_manifest(&path).ok_or_else(|| {
            ServiceError::CheckpointDurabilityUncertain(
                "manifest missing or invalid during reconciliation".to_string(),
            )
        })?;
        let (history, frame, operation) = cp::build_history_from_manifest(
            &dir,
            &session.state.session_id,
            session.state.max_history,
            manifest.clone(),
        )
        .ok_or_else(|| {
            ServiceError::CheckpointDurabilityUncertain(
                "manifest references incomplete history during reconciliation".to_string(),
            )
        })?;
        cp::write_manifest(&path, &manifest).map_err(|error| {
            ServiceError::CheckpointDurabilityUncertain(format!(
                "manifest durability could not be confirmed: {error}"
            ))
        })?;

        let revision_seq = manifest
            .checkpoints
            .keys()
            .chain(manifest.operation_logs.keys())
            .copied()
            .max()
            .unwrap_or(manifest.current_seq)
            .max(manifest.revision_seq);
        session.history = history;
        session.state.revision_seq = revision_seq;
        session.state.dirty_revision = manifest.dirty_revision;
        session.state.current = Some(crate::features::csv::session::state::Revision {
            seq: manifest.current_seq,
            operation,
            frame: Arc::new(frame),
        });
        session.state.manifest = Some(manifest);
        session.state.checkpoint_durability_uncertain = false;
        Ok(())
    }

    fn persist_manifest_state(&self, session: &mut Session) -> Result<(), ServiceError> {
        let Some(manifest) = session.state.manifest.as_mut() else {
            return Ok(());
        };
        manifest.dirty_revision = session.state.dirty_revision;
        let path = PathBuf::from(".csv_checkpoints")
            .join(format!("{}.manifest.json", manifest.session_id));
        if let Err(error) = cp::write_manifest(&path, manifest) {
            session.state.checkpoint_durability_uncertain = true;
            return Err(ServiceError::CheckpointDurabilityUncertain(format!(
                "checkpoint state sync failed: {error}"
            )));
        }
        Ok(())
    }

    fn persist_history_cursor(
        &self,
        session: &mut Session,
        revision_id: &str,
    ) -> Result<(), ServiceError> {
        let Some(manifest) = session.state.manifest.as_mut() else {
            return Err(ServiceError::Engine(
                "checkpoint_manifest_missing".to_string(),
            ));
        };
        let seq = manifest
            .checkpoints
            .iter()
            .find(|(_, entry)| entry.revision_id == revision_id)
            .map(|(seq, _)| *seq)
            .or_else(|| {
                manifest
                    .operation_logs
                    .iter()
                    .find(|(_, entry)| entry.revision_id == revision_id)
                    .map(|(seq, _)| *seq)
            });
        let Some(seq) = seq else {
            return Err(ServiceError::Engine(format!(
                "checkpoint_revision_missing: {revision_id}"
            )));
        };
        manifest.current_seq = seq;
        manifest.dirty_revision = Some(seq);
        session.state.dirty_revision = Some(seq);
        let path = PathBuf::from(".csv_checkpoints")
            .join(format!("{}.manifest.json", manifest.session_id));
        if let Err(error) = cp::write_manifest(&path, manifest) {
            session.state.checkpoint_durability_uncertain = true;
            return Err(ServiceError::CheckpointDurabilityUncertain(format!(
                "checkpoint cursor sync failed: {error}"
            )));
        }
        Ok(())
    }

    /// Write a frame to the target via the write coordinator.
    fn write_frame(
        &self,
        target: &std::path::Path,
        owner: &OwnerId,
        frame: &Arc<DataFrame>,
    ) -> Result<(PathBuf, WriteTiming), ServiceError> {
        let (key, timing) = self
            .coordinator
            .write_profiled(target, owner, false, |file| {
                use polars::prelude::SerWriter;

                let mut clone = (**frame).clone();
                polars::prelude::CsvWriter::new(file)
                    .include_header(true)
                    .finish(&mut clone)
                    .map_err(std::io::Error::other)
            })?;
        Ok((key, timing))
    }

    /// Read the session's current frame.
    pub async fn frame(&self, session_id: &str) -> Result<Arc<DataFrame>, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let session = handle.read().await;
        session.frame().ok_or(ServiceError::EmptyDataFrame)
    }

    /// Undo one step.
    pub async fn undo(&self, session_id: &str) -> Result<CommitResult, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        let target_id = session
            .history
            .undo_target_id()
            .ok_or(ServiceError::NoUndo)?
            .to_string();
        self.persist_history_cursor(&mut session, &target_id)?;
        let step = session.history.undo().ok_or(ServiceError::NoUndo)?;
        let (rows, columns) = step.frame.shape();
        session.state.current = Some(crate::features::csv::session::state::Revision {
            seq: session.state.revision_seq,
            operation: step.operation,
            frame: step.frame,
        });
        let save = self.autosave_after_commit(&mut session).await;
        Ok(CommitResult {
            revision_id: step.revision_id,
            rows,
            columns,
            save,
        })
    }

    /// Redo one step.
    pub async fn redo(&self, session_id: &str) -> Result<CommitResult, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        let target_id = session
            .history
            .redo_target_id()
            .ok_or(ServiceError::NoRedo)?
            .to_string();
        self.persist_history_cursor(&mut session, &target_id)?;
        let step = session.history.redo().ok_or(ServiceError::NoRedo)?;
        let (rows, columns) = step.frame.shape();
        session.state.current = Some(crate::features::csv::session::state::Revision {
            seq: session.state.revision_seq,
            operation: step.operation,
            frame: step.frame,
        });
        let save = self.autosave_after_commit(&mut session).await;
        Ok(CommitResult {
            revision_id: step.revision_id,
            rows,
            columns,
            save,
        })
    }

    /// Periodic save for periodic/hybrid mode.
    ///
    /// Only saves when there is a dirty revision or the frame changed since the last save.
    pub async fn periodic_save(
        &self,
        session_id: &str,
    ) -> Result<Option<SaveStatus>, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        if !session.state.autosave.saves_periodically() {
            return Ok(None);
        }
        let frame = match session.frame() {
            Some(f) => f,
            None => return Ok(None),
        };
        let seq = session.state.revision_seq;
        let source = session.state.file_path.clone().map(PathBuf::from);
        let target = match session.state.autosave.target_for(
            &session.state.session_id,
            source.as_deref(),
            seq,
        ) {
            Some(t) => t,
            None => return Ok(None),
        };
        let owner = OwnerId::csv_session(&session.state.session_id);

        let status = match self.write_frame(&target, &owner, &frame) {
            Ok((_, write_timing)) => {
                session.state.dirty_revision = None;
                SaveStatus {
                    success: true,
                    dirty: false,
                    error: None,
                    code: None,
                    write_timing: Some(write_timing),
                }
            }
            Err(e) => {
                session.state.dirty_revision = Some(seq);
                SaveStatus {
                    success: false,
                    dirty: true,
                    error: Some(e.to_string()),
                    code: Some(e.code().to_string()),
                    write_timing: None,
                }
            }
        };
        self.persist_manifest_state(&mut session)?;
        Ok(Some(status))
    }

    /// Manual save triggered by the client. Saves regardless of the auto-save
    /// mode, using the configured strategy target. Returns the target path and
    /// save status.
    pub async fn manual_save(
        &self,
        session_id: &str,
    ) -> Result<(PathBuf, SaveStatus), ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        let frame = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let seq = session.state.revision_seq;
        let source = session.state.file_path.clone().map(PathBuf::from);
        let target = session
            .state
            .autosave
            .target_for(&session.state.session_id, source.as_deref(), seq)
            .ok_or_else(|| ServiceError::Engine("no_save_target".into()))?;
        let owner = OwnerId::csv_session(&session.state.session_id);

        let status = match self.write_frame(&target, &owner, &frame) {
            Ok((key, write_timing)) => {
                session.state.dirty_revision = None;
                self.persist_manifest_state(&mut session)?;
                return Ok((
                    key,
                    SaveStatus {
                        success: true,
                        dirty: false,
                        error: None,
                        code: None,
                        write_timing: Some(write_timing),
                    },
                ));
            }
            Err(e) => {
                session.state.dirty_revision = Some(seq);
                SaveStatus {
                    success: false,
                    dirty: true,
                    error: Some(e.to_string()),
                    code: Some(e.code().to_string()),
                    write_timing: None,
                }
            }
        };
        self.persist_manifest_state(&mut session)?;
        Ok((target, status))
    }

    /// Write the current frame to a file via the write coordinator.
    pub async fn save(
        &self,
        session_id: &str,
        path: &std::path::Path,
    ) -> Result<PathBuf, ServiceError> {
        self.save_with_timing(session_id, path)
            .await
            .map(|(path, _)| path)
    }

    /// Save the current frame and return the breakdown for benchmarking.
    pub async fn save_with_timing(
        &self,
        session_id: &str,
        path: &std::path::Path,
    ) -> Result<(PathBuf, WriteTiming), ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let session = handle.read().await;
        let frame = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let owner = OwnerId::csv_session(session_id);
        self.write_frame(path, &owner, &frame)
    }

    /// Export the current frame to `path` in `format` (`csv`, `tsv`, `json`,
    /// `html`, `markdown`, `parquet`).
    ///
    /// `F` operation: writes through the shared write coordinator. An unsupported
    /// format is rejected before any file is touched.
    pub async fn export(
        &self,
        session_id: &str,
        path: &std::path::Path,
        format: &str,
    ) -> Result<PathBuf, ServiceError> {
        self.export_with_encoding(session_id, path, format, "utf-8")
            .await
    }

    /// Export text-delimited data using UTF-8 or one of the supported UTF-16
    /// byte orders. Non-delimited formats accept UTF-8 only.
    pub async fn export_with_encoding(
        &self,
        session_id: &str,
        path: &std::path::Path,
        format: &str,
        encoding: &str,
    ) -> Result<PathBuf, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let session = handle.read().await;
        let frame = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let owner = OwnerId::csv_session(session_id);

        // Validate the format before acquiring the write.
        let fmt = format.to_ascii_lowercase();
        let encoding = encoding.trim().to_ascii_lowercase().replace('_', "-");
        let utf16 = match encoding.as_str() {
            "utf-8" | "utf8" => None,
            "utf-16" if matches!(fmt.as_str(), "csv" | "tsv") => {
                Some(if cfg!(target_endian = "little") {
                    Utf16Endian::Little
                } else {
                    Utf16Endian::Big
                })
            }
            "utf-16-le" if matches!(fmt.as_str(), "csv" | "tsv") => Some(Utf16Endian::Little),
            "utf-16-be" if matches!(fmt.as_str(), "csv" | "tsv") => Some(Utf16Endian::Big),
            "utf-16" | "utf-16-le" | "utf-16-be" if fmt == "excel" => {
                return Err(ServiceError::FormatMismatch(format!(
                    "encoding: {encoding}"
                )))
            }
            _ => {
                return Err(ServiceError::FormatMismatch(format!(
                    "encoding: {encoding}"
                )))
            }
        };
        if !matches!(
            fmt.as_str(),
            "csv" | "tsv" | "json" | "excel" | "html" | "markdown" | "parquet"
        ) {
            return Err(ServiceError::FormatMismatch(format.to_string()));
        }

        // A same-session export may reuse the source's write ownership. Keep
        // its delimited file format intact when the destination resolves to
        // the loaded source path; other formats must use a separate target.
        if let Some(source) = session.state.file_path.as_deref() {
            let source =
                crate::shared::file_io::atomic_write::normalize(std::path::Path::new(source));
            let destination = crate::shared::file_io::atomic_write::normalize(path);
            if source == destination {
                let expected = if std::path::Path::new(&source)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("tsv"))
                {
                    "tsv"
                } else {
                    "csv"
                };
                if fmt != expected {
                    return Err(ServiceError::FormatMismatch(format!(
                        "source_format_mismatch: expected {expected}, got {fmt}"
                    )));
                }
            }
        }

        let (key, _timing) = self
            .coordinator
            .write_profiled(path, &owner, true, |file| {
                use polars::prelude::SerWriter;
                use std::io::Write;
                let mut clone = (*frame).clone();
                match fmt.as_str() {
                    "csv" | "tsv" => {
                        let separator = if fmt == "tsv" { b'\t' } else { b',' };
                        if let Some(endian) = utf16 {
                            let mut writer =
                                Utf16CsvWriter::new(file, endian, encoding == "utf-16")?;
                            polars::prelude::CsvWriter::new(&mut writer)
                                .with_separator(separator)
                                .include_header(true)
                                .finish(&mut clone)
                                .map_err(std::io::Error::other)?;
                            writer.finish()
                        } else {
                            polars::prelude::CsvWriter::new(file)
                                .with_separator(separator)
                                .include_header(true)
                                .finish(&mut clone)
                                .map_err(std::io::Error::other)
                        }
                    }
                    "json" => polars::prelude::JsonWriter::new(file)
                        .with_json_format(polars::prelude::JsonFormat::Json)
                        .finish(&mut clone)
                        .map_err(std::io::Error::other),
                    "parquet" => polars::prelude::ParquetWriter::new(file)
                        .finish(&mut clone)
                        .map(|_| ())
                        .map_err(std::io::Error::other),
                    "excel" => write_excel(&clone, file),
                    "html" => {
                        let text = render_html(&clone);
                        file.write_all(text.as_bytes())
                            .map_err(std::io::Error::other)
                    }
                    "markdown" => {
                        let text = render_markdown(&clone);
                        file.write_all(text.as_bytes())
                            .map_err(std::io::Error::other)
                    }
                    _ => unreachable!("format validated above"),
                }
            })?;
        Ok(key)
    }

    /// Restore the session to the state after the revision `operation_id`.
    ///
    /// `U` operation: does not create a revision, does not cut the redo branch.
    pub async fn restore_to_operation(
        &self,
        session_id: &str,
        operation_id: &str,
    ) -> Result<CommitResult, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        if !session.history.contains_revision(operation_id) {
            return Err(ServiceError::Engine(format!(
                "operation_not_found: {operation_id}"
            )));
        }
        self.persist_history_cursor(&mut session, operation_id)?;
        let step = session
            .history
            .restore(operation_id)
            .ok_or_else(|| ServiceError::Engine(format!("operation_not_found: {operation_id}")))?;
        let (rows, columns) = step.frame.shape();
        session.state.current = Some(crate::features::csv::session::state::Revision {
            seq: session.state.revision_seq,
            operation: step.operation,
            frame: step.frame,
        });
        let save = self.autosave_after_commit(&mut session).await;
        Ok(CommitResult {
            revision_id: step.revision_id,
            rows,
            columns,
            save,
        })
    }

    /// Clear undo/redo while keeping the current frame as the anchor for the next
    /// edit. `F` operation: does not create a revision.
    pub async fn clear_history(&self, session_id: &str) -> Result<CommitResult, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        self.reconcile_checkpoint_durability(&mut session)?;

        let frame = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let next_seq = session.state.revision_seq + 1;
        let dirty_revision = session.state.dirty_revision;
        let baseline_id = session.history.next_revision_id();
        let retained_revision_ids = vec![baseline_id.clone()];
        self.persist_checkpoint(
            &mut session,
            CheckpointSnapshot {
                seq: next_seq,
                operation: "clear_baseline",
                revision_id: &baseline_id,
                dirty_revision,
                retained_revision_ids: &retained_revision_ids,
                reset_history: false,
                frame: &frame,
                parent_revision_id: "",
                persisted_operation: None,
            },
        )?;
        let anchor = session
            .history
            .clear()
            .ok_or(ServiceError::EmptyDataFrame)?;
        session.state.revision_seq = next_seq;
        session.state.current = Some(crate::features::csv::session::state::Revision {
            seq: next_seq,
            operation: "clear_baseline".to_string(),
            frame: anchor.clone(),
        });
        let (rows, columns) = anchor.shape();
        let revision_id = session
            .history
            .current_id()
            .map(|s| s.to_string())
            .unwrap_or_default();
        Ok(CommitResult {
            revision_id,
            rows,
            columns,
            save: None,
        })
    }

    /// Export the session history as JSON or CSV to `path`.
    ///
    /// `F` operation: writes through the shared write coordinator.
    pub async fn export_history(
        &self,
        session_id: &str,
        path: &std::path::Path,
        format: &str,
    ) -> Result<PathBuf, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let session = handle.read().await;
        let revisions = session.history.list(None);
        let owner = OwnerId::csv_session(session_id);

        let content = match format {
            "json" => serde_json::to_string_pretty(&revisions)
                .map_err(|e| ServiceError::Engine(e.to_string()))?,
            "csv" => {
                let mut out = String::from("id,operation,index,is_current\n");
                for r in &revisions {
                    out.push_str(&format!(
                        "{},{},{},{}\n",
                        r.id, r.operation, r.index, r.is_current
                    ));
                }
                out
            }
            other => {
                return Err(ServiceError::Engine(format!(
                    "unsupported_history_format: {other}"
                )));
            }
        };

        let (key, _timing) = self
            .coordinator
            .write_profiled(path, &owner, true, |file| {
                use std::io::Write;
                file.write_all(content.as_bytes())
                    .map_err(std::io::Error::other)
            })?;
        Ok(key)
    }
}

/// Escape a string for HTML text content.
fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Render a cell as plain text (null → empty string).
fn cell_text(col: &polars::prelude::Column, i: usize) -> String {
    use polars::prelude::AnyValue;
    match col.get(i).unwrap_or(AnyValue::Null) {
        AnyValue::Null => String::new(),
        v => format!("{v}"),
    }
}

#[derive(Clone, Copy)]
enum Utf16Endian {
    Little,
    Big,
}

/// Converts the UTF-8 chunks emitted by Polars into UTF-16 without buffering
/// the full export. `utf-16` adds a BOM; explicit endian labels do not.
struct Utf16CsvWriter<'a, W: std::io::Write> {
    inner: &'a mut W,
    endian: Utf16Endian,
    pending: Vec<u8>,
}

impl<'a, W: std::io::Write> Utf16CsvWriter<'a, W> {
    fn new(inner: &'a mut W, endian: Utf16Endian, bom: bool) -> std::io::Result<Self> {
        if bom {
            inner.write_all(match endian {
                Utf16Endian::Little => &[0xff, 0xfe],
                Utf16Endian::Big => &[0xfe, 0xff],
            })?;
        }
        Ok(Self {
            inner,
            endian,
            pending: Vec::with_capacity(4),
        })
    }

    fn finish(self) -> std::io::Result<()> {
        if !self.pending.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "incomplete UTF-8 sequence in delimited export",
            ));
        }
        self.inner.flush()
    }
}

impl<W: std::io::Write> std::io::Write for Utf16CsvWriter<'_, W> {
    fn write(&mut self, input: &[u8]) -> std::io::Result<usize> {
        let mut bytes = std::mem::take(&mut self.pending);
        bytes.extend_from_slice(input);
        let mut pending = Vec::new();
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(error) if error.error_len().is_none() => {
                let valid = error.valid_up_to();
                pending = bytes.split_off(valid);
                std::str::from_utf8(&bytes).map_err(std::io::Error::other)?
            }
            Err(error) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
        };

        let mut encoded = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            let bytes = match self.endian {
                Utf16Endian::Little => unit.to_le_bytes(),
                Utf16Endian::Big => unit.to_be_bytes(),
            };
            encoded.extend_from_slice(&bytes);
        }
        self.inner.write_all(&encoded)?;
        self.pending = pending;
        Ok(input.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Write a DataFrame into an XLSX workbook using row-major writes so the
/// workbook can keep its constant-memory mode enabled.
fn write_excel(frame: &DataFrame, file: &mut std::fs::File) -> std::io::Result<()> {
    use polars::prelude::AnyValue;
    use rust_xlsxwriter::Workbook;

    const EXACT_INTEGER_LIMIT: u64 = 9_007_199_254_740_992;

    validate_excel_dimensions(frame.height(), frame.width())?;

    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();

    for (col_index, column) in frame.columns().iter().enumerate() {
        worksheet
            .write_string(0, col_index as u16, column.name().as_str())
            .map_err(std::io::Error::other)?;
    }

    for row_index in 0..frame.height() {
        let excel_row = (row_index + 1) as u32;
        for (col_index, column) in frame.columns().iter().enumerate() {
            let excel_col = col_index as u16;
            let value = column.get(row_index).map_err(std::io::Error::other)?;
            match value {
                AnyValue::Null => {}
                AnyValue::Boolean(value) => {
                    worksheet
                        .write_boolean(excel_row, excel_col, value)
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::UInt8(value) => {
                    worksheet
                        .write_number(excel_row, excel_col, f64::from(value))
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::UInt16(value) => {
                    worksheet
                        .write_number(excel_row, excel_col, f64::from(value))
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::UInt32(value) => {
                    worksheet
                        .write_number(excel_row, excel_col, f64::from(value))
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::UInt64(value) if value <= EXACT_INTEGER_LIMIT => {
                    worksheet
                        .write_number(excel_row, excel_col, value as f64)
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Int8(value) => {
                    worksheet
                        .write_number(excel_row, excel_col, f64::from(value))
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Int16(value) => {
                    worksheet
                        .write_number(excel_row, excel_col, f64::from(value))
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Int32(value) => {
                    worksheet
                        .write_number(excel_row, excel_col, f64::from(value))
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Int64(value) if value.unsigned_abs() <= EXACT_INTEGER_LIMIT => {
                    worksheet
                        .write_number(excel_row, excel_col, value as f64)
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Float32(value) if value.is_finite() => {
                    worksheet
                        .write_number(excel_row, excel_col, f64::from(value))
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Float64(value) if value.is_finite() => {
                    worksheet
                        .write_number(excel_row, excel_col, value)
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::String(value) => {
                    worksheet
                        .write_string(excel_row, excel_col, value)
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::StringOwned(value) => {
                    worksheet
                        .write_string(excel_row, excel_col, value.as_str())
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::UInt64(value) => {
                    worksheet
                        .write_string(excel_row, excel_col, value.to_string())
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Int64(value) => {
                    worksheet
                        .write_string(excel_row, excel_col, value.to_string())
                        .map_err(std::io::Error::other)?;
                }
                AnyValue::Float32(_) | AnyValue::Float64(_) => {}
                other => {
                    worksheet
                        .write_string(excel_row, excel_col, other.str_value().as_ref())
                        .map_err(std::io::Error::other)?;
                }
            };
        }
    }

    workbook.save_to_writer(file).map_err(std::io::Error::other)
}

fn validate_excel_dimensions(rows: usize, columns: usize) -> std::io::Result<()> {
    const MAX_ROWS_WITH_HEADER: usize = 1_048_575;
    const MAX_COLUMNS: usize = 16_384;

    if rows > MAX_ROWS_WITH_HEADER || columns > MAX_COLUMNS {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Excel worksheet limit exceeded: {rows} rows, {columns} columns"),
        ));
    }
    Ok(())
}

/// Render a frame as a standalone HTML table.
fn render_html(df: &DataFrame) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>CSV export</title></head><body>\n<table border=\"1\">\n<thead><tr>",
    );
    for c in df.columns() {
        out.push_str(&format!("<th>{}</th>", html_escape(c.name().as_str())));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for i in 0..df.height() {
        out.push_str("<tr>");
        for c in df.columns() {
            out.push_str(&format!("<td>{}</td>", html_escape(&cell_text(c, i))));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n</body></html>\n");
    out
}

/// Escape a string for a Markdown table cell (pipes and newlines).
fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// Render a frame as a GitHub-flavored Markdown table.
fn render_markdown(df: &DataFrame) -> String {
    let mut out = String::new();
    // Header row.
    out.push('|');
    for c in df.columns() {
        out.push_str(&format!(" {} |", md_escape(c.name().as_str())));
    }
    out.push('\n');
    // Separator row.
    out.push('|');
    for _ in df.columns() {
        out.push_str(" --- |");
    }
    out.push('\n');
    // Body rows.
    for i in 0..df.height() {
        out.push('|');
        for c in df.columns() {
            out.push_str(&format!(" {} |", md_escape(&cell_text(c, i))));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::csv::session::manager::SessionManager;
    use polars::prelude::*;

    fn service() -> (CsvService, Arc<SessionManager>) {
        let coord = Arc::new(WriteCoordinator::new());
        let sessions = Arc::new(SessionManager::new(10, 60, 100, coord.clone()));
        (CsvService::new(sessions.clone(), coord), sessions)
    }

    fn frame(vals: &[i64]) -> DataFrame {
        df!("a" => vals.to_vec()).unwrap()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn slow_mutation_does_not_block_other_session_on_async_executor() {
        let (service, sessions) = service();
        let service = Arc::new(service);
        let slow_id = sessions.create().await.unwrap();
        let fast_id = sessions.create().await.unwrap();
        service.load(&slow_id, frame(&[1]), None).await.unwrap();
        service.load(&fast_id, frame(&[2]), None).await.unwrap();

        let slow_service = service.clone();
        let slow = tokio::spawn(async move {
            slow_service
                .commit(&slow_id, "slow", move |current| {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    Ok(current.clone())
                })
                .await
        });

        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let fast_commit = tokio::time::timeout(
            std::time::Duration::from_millis(300),
            service.commit(&fast_id, "fast", |current| Ok(current.clone())),
        )
        .await;
        assert!(
            fast_commit.is_ok(),
            "another session should progress while Polars work blocks"
        );
        fast_commit.unwrap().unwrap();
        slow.await.unwrap().unwrap();
    }

    #[test]
    fn utf16_writer_handles_utf8_sequences_split_across_chunks() {
        use std::io::Write;

        let text = "Hà Nội 🐈";
        let source = text.as_bytes();
        let mut output = Vec::new();
        let mut writer = Utf16CsvWriter::new(&mut output, Utf16Endian::Little, false).unwrap();
        writer.write_all(&source[..2]).unwrap();
        writer.write_all(&source[2..7]).unwrap();
        writer.write_all(&source[7..]).unwrap();
        writer.finish().unwrap();

        let units: Vec<u16> = output
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), text);
    }

    #[tokio::test]
    async fn export_csv_supports_utf16_endians_and_bom_contract() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        let data = df!("city" => ["Hà Nội 🐈"]).unwrap();
        svc.load(&id, data, None).await.unwrap();
        let dir = tempfile::tempdir().unwrap();

        for (encoding, endian, bom) in [
            ("utf-16-le", Utf16Endian::Little, false),
            ("utf-16-be", Utf16Endian::Big, false),
            (
                "utf-16",
                if cfg!(target_endian = "little") {
                    Utf16Endian::Little
                } else {
                    Utf16Endian::Big
                },
                true,
            ),
        ] {
            let path = dir.path().join(format!("{encoding}.csv"));
            svc.export_with_encoding(&id, &path, "csv", encoding)
                .await
                .unwrap();
            let bytes = std::fs::read(path).unwrap();
            let payload = if bom {
                if matches!(endian, Utf16Endian::Little) {
                    assert!(bytes.starts_with(&[0xff, 0xfe]));
                } else {
                    assert!(bytes.starts_with(&[0xfe, 0xff]));
                }
                &bytes[2..]
            } else {
                assert!(!bytes.starts_with(&[0xff, 0xfe]) && !bytes.starts_with(&[0xfe, 0xff]));
                &bytes[..]
            };
            let units: Vec<u16> = payload
                .chunks_exact(2)
                .map(|chunk| match endian {
                    Utf16Endian::Little => u16::from_le_bytes([chunk[0], chunk[1]]),
                    Utf16Endian::Big => u16::from_be_bytes([chunk[0], chunk[1]]),
                })
                .collect();
            assert!(String::from_utf16(&units).unwrap().contains("Hà Nội 🐈"));
        }

        let json_path = dir.path().join("unsupported-encoding.json");
        assert!(svc
            .export_with_encoding(&id, &json_path, "json", "utf-16-le")
            .await
            .is_err());
        assert!(!json_path.exists());
    }

    #[test]
    fn excel_export_preserves_common_cell_types_and_nulls() {
        use std::io::{Read, Seek, SeekFrom};

        let frame = df!(
            "integer" => [42i64, 9_007_199_254_740_993i64],
            "float" => [1.5f64, f64::INFINITY],
            "boolean" => [true, false],
            "text" => ["alpha", "beta"],
            "nullable" => [Some(7i64), None]
        )
        .unwrap();
        let mut file = tempfile::tempfile().unwrap();
        write_excel(&frame, &mut file).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();

        let mut archive = ::zip::ZipArchive::new(file).unwrap();
        let mut worksheet = String::new();
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut worksheet)
            .unwrap();
        let mut strings = String::new();
        if let Ok(mut shared_strings) = archive.by_name("xl/sharedStrings.xml") {
            shared_strings.read_to_string(&mut strings).unwrap();
        }
        let contents = format!("{worksheet}{strings}");

        assert!(worksheet.contains("<v>42</v>"));
        assert!(worksheet.contains("<v>1.5</v>"));
        assert!(
            worksheet.contains("t=\"b\""),
            "boolean cell should retain boolean type"
        );
        assert!(contents.contains("alpha") && contents.contains("beta"));
        assert!(contents.contains("9007199254740993"));
        assert!(
            !worksheet.contains("r=\"B3\""),
            "infinity should become an empty cell"
        );
        assert!(
            !worksheet.contains("r=\"E3\""),
            "null should become an empty cell"
        );
    }

    #[test]
    fn excel_export_checks_worksheet_bounds_without_allocating_large_frames() {
        assert!(validate_excel_dimensions(1_048_575, 16_384).is_ok());
        assert!(validate_excel_dimensions(1_048_576, 1).is_err());
        assert!(validate_excel_dimensions(1, 16_385).is_err());
    }

    /// Giữ dòng có `a > threshold`, dùng mask boolean của cột.
    fn gt_filter(df: &DataFrame, threshold: i64) -> Result<DataFrame, ServiceError> {
        let ca = df
            .column("a")
            .map_err(|_| ServiceError::ColumnNotFound("a".into()))?
            .i64()
            .map_err(|e| ServiceError::Engine(e.to_string()))?;
        let mask = ca.gt(threshold);
        df.filter(&mask)
            .map_err(|e| ServiceError::Engine(e.to_string()))
    }

    #[tokio::test]
    async fn load_then_commit_creates_revisions() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3]), None).await.unwrap();

        let r = svc
            .commit(&id, "filter", |df| gt_filter(df, 1))
            .await
            .unwrap();
        assert_eq!(r.rows, 2);
    }

    #[tokio::test]
    async fn uncertain_manifest_is_reconciled_before_another_mutation() {
        let (svc, sessions) = service();
        let id = sessions.create().await.unwrap();
        let loaded = svc.load(&id, frame(&[1]), None).await.unwrap();
        let original = svc.frame(&id).await.unwrap();
        let increment = |df: &DataFrame, by: i64| {
            let values: Vec<i64> = df
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .into_no_null_iter()
                .map(|value| value + by)
                .collect();
            let mut next = df.clone();
            next.with_column(Series::new("a".into(), values).into())
                .unwrap();
            Ok(next)
        };
        svc.commit(&id, "add_ten", move |df| increment(df, 10))
            .await
            .unwrap();

        // Simulate RAM still holding the prior revision after a manifest
        // replacement became visible but its directory sync returned an error.
        let handle = sessions.get(&id).await.unwrap();
        {
            let mut session = handle.write().await;
            let mut old_history =
                crate::features::csv::history::History::new(&id, session.state.max_history);
            old_history.push_with_id(loaded.revision_id, "load", original.clone());
            session.history = old_history;
            session.state.revision_seq = 0;
            session.state.current = Some(crate::features::csv::session::state::Revision {
                seq: 0,
                operation: "load".into(),
                frame: original,
            });
            session.state.checkpoint_durability_uncertain = true;
        }

        svc.commit(&id, "add_one", move |df| increment(df, 1))
            .await
            .unwrap();
        assert_eq!(
            svc.frame(&id)
                .await
                .unwrap()
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .get(0),
            Some(12),
            "the next mutation must start from the visible committed frame"
        );
        let session = handle.read().await;
        assert!(!session.state.checkpoint_durability_uncertain);
        assert_eq!(session.history.len(), 3);
    }

    #[tokio::test]
    async fn undo_restores_exactly_one_step() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3, 4]), None).await.unwrap();
        svc.commit(&id, "filter", |df| gt_filter(df, 1))
            .await
            .unwrap();
        svc.commit(&id, "filter", |df| gt_filter(df, 2))
            .await
            .unwrap();

        let r = svc.undo(&id).await.unwrap();
        assert_eq!(r.rows, 3, "undo một bước phải về 3 dòng");
        let r = svc.undo(&id).await.unwrap();
        assert_eq!(r.rows, 4, "undo hai bước phải về 4 dòng");
    }

    #[tokio::test]
    async fn failed_apply_keeps_frame_and_history() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3]), None).await.unwrap();

        let err = svc
            .commit(&id, "bad", |_| {
                Err(ServiceError::ColumnNotFound("x".into()))
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), crate::error::codes::COLUMN_NOT_FOUND);

        let f = svc.frame(&id).await.unwrap();
        assert_eq!(f.height(), 3, "bảng phải giữ nguyên khi apply lỗi");
    }

    #[tokio::test]
    async fn save_writes_csv() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2]), None).await.unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.csv");
        svc.save(&id, &path).await.unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("a"), "phải có header: {text}");
        assert!(text.contains('1') && text.contains('2'));
    }

    #[test]
    fn render_html_escapes_and_tabulates() {
        let df = df!("a" => [1i64, 2], "b" => ["<x>", "y"]).unwrap();
        let html = render_html(&df);
        assert!(html.contains("<table"), "phải có table");
        assert!(html.contains("<th>a</th>") && html.contains("<th>b</th>"));
        assert!(html.contains("&lt;x&gt;"), "phải escape HTML: {html}");
    }

    #[test]
    fn render_markdown_has_header_and_separator() {
        let df = df!("a" => [1i64, 2], "b" => ["x|y", "z"]).unwrap();
        let md = render_markdown(&df);
        let lines: Vec<&str> = md.lines().collect();
        assert_eq!(lines[0], "| a | b |");
        assert_eq!(lines[1], "| --- | --- |");
        assert!(md.contains("x\\|y"), "phải escape pipe: {md}");
    }

    #[tokio::test]
    async fn export_html_and_markdown_write_files() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2]), None).await.unwrap();
        let dir = tempfile::tempdir().unwrap();

        let html = dir.path().join("out.html");
        svc.export(&id, &html, "html").await.unwrap();
        assert!(std::fs::read_to_string(&html).unwrap().contains("<table"));

        let md = dir.path().join("out.md");
        svc.export(&id, &md, "markdown").await.unwrap();
        assert!(std::fs::read_to_string(&md).unwrap().contains("| a |"));
    }
}
