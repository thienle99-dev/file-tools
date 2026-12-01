//! Auto-save: cấu hình, chọn đích và lập lịch.
//!
//! Theo contract: session mới **mặc định tắt**. Auto-save chạy **sau** khi
//! revision đã commit, gắn với `revision_id` cụ thể. Lỗi lưu không được che
//! mutation đã commit.

pub mod config;
pub mod scheduler;

pub use config::{AutoSaveConfig, AutoSaveMode, AutoSaveStrategy};
