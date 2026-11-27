//! Cấu hình server và cấu hình từng nhóm chức năng.
//!
//! Theo contract cấu hình runtime trong plan §5: đọc **một lần** khi khởi
//! động, validate trước khi mở transport, và dùng chung cho loader, session
//! manager, `get_server_info` và `health_check`.

use std::env;

/// Cấu hình hiệu lực của server.
#[derive(Debug, Clone)]
pub struct Config {
    /// Trần byte dữ liệu CSV đi vào parser (`CSV_MAX_FILE_SIZE`, MiB).
    pub max_file_size_bytes: u64,
    /// TTL không hoạt động của session (`CSV_SESSION_TIMEOUT`, phút).
    pub session_timeout_minutes: u64,
    /// Số session đồng thời (`CSV_MAX_SESSIONS`).
    pub max_sessions: usize,
}

/// Lỗi cấu hình. Process phải thoát khác 0 trước khi mở transport.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{name} phải là số nguyên dương, nhận {value:?}")]
    InvalidValue { name: &'static str, value: String },
    #[error("{name} gây tràn khi đổi đơn vị, nhận {value:?}")]
    Overflow { name: &'static str, value: String },
}

const DEFAULT_MAX_FILE_SIZE_MIB: u64 = 1024;
const DEFAULT_SESSION_TIMEOUT_MINUTES: u64 = 60;
const DEFAULT_MAX_SESSIONS: usize = 100;

fn read_positive_u64(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
    default: u64,
) -> Result<u64, ConfigError> {
    match lookup(name) {
        None => Ok(default),
        Some(raw) if raw.is_empty() => Ok(default),
        Some(raw) => match raw.parse::<u64>() {
            Ok(0) => Err(ConfigError::InvalidValue { name, value: raw }),
            Ok(v) => Ok(v),
            Err(_) => Err(ConfigError::InvalidValue { name, value: raw }),
        },
    }
}

impl Config {
    /// Đọc cấu hình từ biến môi trường. Chỉ dùng mặc định khi biến vắng mặt.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| env::var(name).ok())
    }

    /// Đọc cấu hình từ một hàm tra cứu. Tách riêng để test không phải đụng
    /// biến môi trường toàn process.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let max_file_size_mib =
            read_positive_u64(&lookup, "CSV_MAX_FILE_SIZE", DEFAULT_MAX_FILE_SIZE_MIB)?;
        let max_file_size_bytes =
            max_file_size_mib
                .checked_mul(1024 * 1024)
                .ok_or_else(|| ConfigError::Overflow {
                    name: "CSV_MAX_FILE_SIZE",
                    value: max_file_size_mib.to_string(),
                })?;

        let session_timeout_minutes = read_positive_u64(
            &lookup,
            "CSV_SESSION_TIMEOUT",
            DEFAULT_SESSION_TIMEOUT_MINUTES,
        )?;

        let max_sessions_raw =
            read_positive_u64(&lookup, "CSV_MAX_SESSIONS", DEFAULT_MAX_SESSIONS as u64)?;
        let max_sessions =
            usize::try_from(max_sessions_raw).map_err(|_| ConfigError::Overflow {
                name: "CSV_MAX_SESSIONS",
                value: max_sessions_raw.to_string(),
            })?;

        Ok(Self {
            max_file_size_bytes,
            session_timeout_minutes,
            max_sessions,
        })
    }

    /// `max_file_size_mb` là tên trường tương thích với Python, tính theo MiB.
    pub fn max_file_size_mb(&self) -> u64 {
        self.max_file_size_bytes / (1024 * 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let owned: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name: &str| {
            owned
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        }
    }

    #[test]
    fn default_when_env_absent() {
        let cfg = Config::from_lookup(lookup(&[])).expect("mặc định phải hợp lệ");
        assert_eq!(cfg.max_file_size_mb(), 1024);
        assert_eq!(cfg.session_timeout_minutes, 60);
        assert_eq!(cfg.max_sessions, 100);
    }

    #[test]
    fn rejects_zero() {
        let err = Config::from_lookup(lookup(&[("CSV_MAX_SESSIONS", "0")])).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidValue { .. }));
    }

    #[test]
    fn rejects_non_numeric() {
        let err = Config::from_lookup(lookup(&[("CSV_MAX_FILE_SIZE", "invalid")])).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidValue { .. }));
    }

    #[test]
    fn rejects_negative_and_decimal() {
        for bad in ["-1", "1.5"] {
            let err = Config::from_lookup(lookup(&[("CSV_SESSION_TIMEOUT", bad)])).unwrap_err();
            assert!(
                matches!(err, ConfigError::InvalidValue { .. }),
                "phải từ chối {bad}"
            );
        }
    }

    #[test]
    fn accepts_custom_values() {
        let cfg = Config::from_lookup(lookup(&[
            ("CSV_MAX_FILE_SIZE", "1"),
            ("CSV_SESSION_TIMEOUT", "2"),
            ("CSV_MAX_SESSIONS", "3"),
        ]))
        .unwrap();
        assert_eq!(cfg.max_file_size_mb(), 1);
        assert_eq!(cfg.session_timeout_minutes, 2);
        assert_eq!(cfg.max_sessions, 3);
    }

    #[test]
    fn empty_string_uses_default() {
        let cfg = Config::from_lookup(lookup(&[("CSV_MAX_SESSIONS", "")])).unwrap();
        assert_eq!(cfg.max_sessions, 100);
    }
}
