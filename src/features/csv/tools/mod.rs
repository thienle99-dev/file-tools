//! MCP adapter for the CSV feature.
//!
//! Owns the schema, input validation, output formatting and MCP error mapping.
//! Tool names and schemas follow the compatibility matrix.
//!
//! The neutral server state ([`FileToolsServer`]) and the discovery/registry
//! live in [`crate::features::server_state`] and [`crate::features::discovery`].
//! This module keeps the CSV core tools, the CSV router wiring and the
//! CSV/TSV/JSONL/Parquet readers plus the bounded URL fetcher in [`loaders`];
//! each tool group adapter (`csv_data`, `csv_transform`, ...) only takes
//! parameters, calls the service and formats the response.

pub mod dto;

mod autosave;
mod csv_data;
mod csv_history;
mod csv_persistence;
mod csv_transform;
mod loaders;
mod resources;

use std::sync::Arc;

use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Serialize;

use crate::features::csv::service::ServiceError;
use crate::features::discovery::tool_group;
use crate::shared::file_io::write_coordinator::WriteCoordinator;

use dto::*;

use crate::features::server_state::FileToolsServer;

pub(crate) use crate::features::adapter::error_response;

/// Result of `health_check`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HealthCheckResult {
    pub success: bool,
    pub status: String,
    pub version: String,
    pub active_sessions: usize,
    pub max_sessions: usize,
    pub session_ttl_minutes: u64,
}

/// Result of `get_server_info`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ServerInfoResult {
    pub name: String,
    pub version: String,
    pub description: String,
    pub max_file_size_mb: u64,
    pub session_timeout_minutes: u64,
    pub max_sessions: usize,
    pub capabilities: Vec<String>,
    pub supported_formats: Vec<String>,
}

/// Converts the service save status into a DTO.
fn save_info(status: Option<crate::features::csv::service::SaveStatus>) -> Option<SaveInfo> {
    status.map(|s| SaveInfo {
        success: s.success,
        dirty: s.dirty,
        error: s.error,
        code: s.code,
    })
}

/// Converts a service error into a coded error response.
fn err(e: ServiceError) -> serde_json::Value {
    serde_json::json!(ErrorResult {
        success: false,
        error: e.to_string(),
        code: e.code().to_string(),
    })
}

fn validation_error(error: String) -> serde_json::Value {
    error_response(&error, "validation_error")
}

#[tool_router(router = tool_router_core, vis = "pub(crate)")]
impl FileToolsServer {
    pub fn tool_catalog_markdown() -> String {
        let mut out = String::from("# Generated MCP tool catalog\n\nRun `file-tools --command catalog` to regenerate this file.\n\n| Tool | Group | Description |\n| --- | --- | --- |\n");
        for tool in Self::tool_router().list_all() {
            let description = tool
                .description
                .as_deref()
                .unwrap_or("")
                .replace('|', "\\|")
                .replace('\n', " ");
            out.push_str(&format!(
                "| `{}` | `{}` | {} |\n",
                tool.name,
                tool_group(&tool.name),
                description
            ));
        }
        out
    }

    /// Names exposed by the tool router, shared with startup registration and metadata.
    pub fn registered_tool_names() -> Vec<String> {
        Self::tool_router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect()
    }

    pub fn csv_tool_names() -> Vec<String> {
        Self::csv_tool_router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect()
    }

    /// Validate a caller-supplied session before doing input I/O. New sessions
    /// are deliberately allocated only after the input has parsed successfully.
    async fn existing_load_session(
        &self,
        requested: Option<&str>,
    ) -> Result<Option<String>, ServiceError> {
        match requested {
            Some(id) => self
                .csv
                .sessions
                .get(id)
                .await
                .map(|_| Some(id.to_string()))
                .map_err(ServiceError::Session),
            None => Ok(None),
        }
    }

