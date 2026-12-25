//! Server-wide shared errors.
//!
//! Only holds errors genuinely shared across the server, e.g. `file_conflict`.
//! Errors specific to the CSV feature live in the feature where they arise.

use std::path::PathBuf;

/// Stable error codes, used in MCP responses.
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
    /// The MCP client cancelled the request before the mutation committed.
    pub const CANCELLED: &str = "cancelled";
    pub const INVALID_KEY: &str = "invalid_key";
    pub const DUPLICATE_KEY: &str = "duplicate_key";
    pub const KEY_NOT_FOUND: &str = "key_not_found";
    pub const UNSUPPORTED_FORMAT: &str = "unsupported_format";
    pub const INVALID_JSONL: &str = "invalid_jsonl";
    pub const UNSUPPORTED_JSONL_VALUE: &str = "unsupported_jsonl_value";
    pub const INVALID_PARQUET: &str = "invalid_parquet";
    pub const UNSUPPORTED_PARQUET_DTYPE: &str = "unsupported_parquet_dtype";
    pub const INVALID_JOIN_TYPE: &str = "invalid_join_type";
    pub const INVALID_PIVOT: &str = "invalid_pivot";
    pub const RESULT_TOO_LARGE: &str = "result_too_large";
    pub const UNSUPPORTED_ENCODING: &str = "unsupported_encoding";
    pub const MEMORY_BUDGET_EXCEEDED: &str = "memory_budget_exceeded";
    pub const ENCODING_BOM_REQUIRED: &str = "encoding_bom_required";
    pub const INVALID_ENCODING: &str = "invalid_encoding";
    pub const DECODE_ERROR: &str = "decode_error";
}

/// Shared error.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Two owners request writing to the same target, or the file was modified externally.
    #[error("file_conflict: {path} — {reason}")]
    FileConflict { path: PathBuf, reason: String },

    /// Session does not exist or has expired.
    #[error("invalid_session: {0}")]
    InvalidSession(String),

    /// I/O error.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl Error {
    /// Stable error code for MCP responses.
    pub fn code(&self) -> &'static str {
        match self {
            Error::FileConflict { .. } => codes::FILE_CONFLICT,
            Error::InvalidSession(_) => codes::INVALID_SESSION,
            Error::Io(_) => "io_error",
        }
    }
}
