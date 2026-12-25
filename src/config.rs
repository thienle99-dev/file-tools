//! Server configuration and per-feature configuration.
//!
//! Per the runtime configuration contract in plan §5: read **once** at startup,
//! validate before opening the transport, and share across the loader, session
//! manager, `get_server_info` and `health_check`.

use std::env;
use std::path::PathBuf;

/// Effective server configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Byte cap for CSV data entering the parser (`CSV_MAX_FILE_SIZE`, MiB).
    pub max_file_size_bytes: u64,
    /// Session inactivity TTL (`CSV_SESSION_TIMEOUT`, minutes).
    pub session_timeout_minutes: u64,
    /// Number of concurrent sessions (`CSV_MAX_SESSIONS`).
    pub max_sessions: usize,
    /// Canonical root directories the filesystem tools may touch
    /// (`FILE_ALLOWED_ROOTS`; defaults to the working directory at startup).
    pub allowed_roots: Vec<PathBuf>,
    /// Process-wide memory budget for heavy operations (`FILE_MAX_MEMORY_MB`).
    /// `None` keeps the previous behaviour of no budget.
    pub max_memory_bytes: Option<u64>,
    /// Per-session memory budget (`CSV_MAX_SESSION_MEMORY_MB`). `None` keeps
    /// the previous behaviour.
    pub max_session_memory_bytes: Option<u64>,
    /// Concurrent heavy operations (`FILE_MAX_CONCURRENT_OPERATIONS`). `None`
    /// keeps the previous behaviour of no limit.
    pub max_concurrent_operations: Option<usize>,
}

