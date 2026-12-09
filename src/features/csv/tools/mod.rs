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

use rmcp::handler::server::tool::ToolCallContext;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::RoleServer;
use rmcp::{tool, tool_router, ServerHandler};
use schemars::JsonSchema;
use serde::Serialize;

use crate::config::Config;
use crate::features::csv::analysis::compare::{compare_sessions, diff_frame, CompareOptions};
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
    /// Allowlist for the filesystem tools.
    pub(crate) fs_guard: Arc<crate::features::filesystem::paths::PathGuard>,
    mode: ToolMode,
    registry: Arc<ToolRegistry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    Discovery,
    Full,
}

#[derive(Debug, Clone, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchParams {
    query: String,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    include_schema: bool,
}
#[derive(Debug, Clone, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SchemaParams {
    name: String,
}
#[derive(Debug, Clone, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExecuteParams {
    name: String,
    arguments: serde_json::Value,
}

struct ToolRegistry {
    router: rmcp::handler::server::router::tool::ToolRouter<CsvServer>,
    tools: Vec<(Tool, String, Vec<String>)>,
}
impl ToolRegistry {
    fn new(router: rmcp::handler::server::router::tool::ToolRouter<CsvServer>) -> Self {
        let tools = router
            .list_all()
            .into_iter()
            .map(|t| {
                let group = tool_group(&t.name).to_string();
                let words = format!(
                    "{} {}",
                    t.name.replace('_', " "),
                    t.description.as_deref().unwrap_or("")
                )
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|s| s.len() > 1)
                .map(str::to_owned)
                .collect();
                (t, group, words)
            })
            .collect();
        Self { router, tools }
    }
}
fn tool_group(name: &str) -> &'static str {
    if name == "health_check" || name == "get_server_info" {
        "server"
    } else if matches!(
        name,
        "add_report_filter"
            | "remove_report_filter"
            | "clear_filters"
            | "set_page_filters"
            | "set_visual_filters"
            | "get_visual_interactions"
            | "set_visual_interactions"
            | "get_slicer_sync"
            | "set_slicer_sync"
            | "set_drillthrough_fields"
            | "find_field_references"
            | "replace_field_references"
            | "replace_measure_references"
            | "find_broken_references"
            | "find_orphan_resources"
            | "get_page_dependencies"
            | "apply_design_system"
            | "generate_mobile_layout"
            | "generate_dashboard"
    ) {
        "report_layout"
    } else if name.contains("excel")
        || name.contains("sheet")
        || name.contains("cell")
        || name.contains("range")
        || name.contains("formula")
        || name.contains("workbook")
    {
        "excel"
    } else if name.contains("pbix") {
        "pbix"
    } else if name.starts_with("powerbi_model_")
        || name.starts_with("powerbi_relationship_")
        || name.starts_with("powerbi_measure_")
        || name.starts_with("powerbi_dax_")
    {
        "powerbi_model"
    } else if name.starts_with("powerbi_report_") || name.starts_with("powerbi_theme_") {
        "powerbi_report"
    } else if name.contains("visual") || name.contains("report") || name.contains("bookmark") {
        "report_layout"
    } else if name.ends_with("json")
        || name.ends_with("xml")
        || name.contains("_json")
        || name.contains("_xml")
    {
        "json_xml"
    } else if name.contains("markdown") {
        "markdown"
    } else if name.contains("pdf") {
        "pdf"
    } else if name.contains("archive") || name == "pack_archive" {
        "archive"
    } else if name == "load_data_file" {
        "csv"
    } else if name.contains("file") || name.contains("directory") || name.contains("files") {
        "filesystem"
    } else {
        "csv"
    }
}

fn meta_tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "search_tools",
            "Search registered tools by name, keywords, aliases, and description.",
            rmcp::handler::server::common::schema_for_input::<SearchParams>().unwrap(),
        ),
        Tool::new(
            "get_tool_schema",
            "Get the exact input schema and usage metadata for a registered tool.",
            rmcp::handler::server::common::schema_for_input::<SchemaParams>().unwrap(),
        ),
        Tool::new(
            "execute_tool",
            "Execute one registered tool using its original handler.",
            rmcp::handler::server::common::schema_for_input::<ExecuteParams>().unwrap(),
        ),
    ]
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
    if !value.len().is_multiple_of(2) {
        return Err("invalid_hex: expected an even number of digits".into());
    }
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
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

