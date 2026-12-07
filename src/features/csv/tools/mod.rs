//! MCP adapter for the CSV feature.
//!
//! Owns the schema, input validation, output formatting and MCP error mapping.
//! Tool names and schemas follow the compatibility matrix.

pub mod dto;

mod autosave;
mod csv_data;
mod csv_history;
mod csv_persistence;
mod csv_transform;

use std::sync::Arc;

use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ServerHandler};
use schemars::JsonSchema;
use serde::Serialize;

use crate::config::Config;
use crate::features::csv::engine::transformations as tf;
use crate::features::csv::service::{CsvService, ServiceError};
use crate::features::csv::session::manager::SessionManager;
use crate::features::excel::WorkbookManager;
use crate::features::pbix::PbixManager;
use crate::server::ServerInfo;
use crate::shared::file_io::write_coordinator::WriteCoordinator;

use dto::*;

/// Shared MCP adapter surface used by feature-owned tool modules.
pub(crate) mod prelude {
    pub(crate) use super::dto::*;
    pub(crate) use super::{
        archive_result, cell_tool_response, decode_hex, error_code_from_message, CsvServer,
    };
    pub(crate) use rmcp::handler::server::wrapper::{Json, Parameters};
    pub(crate) use rmcp::{tool, tool_router};
    pub(crate) use serde::Serialize;
    pub(crate) use serde_json;
}

/// Shared server state, passed into every tool.
#[derive(Clone)]
pub struct CsvServer {
    pub(crate) info: ServerInfo,
    pub(crate) service: Arc<CsvService>,
    pub(crate) sessions: Arc<SessionManager>,
    pub(crate) coordinator: Arc<WriteCoordinator>,
    pub(crate) workbooks: Arc<WorkbookManager>,
    pub(crate) pbix: Arc<PbixManager>,
}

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
    let code = error_code_from_message(&error).to_string();
    serde_json::json!({"success": false, "error": error, "code": code})
}

pub(crate) fn archive_result<T: Serialize>(result: Result<T, String>) -> Json<serde_json::Value> {
    match result {
        Ok(value) => Json(serde_json::json!({"success": true, "result": value})),
        Err(error) => Json(
            serde_json::json!({"success": false, "error": error, "code": error_code_from_message(&error)}),
        ),
    }
}

pub(crate) fn decode_hex(value: &str) -> Result<Vec<u8>, String> {
    if value.len() % 2 != 0 {
        return Err("invalid_hex: expected an even number of digits".into());
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => Ok(byte - b'0'),
                b'a'..=b'f' => Ok(byte - b'a' + 10),
                b'A'..=b'F' => Ok(byte - b'A' + 10),
                _ => Err("invalid_hex: contains a non-hex digit".to_string()),
            };
            Ok((digit(pair[0])? << 4) | digit(pair[1])?)
        })
        .collect()
}

pub(crate) fn error_code_from_message(error: &str) -> &str {
    error
        .split_once(':')
        .map(|(code, _)| code)
        .unwrap_or("validation_error")
}

/// Reads CSV from a path into a DataFrame.
fn read_csv_file(path: &str, delimiter: &str) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let mut parse = CsvParseOptions::default();
    if let Some(b) = delimiter.as_bytes().first() {
        parse = parse.with_separator(*b);
    }
    CsvReadOptions::default()
        .with_parse_options(parse)
        .try_into_reader_with_file_path(Some(path.into()))
        .map_err(|e| ServiceError::Engine(e.to_string()))?
        .finish()
        .map_err(|e| ServiceError::Engine(e.to_string()))
}

/// Reads CSV from a string.
fn read_csv_content(
    content: &str,
    delimiter: &str,
    has_header: bool,
) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let mut parse = CsvParseOptions::default();
    if let Some(b) = delimiter.as_bytes().first() {
        parse = parse.with_separator(*b);
    }
    CsvReadOptions::default()
        .with_parse_options(parse)
        .with_has_header(has_header)
        .into_reader_with_file_handle(std::io::Cursor::new(content.as_bytes().to_vec()))
        .finish()
        .map_err(|e| ServiceError::Engine(e.to_string()))
}

