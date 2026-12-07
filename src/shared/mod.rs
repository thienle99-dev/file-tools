//! Server-wide shared file write mechanism.
//!
//! One coordinator instance created by `main.rs`, passed into each feature.
//! Does not depend on Polars, CSV session or MCP.

pub mod file_io;
pub mod spreadsheet;