/// Data formats accepted by `load_data_file`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DataFormat {
    Csv,
    Tsv,
    Jsonl,
    Parquet,
}

/// Resolve the format from an explicit request or the file extension.
fn resolve_data_format(path: &str, requested: Option<&str>) -> Result<DataFormat, ServiceError> {
    let name = match requested {
        Some(value) => value.to_ascii_lowercase(),
        None => std::path::Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase(),
    };
    match name.as_str() {
        "csv" => Ok(DataFormat::Csv),
        "tsv" => Ok(DataFormat::Tsv),
        "jsonl" | "ndjson" => Ok(DataFormat::Jsonl),
        "parquet" => Ok(DataFormat::Parquet),
        other => Err(ServiceError::UnsupportedFormat(other.to_string())),
    }
}

/// Read a data file into a frame, dispatching on the resolved format.
fn read_data_file(
    path: &str,
    format: DataFormat,
    delimiter: Option<&str>,
) -> Result<polars::prelude::DataFrame, ServiceError> {
    match format {
        DataFormat::Csv => read_csv_file(path, delimiter.unwrap_or(",")),
        DataFormat::Tsv => read_csv_file(path, delimiter.unwrap_or("\t")),
        DataFormat::Jsonl => read_jsonl_file(path),
        DataFormat::Parquet => read_parquet_file(path),
    }
}

/// Read JSON Lines, rejecting nested values that do not fit a table.
fn read_jsonl_file(path: &str) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let file = std::fs::File::open(path).map_err(|e| ServiceError::InvalidJsonl(e.to_string()))?;
    let frame = JsonReader::new(file)
        .with_json_format(JsonFormat::JsonLines)
        .finish()
        .map_err(|e| ServiceError::InvalidJsonl(e.to_string()))?;
    reject_nested_columns(&frame, ServiceError::UnsupportedJsonlValue)?;
    Ok(frame)
}

/// Read Parquet, rejecting nested columns that do not fit a table.
fn read_parquet_file(path: &str) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let file =
        std::fs::File::open(path).map_err(|e| ServiceError::InvalidParquet(e.to_string()))?;
    let frame = ParquetReader::new(file)
        .finish()
        .map_err(|e| ServiceError::InvalidParquet(e.to_string()))?;
    reject_nested_columns(&frame, ServiceError::UnsupportedParquetDtype)?;
    Ok(frame)
}

