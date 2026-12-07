//! Auto-save configuration and write target selection.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Auto-save trigger mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSaveMode {
    /// Do not auto-save.
    Disabled,
    /// Save after each revision.
    AfterOperation,
    /// Save periodically.
    Periodic,
    /// Both.
    Hybrid,
}

/// Target selection strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSaveStrategy {
    /// Overwrite the session's source file. Must be enabled explicitly.
    Overwrite,
    /// `backup_dir/backup_<session>_<seq>.<ext>`.
    Backup,
    /// `backup_dir/version_<session>_v<NNNN>.<ext>`.
    Versioned,
    /// Write to `custom_path`.
    Custom,
}

/// Auto-save configuration of one session.
#[derive(Debug, Clone)]
pub struct AutoSaveConfig {
    pub enabled: bool,
    pub mode: AutoSaveMode,
    pub strategy: AutoSaveStrategy,
    /// Interval for periodic/hybrid mode, in seconds.
    pub interval_seconds: u64,
    /// Number of backup/version files to keep.
    pub max_backups: usize,
    pub backup_dir: PathBuf,
    pub custom_path: Option<PathBuf>,
}

impl Default for AutoSaveConfig {
    /// **Off** by default per contract. Never defaults to overwrite.
    fn default() -> Self {
        Self {
            enabled: false,
            mode: AutoSaveMode::Disabled,
            strategy: AutoSaveStrategy::Backup,
            interval_seconds: 300,
            max_backups: 10,
            backup_dir: PathBuf::from(".csv_backups"),
            custom_path: None,
        }
    }
}

impl AutoSaveConfig {
    /// Whether it saves after each revision.
    pub fn saves_after_operation(&self) -> bool {
        self.enabled
            && matches!(
                self.mode,
                AutoSaveMode::AfterOperation | AutoSaveMode::Hybrid
            )
    }

    /// Whether it saves periodically.
    pub fn saves_periodically(&self) -> bool {
        self.enabled && matches!(self.mode, AutoSaveMode::Periodic | AutoSaveMode::Hybrid)
    }

    /// Select the write target for revision `seq`.
    ///
    /// `source` is the session's source file, if any. Returns `None` when the
    /// target cannot be determined (e.g. overwrite but the session has no source file).
    pub fn target_for(&self, session_id: &str, source: Option<&Path>, seq: u64) -> Option<PathBuf> {
        match self.strategy {
            AutoSaveStrategy::Overwrite => source.map(Path::to_path_buf),
            AutoSaveStrategy::Backup => Some(
                self.backup_dir
                    .join(format!("backup_{session_id}_{seq:06}.csv")),
            ),
            AutoSaveStrategy::Versioned => Some(
                self.backup_dir
                    .join(format!("version_{session_id}_v{seq:04}.csv")),
            ),
            AutoSaveStrategy::Custom => self.custom_path.clone(),
        }
    }

