//! Session registry: TTL, quota, eviction and the shared close path.
//!
//! Close, TTL, eviction and shutdown use the **same** close path: stop
//! accepting new work, wait for the running write, then release the write
//! ownership.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use polars::prelude::DataFrame;
use tokio::sync::RwLock;

use crate::features::csv::history::History;
use crate::features::csv::session::state::SessionState;
use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

/// Lỗi session.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("invalid_session: {0}")]
    InvalidSession(String),
    #[error("session_quota_exceeded: tối đa {0} session")]
    QuotaExceeded(usize),
}

/// An open session.
#[derive(Debug)]
pub struct Session {
    pub state: SessionState,
    pub history: History,
    /// Last access time, used for TTL.
    last_access: Instant,
    /// Mutation lock: serializes operations on this session.
    ///
    /// Separate from `RwLock<Session>` so the lock can be held without borrowing the session.
    pub mutation_lock: Arc<tokio::sync::Mutex<()>>,
}

impl Session {
    fn new(session_id: String, max_history: usize) -> Self {
        Self {
            state: SessionState::new(session_id.clone(), max_history),
            history: History::new(session_id, max_history),
            last_access: Instant::now(),
            mutation_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    fn touch(&mut self) {
        self.last_access = Instant::now();
    }

    fn expired(&self, ttl: Duration) -> bool {
        self.last_access.elapsed() > ttl
    }

    /// Current frame.
    pub fn frame(&self) -> Option<Arc<DataFrame>> {
        self.state.current.as_ref().map(|r| r.frame.clone())
    }
}

/// Registry session dùng chung.
#[derive(Debug)]
pub struct SessionManager {
    sessions: RwLock<HashMap<String, Arc<RwLock<Session>>>>,
    max_sessions: usize,
    ttl: Duration,
    max_history: usize,
    coordinator: Arc<WriteCoordinator>,
}

impl SessionManager {
    pub fn new(
        max_sessions: usize,
        ttl_minutes: u64,
        max_history: usize,
        coordinator: Arc<WriteCoordinator>,
    ) -> Self {
        let checkpoint_dir = std::path::Path::new(".csv_checkpoints");
        let mut recovered = HashMap::new();
        match std::fs::read_dir(checkpoint_dir) {
            Ok(entries) => {
                for entry in entries {
                    let entry = match entry {
                        Ok(entry) => entry,
                        Err(error) => {
                            tracing::warn!(%error, "could not enumerate checkpoint artifact; leaving it for recovery retry");
                            continue;
                        }
                    };
                    let path = entry.path();
                    if path.extension().is_none_or(|ext| ext != "json")
                        || !path
                            .file_name()
                            .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
                    {
                        continue;
                    }
                    let Some(manifest) =
                        crate::features::csv::history::checkpoint::read_manifest(&path)
                    else {
                        tracing::warn!(path = %path.display(), "skipping invalid CSV recovery manifest; artifacts are preserved");
                        continue;
                    };
                    if !crate::features::csv::history::checkpoint::is_safe_session_id(
                        &manifest.session_id,
                    ) || path.file_name().is_none_or(|name| {
                        name != format!("{}.manifest.json", manifest.session_id).as_str()
                    }) {
                        tracing::warn!(path = %path.display(), session_id = %manifest.session_id, "skipping CSV recovery manifest with unsafe or mismatched session ID; artifacts are preserved");
                        continue;
                    }
                    let Some((history, frame, operation)) =
                        crate::features::csv::history::checkpoint::build_history_from_manifest(
                            checkpoint_dir,
                            &manifest.session_id,
                            max_history.max(1),
                            manifest.clone(),
                        )
                    else {
                        tracing::warn!(path = %path.display(), session_id = %manifest.session_id, "skipping CSV session because a referenced checkpoint or operation log is missing or invalid; artifacts are preserved");
                        continue;
                    };
                    // Only clean artifacts after the complete manifest was proven
                    // recoverable. Invalid sessions retain their files for diagnosis.
                    let _ = crate::features::csv::history::checkpoint::cleanup_unreferenced_checkpoint_files(
                    checkpoint_dir,
                    &manifest,
                );
                    let id = manifest.session_id.clone();
                    let mut session = Session::new(id.clone(), max_history.max(1));
                    let frame = Arc::new(frame);
                    session.history = history;
                    session.state.revision_seq = manifest.revision_seq.max(
                        manifest
                            .checkpoints
                            .keys()
                            .next_back()
                            .copied()
                            .unwrap_or(0),
                    );
                    session.state.dirty_revision = manifest.dirty_revision;
                    session.state.current = Some(crate::features::csv::session::state::Revision {
                        seq: manifest.current_seq,
                        operation,
                        frame,
                    });
                    session.state.manifest = Some(manifest);
                    recovered.insert(id, Arc::new(RwLock::new(session)));
                    if recovered.len() >= max_sessions.max(1) {
                        break;
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(%error, path = %checkpoint_dir.display(), "could not scan CSV recovery directory")
            }
        }
        Self {
            sessions: RwLock::new(recovered),
            max_sessions: max_sessions.max(1),
            ttl: Duration::from_secs(ttl_minutes.saturating_mul(60)),
            max_history: max_history.max(1),
            coordinator,
        }
    }

    /// Create a new session. Evicts the oldest session if over quota.
    pub async fn create(&self) -> Result<String, SessionError> {
        let mut map = self.sessions.write().await;
        if map.len() >= self.max_sessions {
            // Evict the least recently accessed session via the shared close path.
            let victim = {
                let mut oldest: Option<(String, Instant)> = None;
                for (id, handle) in map.iter() {
                    let s = handle.read().await;
                    if oldest.as_ref().is_none_or(|(_, t)| s.last_access < *t) {
                        oldest = Some((id.clone(), s.last_access));
                    }
                }
                oldest.map(|(id, _)| id)
            };
            if let Some(id) = victim {
                if let Some(handle) = map.remove(&id) {
                    self.close_handle(&handle).await;
                }
            }
        }

        let id = uuid::Uuid::new_v4().to_string();
        let session = Session::new(id.clone(), self.max_history);
        map.insert(id.clone(), Arc::new(RwLock::new(session)));
        Ok(id)
    }

    /// Get a session, checking TTL. An expired session is closed and returns an error.
    pub async fn get(&self, session_id: &str) -> Result<Arc<RwLock<Session>>, SessionError> {
        let handle = {
            let map = self.sessions.read().await;
            map.get(session_id).cloned()
        };
        let Some(handle) = handle else {
            return Err(SessionError::InvalidSession(session_id.to_string()));
        };

        let expired = {
            let mut s = handle.write().await;
            if s.expired(self.ttl) {
                true
            } else {
                s.touch();
                false
            }
        };
        if expired {
            self.close(session_id).await;
            return Err(SessionError::InvalidSession(session_id.to_string()));
        }
        Ok(handle)
    }

    /// Close a session via the shared close path.
    pub async fn close(&self, session_id: &str) -> bool {
        let handle = {
            let mut map = self.sessions.write().await;
            map.remove(session_id)
        };
        match handle {
            Some(h) => {
                self.close_handle(&h).await;
                true
            }
            None => false,
        }
    }

    /// Shared close path: wait for the running mutation, then release write ownership.
    async fn close_handle(&self, handle: &Arc<RwLock<Session>>) {
        let (session_id, target, scheduler) = {
            let s = handle.read().await;
            (
                s.state.session_id.clone(),
                s.state.file_path.clone(),
                s.state.scheduler.clone(),
            )
        };
        // Stop periodic work before releasing the session's file ownership.
        // Aborting and joining the task ensures no stale tick can write later.
        scheduler.stop().await;
        // Wait for the running mutation to finish before releasing ownership.
        {
            let lock = {
                let s = handle.read().await;
                s.mutation_lock.clone()
            };
            let _guard = lock.lock().await;
        }
        if let Some(path) = target {
            self.coordinator.release(
                std::path::Path::new(&path),
                &OwnerId::csv_session(&session_id),
            );
        }
    }

    /// Clean up all expired sessions. Called periodically or on shutdown.
    pub async fn sweep_expired(&self) -> usize {
        let expired: Vec<String> = {
            let map = self.sessions.read().await;
            let mut out = Vec::new();
            for (id, handle) in map.iter() {
                let s = handle.read().await;
                if s.expired(self.ttl) {
                    out.push(id.clone());
                }
            }
            out
        };
        let mut closed = 0;
        for id in expired {
            if self.close(&id).await {
                closed += 1;
            }
        }
        closed
    }

    /// Close all sessions (shutdown).
    pub async fn close_all(&self) {
        let ids: Vec<String> = {
            let map = self.sessions.read().await;
            map.keys().cloned().collect()
        };
        for id in ids {
            self.close(&id).await;
        }
    }

    /// Number of open sessions.
    pub async fn len(&self) -> usize {
        self.sessions.read().await.len()
    }

    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }

    /// List of open session IDs.
    pub async fn ids(&self) -> Vec<String> {
        self.sessions.read().await.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager(max_sessions: usize, ttl_minutes: u64) -> SessionManager {
        SessionManager::new(
            max_sessions,
            ttl_minutes,
            100,
            Arc::new(WriteCoordinator::new()),
        )
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn creates_and_gets_session() {
        let m = manager(10, 60);
        let id = m.create().await.unwrap();
        assert!(m.get(&id).await.is_ok());
        // len() counts recovered sessions from .csv_checkpoints + newly created.
        assert!(m.len().await >= 1, "phải có ít nhất 1 session");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unknown_session_is_error() {
        let m = manager(10, 60);
        let err = m.get("khong-ton-tai").await.unwrap_err();
        assert!(matches!(err, SessionError::InvalidSession(_)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn eviction_respects_quota() {
        let m = manager(2, 60);
        let a = m.create().await.unwrap();
        let _b = m.create().await.unwrap();
        let _c = m.create().await.unwrap();
        assert_eq!(m.len().await, 2, "quota phải giữ tối đa 2 session");
        assert!(m.get(&a).await.is_err(), "session cũ nhất bị evict");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn close_removes_session() {
        let m = manager(10, 60);
        let id = m.create().await.unwrap();
        assert!(m.close(&id).await);
        assert!(m.get(&id).await.is_err());
        assert!(!m.close(&id).await, "close lần hai trả false");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn close_all_empties_registry() {
        let m = manager(10, 60);
        m.create().await.unwrap();
        m.create().await.unwrap();
        m.close_all().await;
        assert!(m.is_empty().await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn eviction_releases_write_owner() {
        let coord = Arc::new(WriteCoordinator::new());
        let m = SessionManager::new(1, 60, 100, coord.clone());
        let dir = std::env::temp_dir().join(format!("evict_owner_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("evict.csv");
        std::fs::write(&target, "a\n1\n").unwrap();

        let a = m.create().await.unwrap();
        {
            let h = m.get(&a).await.unwrap();
            let mut s = h.write().await;
            s.state.file_path = Some(target.to_string_lossy().to_string());
        }
        coord
            .acquire(&target, &OwnerId::csv_session(&a))
            .expect("session a giữ quyền ghi");

        let b = m.create().await.unwrap(); // evict a
        assert!(
            coord.acquire(&target, &OwnerId::csv_session(&b)).is_ok(),
            "eviction phải nhả owner ghi để session mới acquire được"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn close_waits_for_running_write_before_releasing() {
        // F-18: close must wait for the running mutation before releasing the
        // owner. Hold mutation_lock to simulate a running write, then close concurrently.
        let coord = Arc::new(WriteCoordinator::new());
        let m = SessionManager::new(10, 60, 100, coord.clone());
        let dir = std::env::temp_dir().join(format!("close_wait_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("close.csv");
        std::fs::write(&target, "a\n1\n").unwrap();

        let id = m.create().await.unwrap();
        let handle = m.get(&id).await.unwrap();
        let mutation_lock = {
            let mut s = handle.write().await;
            s.state.file_path = Some(target.to_string_lossy().to_string());
            s.mutation_lock.clone()
        };
        coord
            .acquire(&target, &OwnerId::csv_session(&id))
            .expect("session giữ quyền ghi");

        // Hold mutation_lock as a running write.
        let guard = mutation_lock.lock().await;
        let m = Arc::new(m);
        let close = tokio::spawn({
            let m = m.clone();
            let id = id.clone();
            async move { m.close(&id).await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        // Close is not done yet because it still waits on mutation_lock; the owner is still held.
        assert!(!close.is_finished(), "close phải chờ mutation đang chạy");
        drop(guard);
        assert!(close.await.unwrap(), "close xong sau khi mutation kết thúc");
        // After close, the owner is released: another session can acquire.
        assert!(
            coord
                .acquire(&target, &OwnerId::csv_session("other"))
                .is_ok(),
            "close phải nhả owner ghi sau khi chờ write"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
