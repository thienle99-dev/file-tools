//! Allowlist and path safety for the filesystem tools.
//!
//! Every filesystem tool resolves its target through [`PathGuard`] before
//! touching the disk. A path is accepted only when its canonical form is inside
//! one of the configured root directories. Containment is checked by path
//! components, so `/root/foo` never matches `/root/foobar`.

use std::path::{Component, Path, PathBuf};

/// Stable error codes for filesystem tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsError {
    /// The path is empty, contains NUL, contains `..`, or has no final name.
    InvalidPath(String),
    /// A search query is empty.
    InvalidQuery(String),
    /// The resolved path is outside every allowed root.
    PathNotAllowed(String),
    /// The target does not exist.
    NotFound(String),
    /// The target already exists and overwrite was not requested.
    AlreadyExists(String),
    /// The target is not a regular file.
    NotAFile(String),
    /// The target is not a directory.
    NotADirectory(String),
    /// File content is not valid UTF-8.
    InvalidUtf8(String),
    /// File content exceeds the read limit.
    FileTooLarge(String),
    /// A destructive operation was called without `confirm: true`.
    ConfirmationRequired(String),
    /// Any other I/O failure.
    Io(String),
}

impl FsError {
    /// Stable error code used in MCP responses.
    pub fn code(&self) -> &'static str {
        match self {
            FsError::InvalidPath(_) => "invalid_path",
            FsError::InvalidQuery(_) => "invalid_query",
            FsError::PathNotAllowed(_) => "path_not_allowed",
            FsError::NotFound(_) => "not_found",
            FsError::AlreadyExists(_) => "already_exists",
            FsError::NotAFile(_) => "not_a_file",
            FsError::NotADirectory(_) => "not_a_directory",
            FsError::InvalidUtf8(_) => "invalid_utf8",
            FsError::FileTooLarge(_) => "file_too_large",
            FsError::ConfirmationRequired(_) => "confirmation_required",
            FsError::Io(_) => "io_error",
        }
    }

    /// Human-readable detail without the code prefix.
    pub fn message(&self) -> &str {
        match self {
            FsError::InvalidPath(message)
            | FsError::InvalidQuery(message)
            | FsError::PathNotAllowed(message)
            | FsError::NotFound(message)
            | FsError::AlreadyExists(message)
            | FsError::NotAFile(message)
            | FsError::NotADirectory(message)
            | FsError::InvalidUtf8(message)
            | FsError::FileTooLarge(message)
            | FsError::ConfirmationRequired(message)
            | FsError::Io(message) => message,
        }
    }
}

impl std::fmt::Display for FsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for FsError {}

/// Canonical root directories that filesystem tools may touch.
#[derive(Debug, Clone)]
pub struct PathGuard {
    roots: Vec<PathBuf>,
}

impl PathGuard {
    /// Canonicalize and validate the allowed roots. Every root must exist and be
    /// a directory; duplicates are dropped.
    pub fn new(roots: Vec<PathBuf>) -> Result<Self, FsError> {
        if roots.is_empty() {
            return Err(FsError::InvalidPath("allowlist rỗng".into()));
        }
        let mut canonical = Vec::new();
        for root in roots {
            let resolved = std::fs::canonicalize(&root).map_err(|error| {
                FsError::InvalidPath(format!("thư mục gốc {}: {error}", root.display()))
            })?;
            if !resolved.is_dir() {
                return Err(FsError::InvalidPath(format!(
                    "thư mục gốc không phải thư mục: {}",
                    resolved.display()
                )));
            }
            if !canonical.contains(&resolved) {
                canonical.push(resolved);
            }
        }
        Ok(Self { roots: canonical })
    }

    /// Canonical allowed roots.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Component-wise containment check.
    fn contained(&self, path: &Path) -> bool {
        self.roots.iter().any(|root| path.starts_with(root))
    }

