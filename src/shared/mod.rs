//! Server-wide shared file write mechanism.
//!
//! One coordinator instance created by `main.rs`, passed into each feature.
//! Does not depend on Polars, CSV session or MCP.

pub mod file_io;
pub(crate) mod hex;
pub(crate) mod polars_json;
pub mod spreadsheet;
pub mod sys;
