//! File Tools — MCP server for CSV operations.
//!
//! Ported from the Python `csv-editor` to Rust + Polars. Phase 1 is a
//! complete single-flow prototype; see `docs/phases/phase-1-prototype.md`.

pub mod config;
pub mod error;
pub mod features;
pub mod server;
pub mod shared;

/// Server version, used by `health_check` and `get_server_info`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub mod bench;
