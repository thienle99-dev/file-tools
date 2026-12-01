//! Cấu hình auto-save và chọn đích ghi.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Chế độ kích hoạt auto-save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSaveMode {
    /// Không tự lưu.
    Disabled,
    /// Lưu sau mỗi revision.
    AfterOperation,
    /// Lưu theo chu kỳ.
    Periodic,
    /// Cả hai.
    Hybrid,
}

/// Chiến lược chọn đích.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSaveStrategy {
    /// Ghi đè file nguồn của session. Phải bật tường minh.
    Overwrite,
    /// `backup_dir/backup_<session>_<seq>.<ext>`.
    Backup,
    /// `backup_dir/version_<session>_v<NNNN>.<ext>`.
    Versioned,
    /// Ghi vào `custom_path`.
    Custom,
}

/// Cấu hình auto-save của một session.
#[derive(Debug, Clone)]
pub struct AutoSaveConfig {
    pub enabled: bool,
    pub mode: AutoSaveMode,
    pub strategy: AutoSaveStrategy,
    /// Chu kỳ cho mode periodic/hybrid, tính bằng giây.
    pub interval_seconds: u64,
    /// Số bản backup/version giữ lại.
    pub max_backups: usize,
    pub backup_dir: PathBuf,
    pub custom_path: Option<PathBuf>,
}

impl Default for AutoSaveConfig {
    /// Mặc định **tắt** theo contract. Không bao giờ mặc định overwrite.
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
    /// Có lưu sau mỗi revision không.
    pub fn saves_after_operation(&self) -> bool {
        self.enabled
            && matches!(
                self.mode,
                AutoSaveMode::AfterOperation | AutoSaveMode::Hybrid
            )
    }

    /// Có lưu theo chu kỳ không.
    pub fn saves_periodically(&self) -> bool {
        self.enabled && matches!(self.mode, AutoSaveMode::Periodic | AutoSaveMode::Hybrid)
    }

    /// Chọn đích ghi cho revision `seq`.
    ///
    /// `source` là file nguồn của session, nếu có. Trả `None` khi không xác
    /// định được đích (ví dụ overwrite nhưng session không có file nguồn).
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
}
