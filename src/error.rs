//! Lỗi dùng chung toàn server.
//!
//! Chỉ chứa lỗi thật sự dùng chung, ví dụ `file_conflict`. Lỗi riêng của
//! feature CSV nằm trong feature khi phát sinh.

use std::path::PathBuf;

/// Mã lỗi ổn định, dùng trong phản hồi MCP.
pub mod codes {
    pub const FILE_CONFLICT: &str = "file_conflict";
    pub const INVALID_SESSION: &str = "invalid_session";
    pub const COLUMN_NOT_FOUND: &str = "column_not_found";
    pub const UNSUPPORTED_EXPRESSION: &str = "unsupported_expression";
    pub const NO_OPERATIONS_TO_UNDO: &str = "no_operations_to_undo";
    pub const NO_OPERATIONS_TO_REDO: &str = "no_operations_to_redo";
    pub const SAVE_FAILED: &str = "save_failed";
    pub const DURABILITY_UNKNOWN: &str = "durability_unknown";
    pub const RESOURCE_TOO_LARGE: &str = "resource_too_large";
    pub const EMPTY_DATAFRAME: &str = "empty_dataframe";
    pub const UNSUPPORTED_RULE: &str = "unsupported_rule";
    pub const UNSUPPORTED_METHOD: &str = "unsupported_method";
    pub const SENSITIVITY_OUT_OF_RANGE: &str = "sensitivity_out_of_range";
    pub const DUPLICATE_COLUMN_NAMES: &str = "duplicate_column_names";
    pub const FORMAT_MISMATCH: &str = "format_mismatch";
    pub const UNKNOWN_FUNCTION: &str = "unknown_function";
    pub const UNKNOWN_COLUMN: &str = "unknown_column";
    pub const TYPE_MISMATCH: &str = "type_mismatch";
}

/// Lỗi chung.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Hai owner yêu cầu ghi cùng một đích, hoặc file bị sửa ngoài.
    #[error("file_conflict: {path} — {reason}")]
    FileConflict { path: PathBuf, reason: String },

    /// Session không tồn tại hoặc đã hết hạn.
    #[error("invalid_session: {0}")]
    InvalidSession(String),

    /// Lỗi I/O.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl Error {
    /// Mã lỗi ổn định cho phản hồi MCP.
    pub fn code(&self) -> &'static str {
        match self {
            Error::FileConflict { .. } => codes::FILE_CONFLICT,
            Error::InvalidSession(_) => codes::INVALID_SESSION,
            Error::Io(_) => "io_error",
        }
    }
}
