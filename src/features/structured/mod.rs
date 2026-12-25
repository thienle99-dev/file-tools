//! Structured file operations: JSON, XML, YAML and TOML.
//!
//! Report/Layout documents usually nest JSON and XML deeply, so these tools
//! expose pointer-based reads, JSONPath queries, RFC 6902 patches and
//! selector-based XML edits without loading the file into a CSV session.
//! YAML and TOML use one shared dot + index path syntax and keep comments and
//! formatting outside the edited region.

pub mod json;
pub mod path;
pub mod toml;
pub mod xml;
pub mod yaml;

pub mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "structured",
    )
}

use std::path::Path;

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

/// Reads a bounded UTF-8 file through the shared text reader.
pub(crate) fn read_text(path: &Path, max_bytes: u64) -> Result<String, String> {
    crate::features::text::read(path, max_bytes)
}

/// Writes structured content atomically through the shared coordinator.
pub(crate) fn write_text(
    coordinator: &WriteCoordinator,
    path: &Path,
    content: &str,
) -> Result<(), String> {
    use std::io::Write;

    let owner = OwnerId(format!("structured:{}", uuid::Uuid::new_v4()));
    coordinator
        .write(path, &owner, true, |file| {
            file.write_all(content.as_bytes())
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Caps user-requested result limits to a safe range.
pub(crate) fn bounded_limit(requested: Option<usize>, default: usize, max: usize) -> usize {
    requested.unwrap_or(default).clamp(1, max)
}

/// Deserializes a present field, preserving an explicit JSON `null` as
/// `Some(Value::Null)`. A missing field still yields `None`.
///
/// Shared by the JSON, YAML and TOML patch operations so `value: null` is
/// distinguishable from an omitted `value`.
pub(crate) fn deserialize_present_value<'de, D>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    serde_json::Value::deserialize(deserializer).map(Some)
}