    /// Prune old backup/versioned files, keeping at most `max_backups`.
    ///
    /// Only applies when the strategy produces files in `backup_dir` with a
    /// predictable naming pattern. Returns the number of files removed.
    pub fn prune_backups(&self, session_id: &str, max_backups: usize) -> std::io::Result<usize> {
        let session_prefix = match self.strategy {
            AutoSaveStrategy::Backup => format!("backup_{session_id}_"),
            AutoSaveStrategy::Versioned => format!("version_{session_id}_v"),
            _ => return Ok(0),
        };

        let mut entries: Vec<(u64, PathBuf)> = match std::fs::read_dir(&self.backup_dir) {
            Ok(rd) => rd,
            Err(e) => {
                eprintln!("[prune_backups] read_dir error: {}", e);
                return Ok(0);
            }
        }
        .filter_map(|entry_result| {
            let entry = entry_result.ok()?;
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(sequence) = name
                .strip_prefix(&session_prefix)
                .and_then(|name| name.strip_suffix(".csv"))
            else {
                return None;
            };
            sequence.parse::<u64>().ok().map(|n| (n, entry.path()))
        })
        .collect();

        // Sort ascending by sequence number; remove the oldest beyond max_backups.
        entries.sort_by_key(|(n, _)| *n);
        let to_remove = entries.len().saturating_sub(max_backups);
        let mut removed = 0;
        for (i, (_, path)) in entries.into_iter().enumerate() {
            if i < to_remove {
                std::fs::remove_file(path)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_disabled_and_not_overwrite() {
        let c = AutoSaveConfig::default();
        assert!(!c.enabled, "session mới phải tắt auto-save");
        assert_eq!(c.mode, AutoSaveMode::Disabled);
        assert_ne!(
            c.strategy,
            AutoSaveStrategy::Overwrite,
            "không bao giờ mặc định overwrite"
        );
        assert!(!c.saves_after_operation());
        assert!(!c.saves_periodically());
    }

    #[test]
    fn after_operation_mode() {
        let c = AutoSaveConfig {
            enabled: true,
            mode: AutoSaveMode::AfterOperation,
            ..Default::default()
        };
        assert!(c.saves_after_operation());
        assert!(!c.saves_periodically());
    }

    #[test]
    fn hybrid_mode_does_both() {
        let c = AutoSaveConfig {
            enabled: true,
            mode: AutoSaveMode::Hybrid,
            ..Default::default()
        };
        assert!(c.saves_after_operation());
        assert!(c.saves_periodically());
    }

    #[test]
    fn overwrite_needs_source() {
        let c = AutoSaveConfig {
            enabled: true,
            mode: AutoSaveMode::AfterOperation,
            strategy: AutoSaveStrategy::Overwrite,
            ..Default::default()
        };
        assert!(
            c.target_for("s", None, 1).is_none(),
            "không có nguồn thì không có đích"
        );
        let src = Path::new("/tmp/a.csv");
        assert_eq!(c.target_for("s", Some(src), 1), Some(src.to_path_buf()));
    }

    #[test]
    fn backup_targets_are_unique_per_revision() {
        let c = AutoSaveConfig {
            enabled: true,
            strategy: AutoSaveStrategy::Backup,
            ..Default::default()
        };
        let a = c.target_for("s", None, 1).unwrap();
        let b = c.target_for("s", None, 2).unwrap();
        assert_ne!(a, b, "mỗi revision phải có đích riêng");
    }

    #[test]
    fn prune_backups_removes_old_backup_files() {
        let dir = tempfile::tempdir().unwrap();
        let sid = "test-sess-123";
        let config = AutoSaveConfig {
            enabled: true,
            strategy: AutoSaveStrategy::Backup,
            backup_dir: dir.path().to_path_buf(),
            ..Default::default()
        };

        // Create 5 backup files.
        for i in 1..=5 {
            let path = dir.path().join(format!("backup_{sid}_{i:06}.csv"));
            std::fs::write(&path, "data").unwrap();
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 5);

        // Prune to 2.
        let removed = config.prune_backups(sid, 2).unwrap();
        assert_eq!(removed, 3, "phải xóa 3 file cũ");

        let remaining: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().any(|f| f.contains("000004")));
        assert!(remaining.iter().any(|f| f.contains("000005")));
    }

    #[test]
    fn prune_backups_removes_old_versioned_files() {
        let dir = tempfile::tempdir().unwrap();
        let sid = "test-sess-456";
        let config = AutoSaveConfig {
            enabled: true,
            strategy: AutoSaveStrategy::Versioned,
            backup_dir: dir.path().to_path_buf(),
            ..Default::default()
        };

        // Create 5 versioned files.
        for i in 1..=5 {
            let path = dir.path().join(format!("version_{sid}_v{i:04}.csv"));
            std::fs::write(&path, "data").unwrap();
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 5);

        // Prune to 3.
        let removed = config.prune_backups(sid, 3).unwrap();
        assert_eq!(removed, 2, "phải xóa 2 file cũ");

        let remaining: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(remaining.len(), 3);
        assert!(remaining.iter().any(|f| f.contains("v0003")));
        assert!(remaining.iter().any(|f| f.contains("v0004")));
        assert!(remaining.iter().any(|f| f.contains("v0005")));
    }

    #[test]
    fn retention_does_not_match_a_session_with_a_shared_prefix() {
        let dir = tempfile::tempdir().unwrap();
        for (strategy, own_old, own_new, other, malformed) in [
            (
                AutoSaveStrategy::Backup,
                "backup_team_000001.csv",
                "backup_team_000002.csv",
                "backup_team_archive_000003.csv",
                "backup_team_notes.csv",
            ),
            (
                AutoSaveStrategy::Versioned,
                "version_team_v0001.csv",
                "version_team_v0002.csv",
                "version_team_archive_v0003.csv",
                "version_team_vnotes.csv",
            ),
        ] {
            std::fs::write(dir.path().join(own_old), "old").unwrap();
            std::fs::write(dir.path().join(own_new), "new").unwrap();
            std::fs::write(dir.path().join(other), "other session").unwrap();
            std::fs::write(dir.path().join(malformed), "unmanaged").unwrap();
            let config = AutoSaveConfig {
                enabled: true,
                strategy,
                backup_dir: dir.path().to_path_buf(),
                ..Default::default()
            };

            assert_eq!(config.prune_backups("team", 1).unwrap(), 1);
            assert!(!dir.path().join(own_old).exists());
            assert!(dir.path().join(own_new).is_file());
            assert!(dir.path().join(other).is_file());
            assert!(dir.path().join(malformed).is_file());

            for name in [own_new, other, malformed] {
                std::fs::remove_file(dir.path().join(name)).unwrap();
            }
        }
    }
}
