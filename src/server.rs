//! Tổng hợp đăng ký MCP từ các feature, chọn transport.
//!
//! Không chứa nghiệp vụ CSV. Kiểm tra trùng tên tool trước khi chèn route.

use std::collections::HashSet;

use crate::config::Config;

/// Lỗi khởi động server.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("tool trùng tên: {name} (feature {first} và {second})")]
    DuplicateTool {
        name: String,
        first: String,
        second: String,
    },
}

/// Đăng ký tool kèm tên feature sở hữu.
#[derive(Debug, Clone)]
pub struct ToolRegistration {
    pub name: String,
    pub feature: String,
}

/// Kiểm tra trùng tên trước khi chèn vào router.
///
/// Dừng khởi động nếu trùng, kèm tên hai feature.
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

/// Thông tin server cho `health_check` và `get_server_info`.
#[derive(Debug, Clone)]
pub struct ServerInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub max_file_size_mb: u64,
    /// Trần byte thực tế, dùng để chặn input trước khi parse.
    pub max_file_size_bytes: u64,
    pub session_timeout_minutes: u64,
    pub max_sessions: usize,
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
