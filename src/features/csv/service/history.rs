use super::*;

impl CsvService {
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
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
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
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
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
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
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
        if request_cancelled() {
            return Err(ServiceError::Cancelled);
        }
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
        // `clear_history` also drops the displayed audit trail (behavior contract).
        session.state.audit.clear();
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
