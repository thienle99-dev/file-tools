//! File Tools — MCP server cho thao tác CSV.
//!
//! Port từ `csv-editor` Python sang Rust + Polars. Phase 1 là prototype
//! một luồng hoàn chỉnh; xem `docs/phases/phase-1-prototype.md`.

pub mod config;
pub mod error;
pub mod features;
pub mod server;
pub mod shared;

/// Phiên bản server, dùng cho `health_check` và `get_server_info`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub mod bench;