/// Configuration error. The process must exit non-zero before opening the transport.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{name} phải là số nguyên dương, nhận {value:?}")]
    InvalidValue { name: &'static str, value: String },
    #[error("{name} gây tràn khi đổi đơn vị, nhận {value:?}")]
    Overflow { name: &'static str, value: String },
    #[error("{name} chứa thư mục gốc không hợp lệ: {value}")]
    InvalidRoot { name: &'static str, value: String },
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

/// Reads an optional positive `u64`. Absent or empty keeps `None`; `0`,
/// non-numeric and negative values are rejected.
fn read_optional_positive_u64(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<Option<u64>, ConfigError> {
    match lookup(name) {
        None => Ok(None),
        Some(raw) if raw.is_empty() => Ok(None),
        Some(raw) => match raw.parse::<u64>() {
            Ok(0) => Err(ConfigError::InvalidValue { name, value: raw }),
            Ok(v) => Ok(Some(v)),
            Err(_) => Err(ConfigError::InvalidValue { name, value: raw }),
        },
    }
}

/// Reads an optional MiB value and converts it to bytes, rejecting overflow.
fn read_optional_mib(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<Option<u64>, ConfigError> {
    let Some(mib) = read_optional_positive_u64(lookup, name)? else {
        return Ok(None);
    };
    mib.checked_mul(1024 * 1024)
        .map(Some)
        .ok_or_else(|| ConfigError::Overflow {
            name,
            value: mib.to_string(),
        })
}

/// Parse `FILE_ALLOWED_ROOTS` into canonical root directories.
///
/// Entries are separated by `:` on Unix and `;` on Windows. Relative entries are
/// resolved from the working directory at startup. When the variable is absent
/// or empty, only the working directory is allowed.
fn read_allowed_roots(
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<Vec<PathBuf>, ConfigError> {
    const NAME: &str = "FILE_ALLOWED_ROOTS";
    let working_directory = env::current_dir().map_err(|error| ConfigError::InvalidRoot {
        name: NAME,
        value: error.to_string(),
    })?;
    let separator = if cfg!(windows) { ';' } else { ':' };
    let raw = lookup(NAME).unwrap_or_default();
    let mut roots = Vec::new();
    for entry in raw.split(separator) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let path = PathBuf::from(entry);
        let absolute = if path.is_absolute() {
            path
        } else {
            working_directory.join(path)
        };
        let canonical =
            std::fs::canonicalize(&absolute).map_err(|error| ConfigError::InvalidRoot {
                name: NAME,
                value: format!("{}: {error}", absolute.display()),
            })?;
        if !canonical.is_dir() {
            return Err(ConfigError::InvalidRoot {
                name: NAME,
                value: format!("không phải thư mục: {}", canonical.display()),
            });
        }
        if !roots.contains(&canonical) {
            roots.push(canonical);
        }
    }
    if roots.is_empty() {
        let canonical = std::fs::canonicalize(&working_directory).unwrap_or(working_directory);
        roots.push(canonical);
    }
    Ok(roots)
}

impl Config {
    /// Read configuration from environment variables. Use defaults only when a variable is absent.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| env::var(name).ok())
    }

    /// Read configuration from a lookup function. Kept separate so tests don't have to touch
    /// process-wide environment variables.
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

        let allowed_roots = read_allowed_roots(&lookup)?;

        let max_memory_bytes = read_optional_mib(&lookup, "FILE_MAX_MEMORY_MB")?;
        let max_session_memory_bytes = read_optional_mib(&lookup, "CSV_MAX_SESSION_MEMORY_MB")?;
        let max_concurrent_operations =
            read_optional_positive_u64(&lookup, "FILE_MAX_CONCURRENT_OPERATIONS")?
                .map(|value| {
                    usize::try_from(value).map_err(|_| ConfigError::Overflow {
                        name: "FILE_MAX_CONCURRENT_OPERATIONS",
                        value: value.to_string(),
                    })
                })
                .transpose()?;

        Ok(Self {
            max_file_size_bytes,
            session_timeout_minutes,
            max_sessions,
            allowed_roots,
            max_memory_bytes,
            max_session_memory_bytes,
            max_concurrent_operations,
        })
    }

    /// `max_file_size_mb` is a Python-compatible field name, measured in MiB.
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

    #[test]
    fn allowed_roots_default_to_the_working_directory() {
        let cfg = Config::from_lookup(lookup(&[])).unwrap();
        let working_directory = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
        assert_eq!(cfg.allowed_roots, vec![working_directory]);
    }

    #[test]
    fn allowed_roots_accept_absolute_and_relative_entries() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let relative = std::env::current_dir().unwrap().join("target");
        let raw = format!(
            "{}:{}:{}",
            first.path().display(),
            second.path().display(),
            relative.display()
        );
        let cfg = Config::from_lookup(lookup(&[("FILE_ALLOWED_ROOTS", &raw)])).unwrap();
        assert_eq!(cfg.allowed_roots.len(), 3);
        assert_eq!(
            cfg.allowed_roots[0],
            std::fs::canonicalize(first.path()).unwrap()
        );
        assert_eq!(
            cfg.allowed_roots[1],
            std::fs::canonicalize(second.path()).unwrap()
        );
        assert_eq!(
            cfg.allowed_roots[2],
            std::fs::canonicalize(relative).unwrap()
        );
    }

    #[test]
    fn allowed_roots_reject_missing_directories() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let err = Config::from_lookup(lookup(&[("FILE_ALLOWED_ROOTS", missing.to_str().unwrap())]))
            .unwrap_err();
        assert!(matches!(err, ConfigError::InvalidRoot { .. }));
    }

    #[test]
    fn allowed_roots_reject_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("note.txt");
        std::fs::write(&file, "x").unwrap();
        let err = Config::from_lookup(lookup(&[("FILE_ALLOWED_ROOTS", file.to_str().unwrap())]))
            .unwrap_err();
        assert!(matches!(err, ConfigError::InvalidRoot { .. }));
    }

    #[test]
    fn resource_budgets_default_to_none() {
        let cfg = Config::from_lookup(lookup(&[])).unwrap();
        assert_eq!(cfg.max_memory_bytes, None);
        assert_eq!(cfg.max_session_memory_bytes, None);
        assert_eq!(cfg.max_concurrent_operations, None);
    }

    #[test]
    fn resource_budgets_accept_positive_values() {
        let cfg = Config::from_lookup(lookup(&[
            ("FILE_MAX_MEMORY_MB", "2048"),
            ("CSV_MAX_SESSION_MEMORY_MB", "512"),
            ("FILE_MAX_CONCURRENT_OPERATIONS", "4"),
        ]))
        .unwrap();
        assert_eq!(cfg.max_memory_bytes, Some(2048 * 1024 * 1024));
        assert_eq!(cfg.max_session_memory_bytes, Some(512 * 1024 * 1024));
        assert_eq!(cfg.max_concurrent_operations, Some(4));
    }

    #[test]
    fn resource_budgets_treat_empty_as_unset() {
        let cfg = Config::from_lookup(lookup(&[
            ("FILE_MAX_MEMORY_MB", ""),
            ("CSV_MAX_SESSION_MEMORY_MB", ""),
            ("FILE_MAX_CONCURRENT_OPERATIONS", ""),
        ]))
        .unwrap();
        assert_eq!(cfg.max_memory_bytes, None);
        assert_eq!(cfg.max_session_memory_bytes, None);
        assert_eq!(cfg.max_concurrent_operations, None);
    }

    #[test]
    fn resource_budgets_reject_zero_and_non_numeric() {
        for (name, value) in [
            ("FILE_MAX_MEMORY_MB", "0"),
            ("CSV_MAX_SESSION_MEMORY_MB", "0"),
            ("FILE_MAX_CONCURRENT_OPERATIONS", "0"),
            ("FILE_MAX_MEMORY_MB", "abc"),
            ("FILE_MAX_CONCURRENT_OPERATIONS", "-2"),
            ("CSV_MAX_SESSION_MEMORY_MB", "1.5"),
        ] {
            let err = Config::from_lookup(lookup(&[(name, value)])).unwrap_err();
            assert!(
                matches!(err, ConfigError::InvalidValue { .. }),
                "{name}={value} phải bị từ chối"
            );
        }
    }

    #[test]
    fn resource_budgets_reject_overflow() {
        let err = Config::from_lookup(lookup(&[("FILE_MAX_MEMORY_MB", "18446744073709551615")]))
            .unwrap_err();
        assert!(matches!(err, ConfigError::Overflow { .. }));
    }
}
