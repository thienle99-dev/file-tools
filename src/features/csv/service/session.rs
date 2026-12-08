/// Load a frame into the session. This is the root revision, not undoable.
use super::*;

impl CsvService {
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
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
        let started = Instant::now();
        let handle = self.sessions.get(session_id).await?;
        let lock = {
            let s = handle.read().await;
            s.mutation_lock.clone()
        };
        let _guard = lock.lock().await;
        let mut session = handle.write().await;
        // A cancellation that arrived while waiting for the lock must not
        // replace the session frame.
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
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
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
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
        // Cancellation is observed before the commit block. From here on the
        // commit runs without an await point, so the revision is either fully
        // recorded or not recorded at all.
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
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

    /// Record a read-only audit entry for a high-level tool call.
    ///
    /// Audit never creates a revision, cuts the redo branch, triggers auto-save
    /// or writes a file. Internal analytics helpers must not call this.
    pub async fn record_audit(
        &self,
        session_id: &str,
        operation: &str,
        details: serde_json::Value,
    ) -> Result<(), ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let mut session = handle.write().await;
        session.state.record_audit(operation, details);
        Ok(())
    }
}
