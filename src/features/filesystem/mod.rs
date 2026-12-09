//! Filesystem tools guarded by an allowlist of root directories.
//!
//! The module is independent of the CSV service: it owns path safety, the
//! filesystem operations and their MCP adapters. Allowed roots come from
//! `FILE_ALLOWED_ROOTS` (see [`crate::config`]).

pub mod ops;
pub mod paths;
pub mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "filesystem",
    )
}