    pub(crate) async fn session_after_parse(
        &self,
        existing: Option<String>,
    ) -> Result<(String, bool), ServiceError> {
        match existing {
            Some(id) => Ok((id, false)),
            None => self
                .csv
                .sessions
                .create()
                .await
                .map(|id| (id, true))
                .map_err(ServiceError::Session),
        }
    }

    /// Rejects a parsed frame that exceeds the configured per-session memory
    /// budget (`CSV_MAX_SESSION_MEMORY_MB`). Checked after parse and before the
    /// frame is committed, so a rejected load leaves the session untouched.
    pub(crate) fn check_session_memory(
        &self,
        frame: &polars::prelude::DataFrame,
    ) -> Result<(), ServiceError> {
        let Some(budget) = self.info.max_session_memory_bytes else {
            return Ok(());
        };
        let estimated = frame.estimated_size() as u64;
        if estimated > budget {
            return Err(ServiceError::MemoryBudgetExceeded(format!(
                "{estimated} byte > {budget} byte"
            )));
        }
        Ok(())
    }

    /// Checks the server status.
    #[tool(description = "Check the health status of the CSV Editor.")]
    async fn health_check(
        &self,
        Parameters(_): Parameters<EmptyParams>,
    ) -> Json<HealthCheckResult> {
        Json(HealthCheckResult {
            success: true,
            status: "healthy".to_string(),
            version: self.info.version.to_string(),
            active_sessions: self.csv.sessions.len().await,
            max_sessions: self.info.max_sessions,
            session_ttl_minutes: self.info.session_timeout_minutes,
        })
    }