/// Fetch a URL body as text, enforcing a byte ceiling while streaming.
///
/// The ceiling is checked against bytes actually received, so a response without
/// `Content-Length` is still bounded (behavior contract §7.7 / plan §5).
async fn fetch_url_text(url: &str, max_bytes: u64) -> Result<String, ServiceError> {
    use futures_util::StreamExt;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| ServiceError::Engine(format!("http_client: {e}")))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| ServiceError::Engine(format!("http_request: {e}")))?;
    if !resp.status().is_success() {
        return Err(ServiceError::Engine(format!(
            "http_status: {}",
            resp.status()
        )));
    }

    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ServiceError::Engine(format!("http_body: {e}")))?;
        if body.len() as u64 + chunk.len() as u64 > max_bytes {
            return Err(ServiceError::FileTooLarge(max_bytes));
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|e| ServiceError::Engine(format!("utf8: {e}")))
}

#[tool_router(router = tool_router_core, vis = "pub(crate)")]
impl CsvServer {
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

    /// Creates a server with the effective config and a shared coordinator.
    pub fn new(config: &Config, coordinator: Arc<WriteCoordinator>) -> Self {
        let sessions = Arc::new(SessionManager::new(
            config.max_sessions,
            config.session_timeout_minutes,
            100,
            coordinator.clone(),
        ));
        let service = Arc::new(CsvService::new(sessions.clone(), coordinator.clone()));
        let workbooks = Arc::new(WorkbookManager::new(
            config.max_sessions,
            coordinator.clone(),
        ));
        let pbix = Arc::new(PbixManager::new(config.max_sessions));
        Self {
            info: ServerInfo::from_config(config),
            service,
            sessions,
            coordinator,
            workbooks,
            pbix,
        }
    }

    /// Validate a caller-supplied session before doing input I/O. New sessions
    /// are deliberately allocated only after the input has parsed successfully.
    async fn existing_load_session(
        &self,
        requested: Option<&str>,
    ) -> Result<Option<String>, ServiceError> {
        match requested {
            Some(id) => self
                .sessions
                .get(id)
                .await
                .map(|_| Some(id.to_string()))
                .map_err(ServiceError::Session),
            None => Ok(None),
        }
    }

    async fn session_after_parse(
        &self,
        existing: Option<String>,
    ) -> Result<(String, bool), ServiceError> {
        match existing {
            Some(id) => Ok((id, false)),
            None => self
                .sessions
                .create()
                .await
                .map(|id| (id, true))
                .map_err(ServiceError::Session),
        }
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
            active_sessions: self.sessions.len().await,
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
}

impl CsvServer {
    fn csv_tool_router() -> rmcp::handler::server::router::tool::ToolRouter<Self> {
        Self::tool_router_core()
            + Self::tool_router_csv_data()
            + Self::tool_router_csv_transform()
            + Self::tool_router_csv_history()
            + Self::tool_router_csv_persistence()
            + Self::tool_router_autosave()
    }

    /// Router combining every tool group into one dispatch table.
    pub fn tool_router() -> rmcp::handler::server::router::tool::ToolRouter<Self> {
        Self::csv_tool_router()
            + crate::features::excel::tools::router()
            + crate::features::text::tools::router()
            + crate::features::structured::tools::router()
            + crate::features::pbix::tools::router()
            + crate::features::report::tools::router()
    }
}

pub(crate) fn cell_tool_response(
    result: Result<serde_json::Value, String>,
) -> Json<serde_json::Value> {
    match result {
        Ok(value) => Json(serde_json::json!({"success": true, "result": value})),
        Err(error) => Json(
            serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("excel_cell_error")}),
        ),
    }
}

#[tool_handler]
impl ServerHandler for CsvServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("CSV Editor", crate::VERSION))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> CsvServer {
        let cfg = Config::from_lookup(|_| None).expect("mặc định hợp lệ");
        CsvServer::new(&cfg, Arc::new(WriteCoordinator::new()))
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
        let names: Vec<String> = CsvServer::tool_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        // Check ALL declared tools, not just a subset.
        for expected in [
            "health_check",
            "get_server_info",
            "load_excel",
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
            "read_text_file",
            "write_text_file",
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
            "read_file_lines",
            "apply_file_patch",
            "search_files",
            "diff_files",
            "get_file_info",
            "create_directory",
            "copy_file",
            "move_file",
            "delete_file",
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
