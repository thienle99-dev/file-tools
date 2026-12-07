//! file_ops tool group.

use super::*;

#[tool_router(router = tool_router_file_ops, vis = "pub(crate)")]
impl CsvServer {
    #[tool(
        description = "Search files by regex in a file or directory, recursively by default; skips non-UTF-8 and over-limit files."
    )]
    fn search_files(
        &self,
        Parameters(p): Parameters<SearchFilesParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::search_files(
            std::path::Path::new(&p.path),
            self.info.max_file_size_bytes,
            &p.pattern,
            p.recursive.unwrap_or(true),
            p.case_sensitive.unwrap_or(false),
            p.max_results.unwrap_or(200),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "path": p.path,
                "matches": result.matches,
                "truncated": result.truncated,
                "skipped_files": result.skipped_files,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "List files in a directory, optionally recursively and filtered by a basename glob (* and ?). Results are capped."
    )]
    fn list_files(&self, Parameters(p): Parameters<ListFilesParams>) -> Json<serde_json::Value> {
        match crate::features::text::list_files(
            std::path::Path::new(&p.directory),
            p.recursive.unwrap_or(false),
            p.pattern.as_deref().unwrap_or("*"),
            p.max_results.unwrap_or(200),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "directory": p.directory,
                "files": result.files,
                "truncated": result.truncated,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Read a bounded range of UTF-8 text lines from a file.")]
    fn read_file_lines(
        &self,
        Parameters(p): Parameters<ReadFileLinesParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::read_file_lines(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            p.start_line.unwrap_or(1),
            p.line_count.unwrap_or(200),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "lines": result.lines,
                "next_line": result.next_line,
                "total_lines": result.total_lines,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Preview or apply one exact, unique text replacement. dry_run defaults to true; apply uses an atomic write."
    )]
    fn apply_file_patch(
        &self,
        Parameters(p): Parameters<ApplyFilePatchParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::apply_file_patch(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.expected_text,
            &p.replacement_text,
            p.dry_run.unwrap_or(true),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "applied": result.applied,
                "diff": result.diff,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Compare two UTF-8 text files and return a bounded unified diff.")]
    fn diff_files(&self, Parameters(p): Parameters<DiffFilesParams>) -> Json<serde_json::Value> {
        match crate::features::text::diff_files(
            std::path::Path::new(&p.left_path),
            std::path::Path::new(&p.right_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(diff) => Json(serde_json::json!({
                "success": true,
                "left_path": p.left_path,
                "right_path": p.right_path,
                "identical": diff.is_empty(),
                "diff": diff,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Get regular file metadata; optionally include a BLAKE3 hash for bounded files."
    )]
    fn get_file_info(&self, Parameters(p): Parameters<FileInfoParams>) -> Json<serde_json::Value> {
        match crate::features::text::get_file_info(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            p.include_hash.unwrap_or(false),
        ) {
            Ok(info) => Json(serde_json::json!({"success": true, "info": info})),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Create a directory; parent directories are created by default.")]
    fn create_directory(
        &self,
        Parameters(p): Parameters<CreateDirectoryParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::create_directory(
            std::path::Path::new(&p.directory),
            p.recursive.unwrap_or(true),
        ) {
            Ok(created) => Json(serde_json::json!({
                "success": true,
                "directory": p.directory,
                "created": created,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Copy a regular file atomically; overwrite is disabled by default.")]
    fn copy_file(&self, Parameters(p): Parameters<CopyFileParams>) -> Json<serde_json::Value> {
        match crate::features::text::copy_file(
            &self.coordinator,
            std::path::Path::new(&p.source_path),
            std::path::Path::new(&p.destination_path),
            self.info.max_file_size_bytes,
            p.overwrite.unwrap_or(false),
        ) {
            Ok(bytes) => Json(serde_json::json!({
                "success": true,
                "source_path": p.source_path,
                "destination_path": p.destination_path,
                "bytes": bytes,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Move a regular file without overwriting an existing destination.")]
    fn move_file(&self, Parameters(p): Parameters<MoveFileParams>) -> Json<serde_json::Value> {
        match crate::features::text::move_file(
            &self.coordinator,
            std::path::Path::new(&p.source_path),
            std::path::Path::new(&p.destination_path),
        ) {
            Ok(()) => Json(serde_json::json!({
                "success": true,
                "source_path": p.source_path,
                "destination_path": p.destination_path,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Preview or delete one regular file; dry_run defaults to true.")]
    fn delete_file(&self, Parameters(p): Parameters<DeleteFileParams>) -> Json<serde_json::Value> {
        match crate::features::text::delete_file(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            p.dry_run.unwrap_or(true),
        ) {
            Ok((deleted, bytes)) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "deleted": deleted,
                "bytes": bytes,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Read a bounded byte range from any regular file and return hexadecimal data."
    )]
    fn read_file_bytes(
        &self,
        Parameters(p): Parameters<ReadFileBytesParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::read_file_bytes(
            std::path::Path::new(&p.file_path),
            p.offset.unwrap_or(0),
            p.byte_count.unwrap_or(4096),
        ) {
            Ok(bytes) => {
                Json(serde_json::json!({"success": true, "file_path": p.file_path, "bytes": bytes}))
            }
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Find files containing a regex match and return one result per matching file."
    )]
    fn find_files_by_content(
        &self,
        Parameters(p): Parameters<FindFilesByContentParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::find_files_by_content(
            std::path::Path::new(&p.path),
            self.info.max_file_size_bytes,
            &p.pattern,
            p.recursive.unwrap_or(true),
            p.case_sensitive.unwrap_or(false),
            p.max_results.unwrap_or(200),
        ) {
            Ok(result) => Json(serde_json::json!({"success": true, "result": result})),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Read up to 50 UTF-8 files in one call under the server's total byte limit."
    )]
    fn batch_read_files(
        &self,
        Parameters(p): Parameters<BatchReadFilesParams>,
    ) -> Json<serde_json::Value> {
        let paths = p
            .file_paths
            .iter()
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>();
        match crate::features::text::batch_read_files(&paths, self.info.max_file_size_bytes) {
            Ok(files) => Json(serde_json::json!({"success": true, "files": files})),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Preview or apply up to 50 unique-file exact-match patches; all patches are checked before writes."
    )]
    fn batch_apply_patches(
        &self,
        Parameters(p): Parameters<BatchApplyPatchesParams>,
    ) -> Json<serde_json::Value> {
        let patches = p
            .patches
            .into_iter()
            .map(|patch| crate::features::text::TextPatch {
                path: patch.file_path.into(),
                expected_text: patch.expected_text,
                replacement_text: patch.replacement_text,
            })
            .collect::<Vec<_>>();
        match crate::features::text::batch_apply_patches(
            &self.coordinator,
            &patches,
            self.info.max_file_size_bytes,
            p.dry_run.unwrap_or(true),
        ) {
            Ok(result) => Json(serde_json::json!({"success": true, "patches": result})),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "List a directory tree with depth and entry caps; symbolic links are not followed."
    )]
    fn get_directory_tree(
        &self,
        Parameters(p): Parameters<DirectoryTreeParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::get_directory_tree(
            std::path::Path::new(&p.directory),
            p.max_depth.unwrap_or(5),
            p.max_entries.unwrap_or(500),
        ) {
            Ok(tree) => Json(serde_json::json!({"success": true, "tree": tree})),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Preview or create/extract bounded ZIP archives; extraction rejects unsafe paths and symlinks."
    )]
    fn archive_files(
        &self,
        Parameters(p): Parameters<ArchiveFilesParams>,
    ) -> Json<serde_json::Value> {
        let sources = p
            .source_paths
            .iter()
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>();
        let destination = p.destination_directory.as_deref().map(std::path::Path::new);
        match crate::features::text::archive_files(
            &self.coordinator,
            &p.operation,
            std::path::Path::new(&p.archive_path),
            &sources,
            destination,
            self.info.max_file_size_bytes,
            p.dry_run.unwrap_or(true),
            p.overwrite.unwrap_or(false),
        ) {
            Ok(result) => Json(serde_json::json!({"success": true, "result": result})),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }
}
