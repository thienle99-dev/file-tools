use schemars::JsonSchema;

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct TextPathParams {
    pub file_path: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct WriteTextParams {
    pub file_path: String,
    pub content: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct MarkdownSectionParams {
    pub file_path: String,
    pub heading: String,
    /// One-based occurrence when the heading title is repeated.
    #[serde(default)]
    pub occurrence: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReplaceMarkdownSectionParams {
    pub file_path: String,
    pub heading: String,
    pub content: String,
    #[serde(default)]
    pub occurrence: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct SearchMarkdownParams {
    pub file_path: String,
    pub query: String,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ListFilesParams {
    pub directory: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct SearchFilesParams {
    pub path: String,
    pub pattern: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReadFileLinesParams {
    pub file_path: String,
    #[serde(default)]
    pub start_line: Option<usize>,
    #[serde(default)]
    pub line_count: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ApplyFilePatchParams {
    pub file_path: String,
    pub expected_text: String,
    pub replacement_text: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct DiffFilesParams {
    pub left_path: String,
    pub right_path: String,
    #[serde(default)]
    pub context_lines: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct FileInfoParams {
    pub file_path: String,
    #[serde(default)]
    pub include_hash: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CreateDirectoryParams {
    pub directory: String,
    #[serde(default)]
    pub recursive: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CopyFileParams {
    pub source_path: String,
    pub destination_path: String,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct MoveFileParams {
    pub source_path: String,
    pub destination_path: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct DeleteFileParams {
    pub file_path: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReadFileBytesParams {
    pub file_path: String,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub byte_count: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct FindFilesByContentParams {
    pub path: String,
    pub pattern: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct BatchReadFilesParams {
    pub file_paths: Vec<String>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct FilePatchChange {
    pub file_path: String,
    pub expected_text: String,
    pub replacement_text: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct BatchApplyPatchesParams {
    pub patches: Vec<FilePatchChange>,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ArchiveFilesParams {
    /// `create` or `extract`.
    pub operation: String,
    pub archive_path: String,
    #[serde(default)]
    pub source_paths: Vec<String>,
    #[serde(default)]
    pub destination_directory: Option<String>,
    #[serde(default)]
    pub dry_run: Option<bool>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct InspectArchiveParams {
    pub archive_path: String,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ListArchiveEntriesParams {
    pub archive_path: String,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ExtractArchiveParams {
    pub archive_path: String,
    pub destination_directory: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ExtractArchiveEntryParams {
    pub archive_path: String,
    pub entry_path: String,
    pub destination_path: String,
    #[serde(default)]
    pub overwrite: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReadArchiveEntryParams {
    pub archive_path: String,
    pub entry_path: String,
    #[serde(default)]
    pub max_bytes: Option<u64>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct ReplaceArchiveEntryParams {
    pub archive_path: String,
    pub entry_path: String,
    pub content: String,
    /// `utf-8` or `hex`.
    #[serde(default)]
    pub encoding: Option<String>,
    #[serde(default)]
    pub dry_run: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct PackArchiveParams {
    pub source_directory: String,
    pub archive_path: String,
    #[serde(default)]
    pub recursive: Option<bool>,
    #[serde(default)]
    pub dry_run: Option<bool>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}
#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct CompareArchivesParams {
    pub left_path: String,
    pub right_path: String,
}

#[derive(Debug, serde::Deserialize, JsonSchema)]
pub struct DirectoryTreeParams {
    pub directory: String,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub max_entries: Option<usize>,
}
