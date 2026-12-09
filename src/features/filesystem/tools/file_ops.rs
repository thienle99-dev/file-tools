//! filesystem tool group.

use super::*;

fn fs_error(error: crate::features::filesystem::paths::FsError) -> serde_json::Value {
    serde_json::json!({
        "success": false,
        "error": error.to_string(),
        "code": error.code(),
    })
}

#[tool_router(router = tool_router_filesystem, vis = "pub(crate)")]
impl CsvServer {
    #[tool(
        description = "List files and directories inside an allowed root, optionally recursively. Results are capped and report truncated."
    )]
    fn list_files(&self, Parameters(p): Parameters<ListFilesParams>) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::list_files(
            &self.fs_guard,
            &p.path,
            p.recursive.unwrap_or(false),
            p.include_hidden.unwrap_or(false),
            p.limit,
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "path": p.path,
                "entries": result.entries,
                "truncated": result.truncated,
            })),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(
        description = "Find files and directories whose name contains a query string (case-insensitive), optionally recursively."
    )]
    fn search_files(
        &self,
        Parameters(p): Parameters<SearchFilesParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::search_files(
            &self.fs_guard,
            &p.path,
            &p.query,
            p.recursive.unwrap_or(false),
            p.include_hidden.unwrap_or(false),
            p.limit,
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "path": p.path,
                "query": p.query,
                "entries": result.entries,
                "truncated": result.truncated,
            })),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(description = "Get metadata for a file or directory without returning its content.")]
    fn get_file_info(&self, Parameters(p): Parameters<PathParams>) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::get_file_info(&self.fs_guard, &p.path) {
            Ok(info) => Json(serde_json::json!({"success": true, "info": info})),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(
        description = "Read a UTF-8 text file inside an allowed root. Rejects files over the byte limit or invalid UTF-8."
    )]
    fn read_file(&self, Parameters(p): Parameters<ReadFileParams>) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::read_file(&self.fs_guard, &p.path, p.max_bytes) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "path": result.path,
                "content": result.content,
                "bytes": result.bytes,
            })),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(
        description = "Write a UTF-8 text file atomically. Refuses to replace an existing file unless overwrite is true."
    )]
    fn write_file(&self, Parameters(p): Parameters<WriteFileParams>) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::write_file(
            &self.coordinator,
            &self.fs_guard,
            &p.path,
            &p.content,
            p.create_parents.unwrap_or(false),
            p.overwrite.unwrap_or(false),
        ) {
            Ok(bytes) => Json(serde_json::json!({
                "success": true,
                "path": p.path,
                "bytes": bytes,
            })),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(
        description = "Create a directory inside an allowed root; parent directories are created by default."
    )]
    fn create_directory(
        &self,
        Parameters(p): Parameters<CreateDirectoryParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::create_directory(
            &self.fs_guard,
            &p.path,
            p.create_parents.unwrap_or(true),
        ) {
            Ok((path, created)) => Json(serde_json::json!({
                "success": true,
                "path": path,
                "created": created,
            })),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(
        description = "Copy one regular file atomically. Refuses to replace an existing destination unless overwrite is true."
    )]
    fn copy_file(&self, Parameters(p): Parameters<CopyFileParams>) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::copy_file(
            &self.coordinator,
            &self.fs_guard,
            &p.source_path,
            &p.destination_path,
            p.overwrite.unwrap_or(false),
        ) {
            Ok((source_path, destination_path, bytes)) => Json(serde_json::json!({
                "success": true,
                "source_path": source_path,
                "destination_path": destination_path,
                "bytes": bytes,
            })),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(
        description = "Move or rename one regular file. Refuses to replace an existing destination unless overwrite is true."
    )]
    fn move_file(&self, Parameters(p): Parameters<MoveFileParams>) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::move_file(
            &self.coordinator,
            &self.fs_guard,
            &p.source_path,
            &p.destination_path,
            p.overwrite.unwrap_or(false),
        ) {
            Ok((source_path, destination_path)) => Json(serde_json::json!({
                "success": true,
                "source_path": source_path,
                "destination_path": destination_path,
            })),
            Err(error) => Json(fs_error(error)),
        }
    }

    #[tool(
        description = "Delete one regular file inside an allowed root. Requires confirm: true; directories and symlinks are refused."
    )]
    fn delete_file(&self, Parameters(p): Parameters<DeleteFileParams>) -> Json<serde_json::Value> {
        match crate::features::filesystem::ops::delete_file(&self.fs_guard, &p.path, p.confirm) {
            Ok(path) => Json(serde_json::json!({"success": true, "path": path})),
            Err(error) => Json(fs_error(error)),
        }
    }
}
