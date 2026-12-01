//! Trạng thái một session CSV: DataFrame, revision và trạng thái chưa lưu.

use std::sync::Arc;

use polars::prelude::DataFrame;

use crate::features::csv::autosave::config::AutoSaveConfig;
use crate::features::csv::autosave::scheduler::SharedScheduler;

/// Một revision nhất quán của session.
#[derive(Debug, Clone)]
pub struct Revision {
    /// Số thứ tự revision, tăng đơn điệu.
    pub seq: u64,
    /// Loại thao tác tạo revision.
    pub operation: String,
    /// Bảng sau thao tác.
    pub frame: Arc<DataFrame>,
}

/// Trạng thái một session.
#[derive(Debug)]
pub struct SessionState {
    pub session_id: String,
    /// Đích ghi gắn với session, nếu có.
    pub file_path: Option<String>,
    /// Revision hiện tại.
    pub current: Option<Revision>,
    /// Revision đã commit nhưng chưa lưu thành công.
    pub dirty_revision: Option<u64>,
    /// Cấu hình auto-save. Mặc định tắt.
    pub autosave: AutoSaveConfig,
    /// Timer auto-save theo chu kỳ.
    pub scheduler: SharedScheduler,
    /// Số revision đã commit, dùng cho tên backup/version.
    pub revision_seq: u64,
}

impl SessionState {
    pub fn new(session_id: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            file_path: None,
            current: None,
            dirty_revision: None,
            autosave: AutoSaveConfig::default(),
            scheduler: Arc::new(crate::features::csv::autosave::scheduler::Scheduler::new()),
            revision_seq: 0,
        }
    }

    /// Số dòng và số cột của bảng hiện tại.
    pub fn shape(&self) -> Option<(usize, usize)> {
        self.current.as_ref().map(|r| r.frame.shape())
    }
}
