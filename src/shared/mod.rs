//! Cơ chế ghi file dùng chung toàn server.
//!
//! Một instance coordinator do `main.rs` tạo, truyền vào từng feature.
//! Không phụ thuộc Polars, CSV session hoặc MCP.

pub mod file_io;
