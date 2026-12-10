//! autosave tool group.

use super::*;

#[tool_router(router = tool_router_autosave, vis = "pub(crate)")]
impl FileToolsServer {
    /// Enables/disables and configures auto-save for a session.
    #[tool(description = "Configure auto-save settings for a session.")]
    async fn configure_auto_save(
        &self,
        Parameters(p): Parameters<ConfigureAutoSaveParams>,
    ) -> Json<serde_json::Value> {
        use crate::features::csv::autosave::{AutoSaveMode, AutoSaveStrategy};

        let handle = match self.csv.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };

        let mode = match p.mode.as_deref() {
            None => None,
            Some("disabled") => Some(AutoSaveMode::Disabled),
            Some("after_operation") => Some(AutoSaveMode::AfterOperation),
            Some("periodic") => Some(AutoSaveMode::Periodic),
            Some("hybrid") => Some(AutoSaveMode::Hybrid),
            Some(other) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: format!("unsupported_mode: {other}"),
                    code: "unsupported_mode".to_string(),
                }));
            }
        };
        let strategy = match p.strategy.as_deref() {
            None => None,
            Some("overwrite") => Some(AutoSaveStrategy::Overwrite),
            Some("backup") => Some(AutoSaveStrategy::Backup),
            Some("versioned") => Some(AutoSaveStrategy::Versioned),
            Some("custom") => Some(AutoSaveStrategy::Custom),
            Some(other) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: format!("unsupported_strategy: {other}"),
                    code: "unsupported_strategy".to_string(),
                }));
            }
        };

        let (interval, scheduler, session_id) = {
            let mut s = handle.write().await;
            s.state.autosave.enabled = p.enabled;
            if let Some(m) = mode {
                s.state.autosave.mode = m;
            }
            if let Some(st) = strategy {
                s.state.autosave.strategy = st;
            }
            if let Some(i) = p.interval_seconds {
                s.state.autosave.interval_seconds = i.max(1);
            }
            if let Some(mb) = p.max_backups {
                s.state.autosave.max_backups = mb;
            }
            if let Some(d) = p.backup_dir {
                s.state.autosave.backup_dir = d.into();
            }
            if let Some(c) = p.custom_path {
                s.state.autosave.custom_path = Some(c.into());
            }
            (
                s.state.autosave.interval_seconds,
                s.state.scheduler.clone(),
                s.state.session_id.clone(),
            )
        };

        // Timer: stop the old one first, only run when the mode needs a period.
        let needs_timer = {
            let s = handle.read().await;
            s.state.autosave.saves_periodically()
        };
        if needs_timer {
            let svc = self.csv.service.clone();
            let sid = session_id.clone();
            scheduler
                .start(
                    std::time::Duration::from_secs(interval),
                    move || {
                        let svc = svc.clone();
                        let sid = sid.clone();
                        async move {
                            // Stop the timer if the session is already closed.
                            if svc.sessions().get(&sid).await.is_err() {
                                return crate::features::csv::autosave::scheduler::futures_tick::Tick::Break;
                            }
                            let _ = svc.periodic_save(&sid).await;
                            crate::features::csv::autosave::scheduler::futures_tick::Tick::Continue
                        }
                    },
                )
                .await;
        } else {
            scheduler.stop().await;
        }

        self.autosave_status(&p.session_id).await
    }

    /// Auto-save status of a session.
    #[tool(description = "Get auto-save status for a session.")]
    async fn get_auto_save_status(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        self.autosave_status(&p.session_id).await
    }

    async fn autosave_status(&self, session_id: &str) -> Json<serde_json::Value> {
        let handle = match self.csv.sessions.get(session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        let timer_running = s.state.scheduler.is_running().await;
        Json(serde_json::json!(AutoSaveStatusResult {
            success: true,
            session_id: session_id.to_string(),
            enabled: s.state.autosave.enabled,
            mode: format!("{:?}", s.state.autosave.mode).to_lowercase(),
            strategy: format!("{:?}", s.state.autosave.strategy).to_lowercase(),
            interval_seconds: s.state.autosave.interval_seconds,
            max_backups: s.state.autosave.max_backups,
            backup_dir: s.state.autosave.backup_dir.to_string_lossy().to_string(),
            custom_path: s
                .state
                .autosave
                .custom_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            timer_running,
            dirty_revision: s.state.dirty_revision,
        }))
    }

    /// Disables auto-save and stops the periodic timer.
    #[tool(description = "Disable auto-save for a session and stop its timer.")]
    async fn disable_auto_save(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.csv.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let scheduler = {
            let mut s = handle.write().await;
            s.state.autosave.enabled = false;
            s.state.autosave.mode = crate::features::csv::autosave::AutoSaveMode::Disabled;
            s.state.scheduler.clone()
        };
        // Stop the timer so it produces no further writes (contract §7.9).
        scheduler.stop().await;
        self.autosave_status(&p.session_id).await
    }

    /// Triggers a manual save using the configured strategy target.
    #[tool(description = "Trigger a manual save for a session.")]
    async fn trigger_manual_save(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        match self.csv.service.manual_save(&p.session_id).await {
            Ok((path, status)) => Json(serde_json::json!({
                "success": status.success,
                "session_id": p.session_id,
                "save_path": path.to_string_lossy(),
                "trigger": "manual",
                "dirty": status.dirty,
                "error": status.error,
                "code": status.code,
            })),
            Err(e) => Json(err(e)),
        }
    }
}
