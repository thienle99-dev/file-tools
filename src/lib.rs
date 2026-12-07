//! File Tools — MCP server for CSV operations.
//!
//! CSV operations over MCP, implemented in Rust with Polars.

pub mod bench;
pub mod config;
pub mod error;
pub mod features;
pub mod server;
pub mod shared;

/// Server version, used by `health_check` and `get_server_info`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
