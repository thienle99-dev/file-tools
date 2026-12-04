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

        let frame = Arc::new(frame);
        let (rows, columns) = frame.shape();
        let mut history =
            crate::features::csv::history::History::new(session_id, session.state.max_history);
        let revision_id = session.history.next_revision_id();
        self.persist_checkpoint(
            &mut session,
            CheckpointSnapshot {
                seq: 0,
                operation: "load",
                revision_id: &revision_id,
                dirty_revision: None,
                retained_revision_ids: &[],
                reset_history: true,
                frame: &frame,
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
        F: FnOnce(&DataFrame) -> Result<DataFrame, ServiceError>,
    {
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;

        let current = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let next = apply(&current)?;
        let frame = Arc::new(next);
        let (rows, columns) = frame.shape();

        let next_seq = session.state.revision_seq + 1;
        let revision_id = session.history.next_revision_id();
        let mut retained_ids = session.history.current_branch_ids();
        retained_ids.push(revision_id.clone());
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

    /// Persist the current revision as a checkpoint on disk.
    ///
    /// Creates or updates the manifest in a dedicated `.csv_checkpoints/`
    /// directory. Persistence errors are returned to the caller.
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

        // Write the checkpoint and update the manifest.
        let new_checkpoint_file = format!("checkpoint_{}_{}.ipc", session_id, snapshot.seq);
        let obsolete: Vec<_> = manifest
            .checkpoints
            .iter()
            .filter(|(_, entry)| {
                !snapshot.retained_revision_ids.contains(&entry.revision_id)
                    && entry.file != new_checkpoint_file
            })
            .map(|(_, entry)| entry.clone())
            .collect();
        manifest
            .checkpoints
            .retain(|_, entry| snapshot.retained_revision_ids.contains(&entry.revision_id));
        if snapshot.reset_history {
            manifest.revision_seq = 0;
        }
        manifest.dirty_revision = snapshot.dirty_revision;
        let updated = cp::write_checkpoint(
            &checkpoint_dir,
            manifest,
            snapshot.seq,
            snapshot.operation,
            snapshot.revision_id,
            snapshot.frame,
        )
        .map_err(|e| ServiceError::Engine(format!("checkpoint_persist_failed: {e}")))?;
        for entry in obsolete {
            let _ = cp::remove_checkpoint_file(&checkpoint_dir, &session_id, &entry);
        }
        session.state.manifest = Some(cp::apply_retention(
            &checkpoint_dir,
            updated,
            session.state.max_history,
        ));
        Ok(())
    }

    fn persist_manifest_state(&self, session: &mut Session) -> Result<(), ServiceError> {
        let Some(manifest) = session.state.manifest.as_mut() else {
            return Ok(());
        };
        manifest.dirty_revision = session.state.dirty_revision;
        let path = PathBuf::from(".csv_checkpoints")
            .join(format!("{}.manifest.json", manifest.session_id));
        cp::write_manifest(&path, manifest)
            .map_err(|e| ServiceError::Engine(format!("checkpoint_state_persist_failed: {e}")))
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
        let Some((&seq, _)) = manifest
            .checkpoints
            .iter()
            .find(|(_, entry)| entry.revision_id == revision_id)
        else {
            return Err(ServiceError::Engine(format!(
                "checkpoint_revision_missing: {revision_id}"
            )));
        };
        manifest.current_seq = seq;
        manifest.dirty_revision = Some(seq);
        session.state.dirty_revision = Some(seq);
        let path = PathBuf::from(".csv_checkpoints")
            .join(format!("{}.manifest.json", manifest.session_id));
        cp::write_manifest(&path, manifest)
            .map_err(|e| ServiceError::Engine(format!("checkpoint_cursor_persist_failed: {e}")))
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
        let handle = self.sessions.get(session_id).await?;
        let session = handle.read().await;
        let frame = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let owner = OwnerId::csv_session(session_id);

        // Validate the format before acquiring the write.
        let fmt = format.to_ascii_lowercase();
        if !matches!(
            fmt.as_str(),
            "csv" | "tsv" | "json" | "html" | "markdown" | "parquet"
        ) {
            return Err(ServiceError::FormatMismatch(format.to_string()));
        }

        let (key, _timing) = self
            .coordinator
            .write_profiled(path, &owner, true, |file| {
                use polars::prelude::SerWriter;
                use std::io::Write;
                let mut clone = (*frame).clone();
                match fmt.as_str() {
                    "csv" => polars::prelude::CsvWriter::new(file)
                        .include_header(true)
                        .finish(&mut clone)
                        .map_err(std::io::Error::other),
                    "tsv" => polars::prelude::CsvWriter::new(file)
                        .with_separator(b'\t')
                        .include_header(true)
                        .finish(&mut clone)
                        .map_err(std::io::Error::other),
                    "json" => polars::prelude::JsonWriter::new(file)
                        .with_json_format(polars::prelude::JsonFormat::Json)
                        .finish(&mut clone)
                        .map_err(std::io::Error::other),
                    "parquet" => polars::prelude::ParquetWriter::new(file)
                        .finish(&mut clone)
                        .map(|_| ())
                        .map_err(std::io::Error::other),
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

        let frame = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let next_seq = session.state.revision_seq + 1;
        let dirty_revision = session.state.dirty_revision;
        let baseline_id = session.history.next_revision_id();
        self.persist_checkpoint(
            &mut session,
            CheckpointSnapshot {
                seq: next_seq,
                operation: "clear_baseline",
                revision_id: &baseline_id,
                dirty_revision,
                retained_revision_ids: &[],
                reset_history: false,
                frame: &frame,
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