    /// Server capability information.
    #[tool(description = "Get information about the CSV Editor capabilities.")]
    fn get_server_info(&self, Parameters(_): Parameters<EmptyParams>) -> Json<ServerInfoResult> {
        let capabilities = Self::registered_tool_names();
        Json(ServerInfoResult {
            name: self.info.name.to_string(),
            version: self.info.version.to_string(),
            description: "A comprehensive MCP server for CSV file operations and data analysis"
                .to_string(),
            max_file_size_mb: self.info.max_file_size_mb,
            session_timeout_minutes: self.info.session_timeout_minutes,
            max_sessions: self.info.max_sessions,
            capabilities,
            supported_formats: [
                "csv", "tsv", "json", "xml", "excel", "parquet", "html", "markdown", "pbix",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        })
    }

    /// Accesses the coordinator so other features share the same instance.
    pub fn coordinator(&self) -> &Arc<WriteCoordinator> {
        &self.coordinator
    }

    /// Record one read-only audit entry for a high-level analytics/validation
    /// call. Failures are ignored: the session was readable a moment ago, and
    /// audit must never turn a successful read into an error.
    pub(crate) async fn record_audit(&self, session_id: &str, operation: &str, tool: &str) {
        let _ = self
            .csv
            .service
            .record_audit(session_id, operation, serde_json::json!({"tool": tool}))
            .await;
    }
}

impl FileToolsServer {
    pub(crate) fn csv_tool_router() -> rmcp::handler::server::router::tool::ToolRouter<Self> {
        Self::tool_router_core()
            + csv_data::router()
            + csv_transform::router()
            + Self::tool_router_csv_history()
            + Self::tool_router_csv_persistence()
            + Self::tool_router_autosave()
            + Self::tool_router_csv_resources()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use rmcp::ServerHandler;

    fn server() -> FileToolsServer {
        let cfg = Config::from_lookup(|_| None).expect("mặc định hợp lệ");
        FileToolsServer::new(&cfg, Arc::new(WriteCoordinator::new()))
    }

    #[test]
    fn generated_catalog_matches_checked_in_catalog() {
        assert_eq!(
            FileToolsServer::tool_catalog_markdown(),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/tool-catalog.md"))
        );
    }

    #[test]
    fn get_info_uses_our_server_identity() {
        let s = server();
        let info = s.get_info();
        assert_eq!(info.server_info.name, "CSV Editor");
        assert_eq!(info.server_info.version, crate::VERSION);
    }

    #[test]
    fn tool_router_lists_csv_tools() {
        let names: Vec<String> = FileToolsServer::tool_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        // Check ALL declared tools, not just a subset.
        for expected in [
            "health_check",
            "get_server_info",
            "load_excel",
            "validate_excel",
            "create_excel",
            "get_workbook_info",
            "save_excel",
            "export_excel",
            "close_excel",
            "clone_workbook",
            "compare_workbooks",
            "list_sheets",
            "get_sheet_info",
            "create_sheet",
            "delete_sheet",
            "rename_sheet",
            "copy_sheet",
            "move_sheet",
            "set_sheet_visibility",
            "protect_sheet",
            "unprotect_sheet",
            "read_cell",
            "write_cell",
            "read_range",
            "write_range",
            "clear_range",
            "copy_range",
            "move_range",
            "find_cells",
            "replace_cells",
            "merge_cells",
            "unmerge_cells",
            "get_used_range",
            "insert_excel_rows",
            "delete_excel_rows",
            "insert_excel_columns",
            "delete_excel_columns",
            "set_row_height",
            "set_column_width",
            "set_row_visibility",
            "set_column_visibility",
            "format_range",
            "get_cell_format",
            "set_number_format",
            "auto_fit_columns",
            "set_conditional_formatting",
            "set_freeze_panes",
            "set_page_layout",
            "set_print_area",
            "set_formula",
            "get_formulas",
            "validate_formulas",
            "calculate_workbook",
            "get_formula_dependencies",
            "fill_formula",
            "preview_data",
            "get_schema",
            "describe_data",
            "get_unique_values",
            "get_statistics",
            "get_column_statistics",
            "get_correlation_matrix",
            "get_value_counts",
            "detect_outliers",
            "profile_data",
            "validate_schema",
            "check_data_quality",
            "find_anomalies",
            "compare_csv_sessions",
            "load_data_file",
            "join_sessions",
            "pivot_table",
            "pdf_info",
            "extract_pdf_text",
            "search_pdf_text",
            "append_text_file",
            "get_markdown_outline",
            "read_markdown_section",
            "check_markdown_links",
            "get_markdown_links",
            "validate_markdown_headings",
            "generate_markdown_toc",
            "validate_markdown_images",
            "extract_markdown_tables",
            "get_markdown_references",
            "search_markdown",
            "list_files",
            "search_files",
            "get_file_info",
            "read_file",
            "write_file",
            "create_directory",
            "copy_file",
            "move_file",
            "delete_file",
            "read_file_lines",
            "apply_file_patch",
            "diff_files",
            "read_file_bytes",
            "find_files_by_content",
            "batch_read_files",
            "batch_apply_patches",
            "get_directory_tree",
            "archive_files",
            "inspect_archive",
            "list_archive_entries",
            "extract_archive",
            "extract_archive_entry",
            "read_archive_entry",
            "replace_archive_entry",
            "pack_archive",
            "compare_archives",
            "replace_markdown_section",
            "read_json",
            "query_json",
            "patch_json",
            "validate_json",
            "format_json",
            "diff_json",
            "read_xml",
            "patch_xml",
            "load_csv",
            "load_csv_from_content",
            "load_csv_from_url",
            "get_session_info",
            "list_sessions",
            "close_session",
            "filter_rows",
            "sort_data",
            "select_columns",
            "rename_columns",
            "remove_columns",
            "add_column",
            "group_by_aggregate",
            "change_column_type",
            "fill_missing_values",
            "remove_duplicates",
            "update_column",
            "undo",
            "redo",
            "get_history",
            "restore_to_operation",
            "clear_history",
            "export_history",
            "save_csv",
            "export_csv",
            "configure_auto_save",
            "get_auto_save_status",
            "disable_auto_save",
            "trigger_manual_save",
        ] {
            assert!(
                names.contains(&expected.to_string()),
                "thiếu {expected}, có {names:?}"
            );
        }
    }
}
