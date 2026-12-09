use schemars::JsonSchema;

/// `list_files`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ListFilesParams {
    /// Directory to list.
    pub path: String,
    /// Descend into subdirectories. Defaults to false.
    #[serde(default)]
    pub recursive: Option<bool>,
    /// Include entries whose name starts with a dot. Defaults to false.
    #[serde(default)]
    pub include_hidden: Option<bool>,
    /// Maximum entries to return. Defaults to 500, capped at 5000.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `search_files`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct SearchFilesParams {
    /// Directory to search.
    pub path: String,
    /// Case-insensitive substring matched against entry names.
    pub query: String,
    /// Descend into subdirectories. Defaults to false.
    #[serde(default)]
    pub recursive: Option<bool>,
    /// Include entries whose name starts with a dot. Defaults to false.
    #[serde(default)]
    pub include_hidden: Option<bool>,
    /// Maximum entries to return. Defaults to 500, capped at 5000.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `get_file_info`, `delete_file`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct PathParams {
    pub path: String,
}

/// `read_file`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReadFileParams {
    pub path: String,
    /// Byte cap. Defaults to 10 MiB, capped at 50 MiB.
    #[serde(default)]
    pub max_bytes: Option<u64>,
}

/// `write_file`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct WriteFileParams {
    pub path: String,
    /// UTF-8 text content.
    pub content: String,
    /// Create missing parent directories. Defaults to false.
    #[serde(default)]
    pub create_parents: Option<bool>,
    /// Replace an existing file. Defaults to false.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

/// `create_directory`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CreateDirectoryParams {
    pub path: String,
    /// Create missing parent directories. Defaults to true.
    #[serde(default)]
    pub create_parents: Option<bool>,
}

/// `copy_file`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CopyFileParams {
    pub source_path: String,
    pub destination_path: String,
    /// Replace an existing destination. Defaults to false.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

/// `move_file`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct MoveFileParams {
    pub source_path: String,
    pub destination_path: String,
    /// Replace an existing destination. Defaults to false.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

/// `delete_file`.
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct DeleteFileParams {
    pub path: String,
    /// Must be true to delete. Defaults to false.
    #[serde(default)]
    pub confirm: bool,
}
