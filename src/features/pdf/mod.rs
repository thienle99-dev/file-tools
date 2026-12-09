//! Read-only PDF inspection, text extraction and search.
//!
//! The module is independent of the CSV service: it owns PDF parsing and the
//! MCP adapters. Paths are resolved through the filesystem [`PathGuard`], so the
//! same allowlist and size ceiling apply. Only PDFs with a text layer are
//! supported; scanned images are not OCR'd.

pub mod document;
pub mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "pdf",
    )
}
