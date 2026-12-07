use super::*;

impl CsvService {
    /// Save the current frame if auto-save is enabled for after-operation mode.
    ///
    /// A save failure does not corrupt the committed mutation; it returns a
    /// status so the caller can report the revision as dirty.
    pub(super) async fn autosave_after_commit(&self, session: &mut Session) -> Option<SaveStatus> {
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
    pub(super) fn persist_checkpoint(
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
            || snapshot.seq.is_multiple_of(cp::CHECKPOINT_INTERVAL);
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
    pub(super) fn reconcile_checkpoint_durability(
        &self,
        session: &mut Session,
    ) -> Result<(), ServiceError> {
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

    pub(super) fn persist_history_cursor(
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
}