    /// Reject empty paths, NUL bytes, `..` components and paths without a final name.
    fn validate(&self, raw: &str) -> Result<PathBuf, FsError> {
        if raw.trim().is_empty() {
            return Err(FsError::InvalidPath("đường dẫn rỗng".into()));
        }
        if raw.contains('\0') {
            return Err(FsError::InvalidPath("đường dẫn chứa ký tự NUL".into()));
        }
        let path = PathBuf::from(raw);
        if path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(FsError::InvalidPath(
                "đường dẫn không được chứa thành phần '..'".into(),
            ));
        }
        match path.components().next_back() {
            Some(Component::Normal(_)) => Ok(path),
            _ => Err(FsError::InvalidPath(
                "đường dẫn phải trỏ tới một mục cụ thể".into(),
            )),
        }
    }

    /// Resolve an existing path and confirm it is inside an allowed root.
    ///
    /// Symlinks are followed, so a link that points outside the allowlist is
    /// rejected.
    pub fn resolve_existing(&self, raw: &str) -> Result<PathBuf, FsError> {
        let path = self.validate(raw)?;
        let canonical = std::fs::canonicalize(&path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => {
                FsError::NotFound(format!("không tìm thấy {}", path.display()))
            }
            _ => FsError::Io(error.to_string()),
        })?;
        if !self.contained(&canonical) {
            return Err(FsError::PathNotAllowed(format!(
                "{} nằm ngoài allowlist",
                canonical.display()
            )));
        }
        Ok(canonical)
    }

    /// Resolve a path that may not exist yet.
    ///
    /// The parent directory must already exist and be inside an allowed root.
    pub fn resolve_for_write(&self, raw: &str) -> Result<PathBuf, FsError> {
        let path = self.validate(raw)?;
        if path.exists() {
            return self.resolve_existing(raw);
        }
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .ok_or_else(|| FsError::InvalidPath("đường dẫn thiếu thư mục cha".into()))?;
        let canonical_parent =
            std::fs::canonicalize(parent).map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => {
                    FsError::NotFound(format!("không tìm thấy thư mục cha {}", parent.display()))
                }
                _ => FsError::Io(error.to_string()),
            })?;
        if !self.contained(&canonical_parent) {
            return Err(FsError::PathNotAllowed(format!(
                "{} nằm ngoài allowlist",
                canonical_parent.display()
            )));
        }
        let name = path
            .file_name()
            .ok_or_else(|| FsError::InvalidPath("đường dẫn thiếu tên file".into()))?;
        Ok(canonical_parent.join(name))
    }

    /// Resolve a directory path that may not exist yet, walking up to the
    /// nearest existing ancestor before checking containment.
    pub fn resolve_for_create_dir(&self, raw: &str) -> Result<PathBuf, FsError> {
        let path = self.validate(raw)?;
        if path.exists() {
            return self.resolve_existing(raw);
        }
        let mut ancestor = path.clone();
        let mut missing = Vec::new();
        loop {
            if ancestor.exists() {
                break;
            }
            let name = ancestor
                .file_name()
                .ok_or_else(|| FsError::InvalidPath("đường dẫn thiếu thư mục cha".into()))?
                .to_owned();
            missing.push(name);
            ancestor = ancestor
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .ok_or_else(|| FsError::InvalidPath("đường dẫn thiếu thư mục cha".into()))?
                .to_path_buf();
        }
        let canonical = std::fs::canonicalize(&ancestor)
            .map_err(|error| FsError::Io(format!("{}: {error}", ancestor.display())))?;
        if !self.contained(&canonical) {
            return Err(FsError::PathNotAllowed(format!(
                "{} nằm ngoài allowlist",
                canonical.display()
            )));
        }
        let mut resolved = canonical;
        for name in missing.into_iter().rev() {
            resolved.push(name);
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard(root: &Path) -> PathGuard {
        PathGuard::new(vec![root.to_path_buf()]).unwrap()
    }

    #[test]
    fn accepts_paths_inside_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("note.txt");
        std::fs::write(&file, "hi").unwrap();
        let guard = guard(dir.path());
        assert_eq!(
            guard.resolve_existing(file.to_str().unwrap()).unwrap(),
            std::fs::canonicalize(&file).unwrap()
        );
    }

    #[test]
    fn rejects_fake_prefix_and_outside_paths() {
        let dir = tempfile::tempdir().unwrap();
        let sibling = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let outside = sibling.path().join("secret.txt");
        std::fs::write(&outside, "no").unwrap();
        assert_eq!(
            guard
                .resolve_existing(outside.to_str().unwrap())
                .unwrap_err()
                .code(),
            "path_not_allowed"
        );
        // `/root/foo` must not match `/root/foobar`.
        let fake = PathBuf::from(format!("{}bar", dir.path().display()));
        std::fs::create_dir(&fake).unwrap();
        assert_eq!(
            guard
                .resolve_existing(fake.to_str().unwrap())
                .unwrap_err()
                .code(),
            "path_not_allowed"
        );
    }

    #[test]
    fn rejects_dotdot_nul_and_empty_paths() {
        let dir = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        for bad in ["", "   ", "a/../b", ".", "..", "dir/.."] {
            assert_eq!(
                guard.resolve_existing(bad).unwrap_err().code(),
                "invalid_path",
                "phải từ chối {bad:?}"
            );
        }
        assert_eq!(
            guard.resolve_existing("a\0b").unwrap_err().code(),
            "invalid_path"
        );
    }

    #[test]
    fn resolves_relative_paths_from_the_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let nested = dir.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        // Absolute path inside the root resolves.
        assert!(guard.resolve_existing(nested.to_str().unwrap()).is_ok());
        // A relative path is resolved against the process working directory, not
        // the allowed root: `Cargo.toml` exists there but lies outside the root.
        assert_eq!(
            guard.resolve_existing("Cargo.toml").unwrap_err().code(),
            "path_not_allowed"
        );
    }

    #[test]
    fn follows_internal_symlinks_but_rejects_escaping_ones() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let inside_target = dir.path().join("inside.txt");
        std::fs::write(&inside_target, "ok").unwrap();
        let outside_target = outside.path().join("outside.txt");
        std::fs::write(&outside_target, "no").unwrap();

        let inside_link = dir.path().join("inside-link");
        let outside_link = dir.path().join("outside-link");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&inside_target, &inside_link).unwrap();
            std::os::unix::fs::symlink(&outside_target, &outside_link).unwrap();
            assert_eq!(
                guard
                    .resolve_existing(inside_link.to_str().unwrap())
                    .unwrap(),
                std::fs::canonicalize(&inside_target).unwrap()
            );
            assert_eq!(
                guard
                    .resolve_existing(outside_link.to_str().unwrap())
                    .unwrap_err()
                    .code(),
                "path_not_allowed"
            );
        }
    }

    #[test]
    fn write_targets_require_an_existing_parent_inside_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let new_file = dir.path().join("new.txt");
        assert_eq!(
            guard.resolve_for_write(new_file.to_str().unwrap()).unwrap(),
            std::fs::canonicalize(dir.path()).unwrap().join("new.txt")
        );
        let escaping = outside.path().join("new.txt");
        assert_eq!(
            guard
                .resolve_for_write(escaping.to_str().unwrap())
                .unwrap_err()
                .code(),
            "path_not_allowed"
        );
        let missing_parent = dir.path().join("missing").join("new.txt");
        assert_eq!(
            guard
                .resolve_for_write(missing_parent.to_str().unwrap())
                .unwrap_err()
                .code(),
            "not_found"
        );
    }

    #[test]
    fn create_dir_walks_up_to_the_nearest_existing_ancestor() {
        let dir = tempfile::tempdir().unwrap();
        let guard = guard(dir.path());
        let deep = dir.path().join("a").join("b").join("c");
        assert_eq!(
            guard
                .resolve_for_create_dir(deep.to_str().unwrap())
                .unwrap(),
            std::fs::canonicalize(dir.path()).unwrap().join("a/b/c")
        );
    }

    #[test]
    fn rejects_roots_that_do_not_exist() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        assert_eq!(
            PathGuard::new(vec![missing]).unwrap_err().code(),
            "invalid_path"
        );
        assert_eq!(
            PathGuard::new(Vec::new()).unwrap_err().code(),
            "invalid_path"
        );
    }
}
