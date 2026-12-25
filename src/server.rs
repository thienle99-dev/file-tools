//! Aggregates MCP registrations from features, selects transport.
//!
//! Contains no CSV business logic. Checks for duplicate tool names before
//! inserting routes.

use std::collections::HashSet;

use crate::config::Config;

/// Server startup error.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("tool trùng tên: {name} (feature {first} và {second})")]
    DuplicateTool {
        name: String,
        first: String,
        second: String,
    },
}

/// Tool registration with the owning feature name.
#[derive(Debug, Clone)]
pub struct ToolRegistration {
    pub name: String,
    pub feature: String,
}

/// Assigns ownership metadata to the tool names exposed by one feature router.
pub fn registrations_for(
    names: impl IntoIterator<Item = String>,
    feature: &str,
) -> Vec<ToolRegistration> {
    names
        .into_iter()
        .map(|name| ToolRegistration {
            name,
            feature: feature.to_string(),
        })
        .collect()
}

/// Check for duplicate names before inserting into the router.
///
/// Stops startup on a duplicate, naming both features.
pub fn check_unique(registrations: &[ToolRegistration]) -> Result<(), ServerError> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut owner: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();

    for reg in registrations {
        if !seen.insert(reg.name.as_str()) {
            return Err(ServerError::DuplicateTool {
                name: reg.name.clone(),
                first: owner
                    .get(reg.name.as_str())
                    .copied()
                    .unwrap_or("unknown")
                    .to_string(),
                second: reg.feature.clone(),
            });
        }
        owner.insert(reg.name.as_str(), reg.feature.as_str());
    }
    Ok(())
}

/// Server info for `health_check` and `get_server_info`.
#[derive(Debug, Clone)]
pub struct ServerInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub max_file_size_mb: u64,
    /// Actual byte limit, used to reject input before parsing.
    pub max_file_size_bytes: u64,
    pub session_timeout_minutes: u64,
    pub max_sessions: usize,
    /// Effective process-wide memory budget in bytes, when configured.
    pub max_memory_bytes: Option<u64>,
    /// Effective per-session memory budget in bytes, when configured.
    pub max_session_memory_bytes: Option<u64>,
    /// Effective concurrent heavy-operation limit, when configured.
    pub max_concurrent_operations: Option<usize>,
}

impl ServerInfo {
    pub fn from_config(config: &Config) -> Self {
        Self {
            name: "CSV Editor",
            version: crate::VERSION,
            max_file_size_mb: config.max_file_size_mb(),
            max_file_size_bytes: config.max_file_size_bytes,
            session_timeout_minutes: config.session_timeout_minutes,
            max_sessions: config.max_sessions,
            max_memory_bytes: config.max_memory_bytes,
            max_session_memory_bytes: config.max_session_memory_bytes,
            max_concurrent_operations: config.max_concurrent_operations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_unique_names() {
        let regs = vec![
            ToolRegistration {
                name: "load_csv".into(),
                feature: "csv".into(),
            },
            ToolRegistration {
                name: "filter_rows".into(),
                feature: "csv".into(),
            },
        ];
        assert!(check_unique(&regs).is_ok());
    }

    #[test]
    fn rejects_duplicate_names() {
        let regs = vec![
            ToolRegistration {
                name: "load_csv".into(),
                feature: "csv".into(),
            },
            ToolRegistration {
                name: "load_csv".into(),
                feature: "json".into(),
            },
        ];
        let err = check_unique(&regs).unwrap_err();
        match err {
            ServerError::DuplicateTool {
                name,
                first,
                second,
            } => {
                assert_eq!(name, "load_csv");
                assert_eq!(first, "csv");
                assert_eq!(second, "json");
            }
        }
    }
}