fn reject_nested_columns(
    frame: &polars::prelude::DataFrame,
    make: fn(String) -> ServiceError,
) -> Result<(), ServiceError> {
    use polars::prelude::DataType;

    for column in frame.columns() {
        if matches!(column.dtype(), DataType::List(_) | DataType::Struct(_)) {
            return Err(make(column.name().to_string()));
        }
    }
    Ok(())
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

    /// Creates a server with the effective config and a shared coordinator.
    pub fn new(config: &Config, coordinator: Arc<WriteCoordinator>) -> Self {
        Self::new_with_mode(config, coordinator, ToolMode::Discovery)
    }

    pub fn new_with_mode(
        config: &Config,
        coordinator: Arc<WriteCoordinator>,
        mode: ToolMode,
    ) -> Self {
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
        let fs_guard = Arc::new(
            crate::features::filesystem::paths::PathGuard::new(config.allowed_roots.clone())
                .expect("config đã kiểm tra thư mục gốc"),
        );
        let registry = Arc::new(ToolRegistry::new(Self::tool_router()));
        Self {
            info: ServerInfo::from_config(config),
            service,
            sessions,
            coordinator,
            workbooks,
            pbix,
            fs_guard,
            mode,
            registry,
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

    /// Record one read-only audit entry for a high-level analytics/validation
    /// call. Failures are ignored: the session was readable a moment ago, and
    /// audit must never turn a successful read into an error.
    pub(crate) async fn record_audit(&self, session_id: &str, operation: &str, tool: &str) {
        let _ = self
            .service
            .record_audit(session_id, operation, serde_json::json!({"tool": tool}))
            .await;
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
            + crate::features::filesystem::tools::router()
            + crate::features::pdf::tools::router()
            + crate::features::text::tools::router()
            + crate::features::structured::tools::router()
            + crate::features::pbix::tools::router()
            + crate::features::powerbi_model::tools::router()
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

impl ServerHandler for CsvServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("CSV Editor", crate::VERSION))
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, rmcp::ErrorData>> + Send + '_
    {
        let tools = if self.mode == ToolMode::Full {
            self.registry
                .tools
                .iter()
                .map(|(t, _, _)| t.clone())
                .collect()
        } else {
            meta_tools()
        };
        std::future::ready(Ok(ListToolsResult {
            tools,
            ..Default::default()
        }))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        if self.mode == ToolMode::Full {
            self.registry
                .tools
                .iter()
                .find(|(t, _, _)| t.name == name)
                .map(|(t, _, _)| t.clone())
        } else {
            meta_tools().into_iter().find(|t| t.name == name)
        }
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        if self.mode == ToolMode::Full {
            // Expose the request's cancellation token to the CSV service so a
            // mutation can stop before it commits when the client cancels.
            let ct = context.ct.clone();
            return crate::features::csv::service::REQUEST_CANCELLATION
                .scope(
                    ct,
                    self.registry
                        .router
                        .call(ToolCallContext::new(self, request, context)),
                )
                .await;
        }
        let name = request.name.to_string();
        let args = request.arguments.unwrap_or_default();
        match name.as_str() {
            "search_tools" => {
                let p: SearchParams = serde_json::from_value(serde_json::Value::Object(args))
                    .map_err(|e| rmcp::ErrorData::invalid_params(e.to_string(), None))?;
                let query = p.query.trim().to_lowercase();
                if query.is_empty() {
                    return Err(rmcp::ErrorData::invalid_params(
                        "query must not be empty",
                        None,
                    ));
                }
                if p.limit == Some(0) {
                    return Err(rmcp::ErrorData::invalid_params(
                        "limit must be greater than zero",
                        None,
                    ));
                }
                let limit = p.limit.unwrap_or(5).min(10);
                let groups = [
                    "csv",
                    "excel",
                    "pbix",
                    "powerbi_model",
                    "powerbi_report",
                    "report_layout",
                    "json_xml",
                    "markdown",
                    "filesystem",
                    "pdf",
                    "archive",
                    "server",
                ];
                if p.group.as_deref().is_some_and(|g| !groups.contains(&g)) {
                    return Err(rmcp::ErrorData::invalid_params("unknown group", None));
                }
                let group = p.group.as_deref();
                let terms = query.split_whitespace().collect::<Vec<_>>();
                let mut idf_by_term = std::collections::HashMap::<&str, f64>::new();
                for term in &terms {
                    idf_by_term.entry(term).or_insert_with(|| {
                        ((self.registry.tools.len() as f64 + 1.0)
                            / (1.0
                                + self
                                    .registry
                                    .tools
                                    .iter()
                                    .filter(|(_, _, words)| words.iter().any(|word| word == term))
                                    .count() as f64))
                            .ln()
                    });
                }
                let mut rows = self
                    .registry
                    .tools
                    .iter()
                    .filter(|(_, g, _)| group.is_none_or(|wanted| wanted == g))
                    .filter_map(|(tool, g, words)| {
                        let name_l = tool.name.to_lowercase();
                        let desc = tool.description.as_deref().unwrap_or("");
                        let exact = name_l == query;
                        let alias = name_l.replace('_', " ") == query
                            || (query == "spreadsheet" && *g == "excel")
                            || (query == "power bi" && (*g == "pbix" || *g == "report_layout"))
                            || (query == "workbook" && *g == "excel")
                            || (query == "dataframe" && *g == "csv");
                        let term_hits = terms
                            .iter()
                            .filter(|q| words.iter().any(|w| w == *q || w.contains(*q)))
                            .count();
                        let bm25 = terms
                            .iter()
                            .map(|q| {
                                let tf = words.iter().filter(|w| w.as_str() == *q).count() as f64;
                                let idf = idf_by_term.get(*q).copied().unwrap_or_default();
                                if tf > 0.0 {
                                    idf * (tf * 2.2 / (tf + 1.2))
                                } else {
                                    0.0
                                }
                            })
                            .sum::<f64>();
                        let score = if exact {
                            1e6
                        } else if alias {
                            1e5
                        } else {
                            term_hits as f64 * 100.0 + bm25
                        };
                        (score > 0.0).then(|| {
                            let mut row =
                                serde_json::json!({"name":tool.name,"description":desc,"group":g});
                            if p.include_schema {
                                row["input_schema"] =
                                    serde_json::Value::Object((*tool.input_schema).clone());
                            }
                            (score, tool.name.clone(), row)
                        })
                    })
                    .collect::<Vec<_>>();
                rows.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                let results = rows
                    .into_iter()
                    .take(limit)
                    .map(|(_, _, v)| v)
                    .collect::<Vec<_>>();
                Ok(CallToolResult::structured(serde_json::json!({"results":results})).into())
            }
            "get_tool_schema" => {
                let p: SchemaParams = serde_json::from_value(serde_json::Value::Object(args))
                    .map_err(|e| rmcp::ErrorData::invalid_params(e.to_string(), None))?;
                let (tool, group, _) = self
                    .registry
                    .tools
                    .iter()
                    .find(|(t, _, _)| t.name == p.name)
                    .ok_or_else(|| rmcp::ErrorData::invalid_params("unknown tool", None))?;
                let schema = serde_json::Value::Object((*tool.input_schema).clone());
                let required = schema
                    .get("required")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!([]));
                let mut defaults = serde_json::Map::new();
                if let Some(props) = schema
                    .get("properties")
                    .and_then(serde_json::Value::as_object)
                {
                    for (key, value) in props {
                        if let Some(d) = value.get("default") {
                            defaults.insert(key.clone(), d.clone());
                        }
                    }
                }
                let mut constraints = serde_json::Map::new();
                if let Some(props) = schema
                    .get("properties")
                    .and_then(serde_json::Value::as_object)
                {
                    for (key, value) in props {
                        let mut detail = serde_json::Map::new();
                        for field in [
                            "description",
                            "enum",
                            "minimum",
                            "maximum",
                            "minLength",
                            "maxLength",
                            "minItems",
                            "maxItems",
                            "pattern",
                        ] {
                            if let Some(v) = value.get(field) {
                                detail.insert(field.to_string(), v.clone());
                            }
                        }
                        if !detail.is_empty() {
                            constraints.insert(key.clone(), serde_json::Value::Object(detail));
                        }
                    }
                }
                Ok(CallToolResult::structured(serde_json::json!({"name":tool.name,"description":tool.description,"group":group,"input_schema":schema,"required":required,"defaults":defaults,"usage_constraints":constraints,"annotations":tool.annotations})).into())
            }
            "execute_tool" => {
                let p: ExecuteParams = serde_json::from_value(serde_json::Value::Object(args))
                    .map_err(|e| rmcp::ErrorData::invalid_params(e.to_string(), None))?;
                if matches!(
                    p.name.as_str(),
                    "search_tools" | "get_tool_schema" | "execute_tool"
                ) {
                    return Err(rmcp::ErrorData::invalid_params(
                        "meta-tools cannot be dispatched",
                        None,
                    ));
                }
                if !self.registry.tools.iter().any(|(t, _, _)| t.name == p.name) {
                    return Err(rmcp::ErrorData::invalid_params("unknown tool", None));
                }
                let arguments = p.arguments.as_object().cloned().ok_or_else(|| {
                    rmcp::ErrorData::invalid_params("arguments must be an object", None)
                })?;
                let ct = context.ct.clone();
                crate::features::csv::service::REQUEST_CANCELLATION
                    .scope(
                        ct,
                        self.registry.router.call(ToolCallContext::new(
                            self,
                            CallToolRequestParams::new(p.name).with_arguments(arguments),
                            context,
                        )),
                    )
                    .await
            }
            _ => Err(rmcp::ErrorData::invalid_params("tool not found", None)),
        }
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
    fn generated_catalog_matches_checked_in_catalog() {
        assert_eq!(
            CsvServer::tool_catalog_markdown(),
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
