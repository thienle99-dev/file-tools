//! MCP adapter for the CSV feature.
//!
//! Owns the schema, input validation, output formatting and MCP error mapping.
//! Tool names and schemas follow the compatibility matrix.

pub mod dto;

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
use crate::server::ServerInfo;
use crate::shared::file_io::write_coordinator::WriteCoordinator;

use dto::*;

/// Shared server state, passed into every tool.
#[derive(Clone)]
pub struct CsvServer {
    info: ServerInfo,
    service: Arc<CsvService>,
    sessions: Arc<SessionManager>,
    coordinator: Arc<WriteCoordinator>,
    workbooks: Arc<WorkbookManager>,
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

fn archive_result<T: Serialize>(result: Result<T, String>) -> Json<serde_json::Value> {
    match result {
        Ok(value) => Json(serde_json::json!({"success": true, "result": value})),
        Err(error) => Json(
            serde_json::json!({"success": false, "error": error, "code": error_code_from_message(&error)}),
        ),
    }
}

fn decode_hex(value: &str) -> Result<Vec<u8>, String> {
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

fn error_code_from_message(error: &str) -> &str {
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

#[tool_router]
impl CsvServer {
    /// Names exposed by the tool router, shared with startup registration and metadata.
    pub fn registered_tool_names() -> Vec<String> {
        Self::tool_router()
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
        Self {
            info: ServerInfo::from_config(config),
            service,
            sessions,
            coordinator,
            workbooks,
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
            supported_formats: ["csv", "tsv", "json", "excel", "parquet", "html", "markdown"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        })
    }

    #[tool(description = "Load every worksheet from an Excel workbook into a multi-sheet session.")]
    async fn load_excel(
        &self,
        Parameters(p): Parameters<LoadExcelParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .load(
                std::path::Path::new(&p.file_path),
                self.info.max_file_size_bytes,
            )
            .await
        {
            Ok(snapshot) => match self.workbooks.info(&snapshot.workbook_id).await {
                Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
                Err(error) => Json(serde_json::json!({"success": false, "error": error})),
            },
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("excel_read_error"),
            })),
        }
    }

    #[tool(description = "Create an in-memory workbook session with one or more empty sheets.")]
    async fn create_excel(
        &self,
        Parameters(p): Parameters<CreateExcelParams>,
    ) -> Json<serde_json::Value> {
        match self.workbooks.create(p.sheet_names).await {
            Ok(snapshot) => match self.workbooks.info(&snapshot.workbook_id).await {
                Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
                Err(error) => Json(serde_json::json!({"success": false, "error": error})),
            },
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("excel_error"),
            })),
        }
    }

    #[tool(description = "Get workbook file metadata and per-sheet dimensions and columns.")]
    async fn get_workbook_info(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        match self.workbooks.info(&p.workbook_id).await {
            Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": "invalid_workbook",
            })),
        }
    }

    #[tool(description = "Save every sheet in a workbook session to an XLSX file.")]
    async fn save_excel(
        &self,
        Parameters(p): Parameters<SaveExcelParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .save(
                &p.workbook_id,
                p.file_path.as_deref().map(std::path::Path::new),
                p.overwrite.unwrap_or(false),
            )
            .await
        {
            Ok((path, bytes)) => Json(serde_json::json!({
                "success": true,
                "workbook_id": p.workbook_id,
                "file_path": path.to_string_lossy(),
                "bytes": bytes,
            })),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("excel_write_error"),
            })),
        }
    }

    #[tool(description = "Export all sheets or one named sheet to a separate XLSX file.")]
    async fn export_excel(
        &self,
        Parameters(p): Parameters<ExportExcelParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .export(
                &p.workbook_id,
                std::path::Path::new(&p.file_path),
                p.sheet_name.as_deref(),
                p.overwrite.unwrap_or(false),
            )
            .await
        {
            Ok(bytes) => Json(serde_json::json!({
                "success": true,
                "workbook_id": p.workbook_id,
                "file_path": p.file_path,
                "sheet_name": p.sheet_name,
                "bytes": bytes,
            })),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("excel_export_error"),
            })),
        }
    }

    #[tool(description = "Close a workbook session and release its in-memory sheets.")]
    async fn close_excel(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        let closed = self.workbooks.close(&p.workbook_id).await;
        Json(serde_json::json!({
            "success": closed,
            "workbook_id": p.workbook_id,
            "closed": closed,
        }))
    }

    #[tool(description = "Clone a workbook session, including every worksheet and its data.")]
    async fn clone_workbook(
        &self,
        Parameters(p): Parameters<CloneWorkbookParams>,
    ) -> Json<serde_json::Value> {
        match self.workbooks.clone_workbook(&p.workbook_id).await {
            Ok(snapshot) => match self.workbooks.info(&snapshot.workbook_id).await {
                Ok(info) => Json(serde_json::json!({"success": true, "workbook": info})),
                Err(error) => Json(serde_json::json!({"success": false, "error": error})),
            },
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("invalid_workbook"),
            })),
        }
    }

    #[tool(
        description = "Compare worksheet names, dimensions, and cell values between workbook sessions."
    )]
    async fn compare_workbooks(
        &self,
        Parameters(p): Parameters<CompareWorkbooksParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .compare(
                &p.left_workbook_id,
                &p.right_workbook_id,
                p.max_cells.unwrap_or(1_000_000),
            )
            .await
        {
            Ok(comparison) => Json(serde_json::json!({"success": true, "comparison": comparison})),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("excel_compare_error"),
            })),
        }
    }

    #[tool(
        description = "List workbook worksheets in their current order with size and state metadata."
    )]
    async fn list_sheets(
        &self,
        Parameters(p): Parameters<WorkbookIdParams>,
    ) -> Json<serde_json::Value> {
        match self.workbooks.list_sheets(&p.workbook_id).await {
            Ok(sheets) => Json(serde_json::json!({"success": true, "result": sheets})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("invalid_workbook")}),
            ),
        }
    }

    #[tool(
        description = "Get a worksheet's used range, dimensions, columns, visibility, and protection state."
    )]
    async fn get_sheet_info(
        &self,
        Parameters(p): Parameters<SheetNameParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .get_sheet_info(&p.workbook_id, &p.sheet_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_not_found")}),
            ),
        }
    }

    #[tool(description = "Create an empty worksheet in a workbook.")]
    async fn create_sheet(
        &self,
        Parameters(p): Parameters<CreateSheetParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .create_sheet(&p.workbook_id, p.sheet_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("excel_error")}),
            ),
        }
    }

    #[tool(
        description = "Delete a worksheet; at least one worksheet must remain and one must be visible."
    )]
    async fn delete_sheet(
        &self,
        Parameters(p): Parameters<SheetNameParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .delete_sheet(&p.workbook_id, &p.sheet_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_not_found")}),
            ),
        }
    }

    #[tool(description = "Rename a worksheet while preserving its data and settings.")]
    async fn rename_sheet(
        &self,
        Parameters(p): Parameters<RenameSheetParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .rename_sheet(&p.workbook_id, &p.old_name, p.new_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_error")}),
            ),
        }
    }

    #[tool(
        description = "Copy a worksheet, including its cell data, visibility, and protection settings."
    )]
    async fn copy_sheet(
        &self,
        Parameters(p): Parameters<CopySheetParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .copy_sheet(&p.workbook_id, &p.source_name, p.new_name)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_error")}),
            ),
        }
    }

    #[tool(description = "Move a worksheet to a one-based position in the workbook.")]
    async fn move_sheet(
        &self,
        Parameters(p): Parameters<MoveSheetParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .move_sheet(&p.workbook_id, &p.sheet_name, p.position)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_error")}),
            ),
        }
    }

    #[tool(
        description = "Set a worksheet to visible, hidden, or very_hidden. A workbook must keep a visible sheet."
    )]
    async fn set_sheet_visibility(
        &self,
        Parameters(p): Parameters<SetSheetVisibilityParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .set_sheet_visibility(&p.workbook_id, &p.sheet_name, &p.visibility)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_error")}),
            ),
        }
    }

    #[tool(
        description = "Protect a worksheet with an optional password. Worksheet protection does not encrypt workbook data."
    )]
    async fn protect_sheet(
        &self,
        Parameters(p): Parameters<SheetProtectionParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .protect_sheet(&p.workbook_id, &p.sheet_name, p.password)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_error")}),
            ),
        }
    }

    #[tool(
        description = "Remove worksheet protection when the supplied password matches the session setting."
    )]
    async fn unprotect_sheet(
        &self,
        Parameters(p): Parameters<SheetProtectionParams>,
    ) -> Json<serde_json::Value> {
        match self
            .workbooks
            .unprotect_sheet(&p.workbook_id, &p.sheet_name, p.password)
            .await
        {
            Ok(sheet) => Json(serde_json::json!({"success": true, "sheet": sheet})),
            Err(error) => Json(
                serde_json::json!({"success": false, "error": error, "code": error.split(':').next().unwrap_or("sheet_error")}),
            ),
        }
    }

    #[tool(description = "Read a UTF-8 text file, including Markdown files.")]
    fn read_text_file(&self, Parameters(p): Parameters<TextPathParams>) -> Json<serde_json::Value> {
        match crate::features::text::read(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(content) => {
                Json(serde_json::json!({"success":true,"file_path":p.file_path,"content":content}))
            }
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":e.split(':').next().unwrap_or("io_error")}),
            ),
        }
    }

    #[tool(description = "Create or overwrite a UTF-8 text file, including Markdown files.")]
    fn write_text_file(
        &self,
        Parameters(p): Parameters<WriteTextParams>,
    ) -> Json<serde_json::Value> {
        if p.content.len() as u64 > self.info.max_file_size_bytes {
            return Json(
                serde_json::json!({"success":false,"error":"file_too_large","code":"file_too_large"}),
            );
        }
        match crate::features::text::write(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            &p.content,
        ) {
            Ok(()) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"bytes":p.content.len()}),
            ),
            Err(e) => Json(serde_json::json!({"success":false,"error":e,"code":"io_error"})),
        }
    }

    #[tool(description = "Append UTF-8 text to a file, creating it if missing.")]
    fn append_text_file(
        &self,
        Parameters(p): Parameters<WriteTextParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::append(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            &p.content,
            self.info.max_file_size_bytes,
        ) {
            Ok(()) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"bytes":p.content.len()}),
            ),
            Err(e) => Json(serde_json::json!({"success":false,"error":e,"code":"file_error"})),
        }
    }

    #[tool(description = "List Markdown ATX headings, their levels, and 1-based line numbers.")]
    fn get_markdown_outline(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::markdown_outline(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(headings) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"headings":headings.iter().map(|h| serde_json::json!({"level":h.level,"title":h.title,"line":h.line})).collect::<Vec<_>>()}),
            ),
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":e.split(':').next().unwrap_or("io_error")}),
            ),
        }
    }

    #[tool(
        description = "Read the body under a Markdown heading, up to the next heading of the same or higher level."
    )]
    fn read_markdown_section(
        &self,
        Parameters(p): Parameters<MarkdownSectionParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::markdown_section(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.heading,
            p.occurrence,
        ) {
            Ok(content) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"heading":p.heading,"content":content}),
            ),
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":e.split(':').next().unwrap_or("io_error")}),
            ),
        }
    }

    #[tool(
        description = "Check relative inline Markdown links in a file or directory; directories are searched recursively."
    )]
    fn check_markdown_links(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::check_markdown_links(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(links) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "valid": links.is_empty(),
                "broken_links": links,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "List inline Markdown links, including valid and external links, with source file and line."
    )]
    fn get_markdown_links(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::markdown_links(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(links) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "links": links,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Report duplicate heading titles, multiple H1 headings, and skipped heading levels with line numbers."
    )]
    fn validate_markdown_headings(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::validate_markdown_headings(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(issues) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "valid": issues.is_empty(),
                "issues": issues,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Generate a Markdown table of contents from headings without modifying the file."
    )]
    fn generate_markdown_toc(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::generate_markdown_toc(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(toc) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "toc": toc,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Find inline Markdown images with missing alt text or missing local targets."
    )]
    fn validate_markdown_images(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::validate_markdown_images(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(issues) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "valid": issues.is_empty(),
                "issues": issues,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Extract Markdown pipe tables into headers and rows.")]
    fn extract_markdown_tables(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::extract_markdown_tables(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(tables) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "tables": tables,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "List Markdown reference definitions and report reference-style links without definitions."
    )]
    fn get_markdown_references(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::get_markdown_references(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(report) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "report": report,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Search Markdown literal text in a file or recursively in a directory; defaults to case-insensitive and returns at most 200 matches."
    )]
    fn search_markdown(
        &self,
        Parameters(p): Parameters<SearchMarkdownParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::search_markdown(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.query,
            p.case_sensitive.unwrap_or(false),
            p.max_results.unwrap_or(200),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "matches": result.matches,
                "truncated": result.truncated,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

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

    #[tool(description = "Inspect a bounded ZIP or Office package archive and infer its format.")]
    fn inspect_archive(
        &self,
        Parameters(p): Parameters<InspectArchiveParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::inspect_archive(
            std::path::Path::new(&p.archive_path),
        ))
    }

    #[tool(description = "List validated entries in a bounded ZIP or Office package archive.")]
    fn list_archive_entries(
        &self,
        Parameters(p): Parameters<ListArchiveEntriesParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::list_archive_entries(
            std::path::Path::new(&p.archive_path),
        ))
    }

    #[tool(
        description = "Safely extract a ZIP archive with path traversal and symlink checks; defaults to preview."
    )]
    fn extract_archive(
        &self,
        Parameters(p): Parameters<ExtractArchiveParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::extract_archive(
            &self.coordinator,
            std::path::Path::new(&p.archive_path),
            std::path::Path::new(&p.destination_directory),
            self.info.max_file_size_bytes,
            p.dry_run.unwrap_or(true),
        ))
    }

    #[tool(description = "Extract one validated archive file atomically.")]
    fn extract_archive_entry(
        &self,
        Parameters(p): Parameters<ExtractArchiveEntryParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::extract_archive_entry(
            &self.coordinator,
            std::path::Path::new(&p.archive_path),
            &p.entry_path,
            std::path::Path::new(&p.destination_path),
            p.overwrite.unwrap_or(false),
        ))
    }

    #[tool(
        description = "Read one archive entry; UTF-8 is returned as text and binary data as hex, capped at 4 MiB."
    )]
    fn read_archive_entry(
        &self,
        Parameters(p): Parameters<ReadArchiveEntryParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::read_archive_entry(
            std::path::Path::new(&p.archive_path),
            &p.entry_path,
            p.max_bytes.unwrap_or(self.info.max_file_size_bytes),
        ))
    }

    #[tool(
        description = "Replace one file entry and atomically rebuild a validated ZIP archive; defaults to preview."
    )]
    fn replace_archive_entry(
        &self,
        Parameters(p): Parameters<ReplaceArchiveEntryParams>,
    ) -> Json<serde_json::Value> {
        let decoded = match p.encoding.as_deref().unwrap_or("utf-8") {
            "utf-8" => Ok(p.content.into_bytes()),
            "hex" => decode_hex(&p.content),
            _ => Err("invalid_encoding: expected utf-8 or hex".to_string()),
        };
        match decoded {
            Ok(content) => archive_result(crate::features::text::replace_archive_entry(
                &self.coordinator,
                std::path::Path::new(&p.archive_path),
                &p.entry_path,
                &content,
                p.dry_run.unwrap_or(true),
            )),
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":error_code_from_message(&e)}),
            ),
        }
    }

    #[tool(
        description = "Pack files from a directory into a ZIP archive, preserving relative paths; defaults to preview."
    )]
    fn pack_archive(
        &self,
        Parameters(p): Parameters<PackArchiveParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::pack_archive(
            &self.coordinator,
            std::path::Path::new(&p.source_directory),
            std::path::Path::new(&p.archive_path),
            p.recursive.unwrap_or(true),
            p.dry_run.unwrap_or(true),
            p.overwrite.unwrap_or(false),
        ))
    }

    #[tool(description = "Compare two bounded archives by entry name, size and CRC.")]
    fn compare_archives(
        &self,
        Parameters(p): Parameters<CompareArchivesParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::compare_archives(
            std::path::Path::new(&p.left_path),
            std::path::Path::new(&p.right_path),
        ))
    }

    #[tool(
        description = "Replace the body under a Markdown heading while preserving the heading and the rest of the file."
    )]
    fn replace_markdown_section(
        &self,
        Parameters(p): Parameters<ReplaceMarkdownSectionParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::replace_markdown_section(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.heading,
            p.occurrence,
            &p.content,
        ) {
            Ok(()) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "heading": p.heading,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    /// Loads a CSV file into a session.
    #[tool(description = "Load a CSV file into a session.")]
    async fn load_csv(&self, Parameters(p): Parameters<LoadCsvParams>) -> Json<serde_json::Value> {
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        // Check the size ceiling before parsing.
        match std::fs::metadata(&p.file_path) {
            Ok(m) if m.len() > self.info.max_file_size_bytes => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: format!("file vượt trần {} byte", self.info.max_file_size_bytes),
                    code: "file_too_large".to_string(),
                }));
            }
            Ok(_) => {}
            Err(e) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: e.to_string(),
                    code: "io_error".to_string(),
                }));
            }
        }

        // A supplied ID must exist, while a new slot is reserved only after parse.
        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };

        // Parse first; only write into the session after success.
        let frame = match read_csv_file(&p.file_path, &delimiter) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        let (session_id, newly_created) = match self.session_after_parse(existing_session).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        match self
            .service
            .load(&session_id, frame, Some(p.file_path.into()))
            .await
        {
            Ok(r) => Json(serde_json::json!(LoadResult {
                success: true,
                session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                column_names,
                preview,
            })),
            Err(e) => {
                if newly_created {
                    self.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }

    /// Loads CSV from string content.
    #[tool(description = "Load CSV data from string content.")]
    async fn load_csv_from_content(
        &self,
        Parameters(p): Parameters<LoadContentParams>,
    ) -> Json<serde_json::Value> {
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        if p.content.len() as u64 > self.info.max_file_size_bytes {
            return Json(serde_json::json!(ErrorResult {
                success: false,
                error: format!("content vượt trần {} byte", self.info.max_file_size_bytes),
                code: "file_too_large".to_string(),
            }));
        }

        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };

        let frame = match read_csv_content(&p.content, &delimiter, p.has_header) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        let (session_id, newly_created) = match self.session_after_parse(existing_session).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        match self.service.load(&session_id, frame, None).await {
            Ok(r) => Json(serde_json::json!(LoadResult {
                success: true,
                session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                column_names,
                preview,
            })),
            Err(e) => {
                if newly_created {
                    self.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }

    /// Loads CSV from a URL.
    #[tool(description = "Load CSV data from a URL.")]
    async fn load_csv_from_url(
        &self,
        Parameters(p): Parameters<LoadUrlParams>,
    ) -> Json<serde_json::Value> {
        let delimiter = p.delimiter.unwrap_or_else(|| ",".to_string());

        // A session ID that is given but does not exist must return an error.
        let existing_session = match self.existing_load_session(p.session_id.as_deref()).await {
            Ok(id) => id,
            Err(e) => return Json(err(e)),
        };

        // Fetch first (bounded by the size ceiling), then parse; only write into
        // the session after both succeed.
        let text = match fetch_url_text(&p.url, self.info.max_file_size_bytes).await {
            Ok(t) => t,
            Err(e) => return Json(err(e)),
        };
        let frame = match read_csv_content(&text, &delimiter, true) {
            Ok(f) => f,
            Err(e) => return Json(err(e)),
        };
        let (session_id, newly_created) = match self.session_after_parse(existing_session).await {
            Ok(session) => session,
            Err(e) => return Json(err(e)),
        };
        let column_names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect();
        let preview = tf::preview(&frame, 5);

        // Loading from a URL drops any previous overwrite target (contract §7.10).
        match self.service.load(&session_id, frame, None).await {
            Ok(r) => Json(serde_json::json!({
                "success": true,
                "session_id": session_id,
                "revision_id": r.revision_id,
                "rows": r.rows,
                "columns": r.columns,
                "column_names": column_names,
                "source_url": p.url,
                "preview": preview,
            })),
            Err(e) => {
                if newly_created {
                    self.sessions.close(&session_id).await;
                }
                Json(err(e))
            }
        }
    }

    /// Information about a session.
    #[tool(description = "Get information about a specific session.")]
    async fn get_session_info(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        let frame = match s.frame() {
            Some(f) => f,
            None => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: "no data loaded".to_string(),
                    code: "empty_dataframe".to_string(),
                }));
            }
        };
        let (rows, columns) = frame.shape();
        Json(serde_json::json!(SessionInfoResult {
            success: true,
            session_id: p.session_id,
            rows,
            columns,
            column_names: frame
                .get_column_names()
                .iter()
                .map(|c| c.to_string())
                .collect(),
            file_path: s.state.file_path.clone(),
            revisions: s.history.len(),
            can_undo: s.history.can_undo(),
            can_redo: s.history.can_redo(),
        }))
    }

    #[tool(
        description = "Preview CSV rows with head, tail, pagination, and optional column selection."
    )]
    async fn preview_data(
        &self,
        Parameters(p): Parameters<PreviewDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::inspection::preview_data(
            &frame,
            p.columns.as_deref(),
            p.offset.unwrap_or(0),
            p.limit.unwrap_or(20),
            p.head_rows.unwrap_or(5),
            p.tail_rows.unwrap_or(5),
        ) {
            Ok(data) => {
                Json(serde_json::json!({"success": true, "session_id": p.session_id, "data": data}))
            }
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(
        description = "Return column names, Polars dtypes, and observed nullability for a session."
    )]
    async fn get_schema(
        &self,
        Parameters(p): Parameters<GetSchemaParams>,
    ) -> Json<serde_json::Value> {
        match self.service.frame(&p.session_id).await {
            Ok(frame) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "schema": crate::features::csv::inspection::get_schema(&frame),
            })),
            Err(error) => Json(err(error)),
        }
    }

    #[tool(
        description = "Compute per-column descriptive statistics on the first bounded number of rows."
    )]
    async fn describe_data(
        &self,
        Parameters(p): Parameters<DescribeDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::inspection::describe_data(&frame, p.max_rows.unwrap_or(100_000))
        {
            Ok(description) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "description": description,
            })),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(description = "List distinct values and occurrence counts for one column.")]
    async fn get_unique_values(
        &self,
        Parameters(p): Parameters<GetUniqueValuesParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::inspection::get_unique_values(
            &frame,
            &p.column,
            p.max_values.unwrap_or(100),
            p.include_frequency.unwrap_or(true),
        ) {
            Ok(values) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "result": values,
            })),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(description = "Compute descriptive statistics for numeric columns.")]
    async fn get_statistics(
        &self,
        Parameters(p): Parameters<GetStatisticsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analytics::get_statistics(
            &frame,
            p.columns.as_deref(),
            p.include_percentiles,
        ) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "statistics": result["statistics"], "columns_analyzed": result["columns_analyzed"], "total_rows": result["total_rows"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Compute descriptive statistics for one column.")]
    async fn get_column_statistics(
        &self,
        Parameters(p): Parameters<GetColumnStatisticsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analytics::get_column_statistics(&frame, &p.column) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "statistics": result["statistics"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Compute Pearson, Spearman, or Kendall tau-b correlations for numeric columns."
    )]
    async fn get_correlation_matrix(
        &self,
        Parameters(p): Parameters<GetCorrelationMatrixParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analytics::get_correlation_matrix(
            &frame,
            &p.method,
            p.columns.as_deref(),
            p.min_correlation,
        ) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "method": result["method"], "correlation_matrix": result["correlation_matrix"], "high_correlations": result["high_correlations"], "columns_analyzed": result["columns_analyzed"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Count typed values and a distinct null bucket for one column.")]
    async fn get_value_counts(
        &self,
        Parameters(p): Parameters<GetValueCountsParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analytics::get_value_counts(
            &frame,
            &p.column,
            p.normalize,
            p.sort,
            p.ascending,
            p.top_n,
        ) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "column": result["column"], "value_counts": result["value_counts"], "unique_values": result["unique_values"], "null_count": result["null_count"], "total_count": result["total_count"], "normalized": result["normalized"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Find numeric outliers using the IQR or z-score method.")]
    async fn detect_outliers(
        &self,
        Parameters(p): Parameters<DetectOutliersParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::analytics::detect_outliers(
            &frame,
            p.columns.as_deref(),
            &p.method,
            p.threshold,
        ) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "method": result["method"], "threshold": result["threshold"], "outliers": result["outliers"], "total_outliers": result["total_outliers"], "columns_analyzed": result["columns_analyzed"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Profile nulls, duplicate rows, distinct counts, and common values on a bounded sample."
    )]
    async fn profile_data(
        &self,
        Parameters(p): Parameters<ProfileDataParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::inspection::profile_data(&frame, p.max_rows.unwrap_or(100_000))
        {
            Ok(profile) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "profile": profile,
            })),
            Err(error) => Json(serde_json::json!({
                "success": false,
                "error": error,
                "code": error.split(':').next().unwrap_or("inspection_error"),
            })),
        }
    }

    #[tool(description = "Validate a session against per-column schema rules.")]
    async fn validate_schema(
        &self,
        Parameters(p): Parameters<ValidateSchemaParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::validation::validate_schema(&frame, &p.schema) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "is_valid": result["is_valid"], "summary": result["summary"], "validation_errors": result["validation_errors"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(description = "Check data quality using the selected validation rules.")]
    async fn check_data_quality(
        &self,
        Parameters(p): Parameters<CheckDataQualityParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::validation::check_data_quality(&frame, p.rules.as_deref()) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "quality_results": result["quality_results"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    #[tool(
        description = "Find missing, statistical, and unusual-pattern anomalies in selected columns."
    )]
    async fn find_anomalies(
        &self,
        Parameters(p): Parameters<FindAnomaliesParams>,
    ) -> Json<serde_json::Value> {
        let frame = match self.service.frame(&p.session_id).await {
            Ok(frame) => frame,
            Err(error) => return Json(err(error)),
        };
        match crate::features::csv::validation::find_anomalies(
            &frame,
            p.columns.as_deref(),
            p.sensitivity.unwrap_or(0.95),
            p.methods.as_deref(),
        ) {
            Ok(result) => Json(
                serde_json::json!({"success": true, "session_id": p.session_id, "anomalies": result["anomalies"], "columns_analyzed": result["columns_analyzed"], "methods_used": result["methods_used"], "sensitivity": result["sensitivity"]}),
            ),
            Err(error) => Json(validation_error(error)),
        }
    }

    /// Lists open sessions.
    #[tool(description = "List all active sessions.")]
    async fn list_sessions(
        &self,
        Parameters(_): Parameters<EmptyParams>,
    ) -> Json<serde_json::Value> {
        let ids = self.sessions.ids().await;
        Json(serde_json::json!({
            "success": true,
            "sessions": ids,
            "count": ids.len(),
        }))
    }

    /// Closes a session.
    #[tool(description = "Close and clean up a session.")]
    async fn close_session(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let closed = self.sessions.close(&p.session_id).await;
        Json(serde_json::json!({
            "success": closed,
            "session_id": p.session_id,
            "message": if closed { "session closed" } else { "session not found" },
        }))
    }

    /// Filters rows by conditions.
    #[tool(description = "Filter rows based on conditions.")]
    async fn filter_rows(
        &self,
        Parameters(p): Parameters<FilterRowsParams>,
    ) -> Json<serde_json::Value> {
        let before = match self.service.frame(&p.session_id).await {
            Ok(f) => f.height(),
            Err(e) => return Json(err(e)),
        };
        let conditions: Vec<(String, String, Option<serde_json::Value>)> = p
            .conditions
            .iter()
            .map(|c| (c.column.clone(), c.operator.clone(), c.value.clone()))
            .collect();
        let mode = p.mode.clone();
        let log = crate::features::csv::history::operation::record(
            "filter",
            serde_json::json!({"conditions": conditions, "mode": mode}),
        );

        match self
            .service
            .commit_with_log(&p.session_id, "filter", log, move |df| {
                tf::filter_rows(df, &conditions, &mode)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(FilterResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows_before: before,
                rows_after: r.rows,
                rows_filtered: before.saturating_sub(r.rows),
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Sort multiple columns.
    #[tool(description = "Sort data by columns.")]
    async fn sort_data(
        &self,
        Parameters(p): Parameters<SortDataParams>,
    ) -> Json<serde_json::Value> {
        let specs: Vec<(String, bool)> = p
            .columns
            .iter()
            .map(|s| (s.column.clone(), s.ascending))
            .collect();
        let log = crate::features::csv::history::operation::record(
            "sort",
            serde_json::json!({"specs": specs}),
        );
        match self
            .service
            .commit_with_log(&p.session_id, "sort", log, move |df| {
                tf::sort_data(df, &specs)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Selects columns.
    #[tool(description = "Select specific columns from the dataframe.")]
    async fn select_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "select",
            serde_json::json!({"columns": cols}),
        );
        match self
            .service
            .commit_with_log(&p.session_id, "select", log, move |df| {
                tf::select_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Renames columns.
    #[tool(description = "Rename columns in the dataframe.")]
    async fn rename_columns(
        &self,
        Parameters(p): Parameters<RenameColumnsParams>,
    ) -> Json<serde_json::Value> {
        let mapping = p.mapping.clone();
        let log = crate::features::csv::history::operation::record(
            "rename",
            serde_json::json!({"mapping": mapping}),
        );
        match self
            .service
            .commit_with_log(&p.session_id, "rename", log, move |df| {
                tf::rename_columns(df, &mapping)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Removes columns.
    #[tool(description = "Remove columns from the dataframe.")]
    async fn remove_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "remove_column",
            serde_json::json!({"columns": cols}),
        );
        match self
            .service
            .commit_with_log(&p.session_id, "remove_column", log, move |df| {
                tf::remove_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Adds a constant column or one from a formula.
    #[tool(description = "Add a new column to the dataframe.")]
    async fn add_column(
        &self,
        Parameters(p): Parameters<AddColumnParams>,
    ) -> Json<serde_json::Value> {
        // A formula is parsed against the closed grammar and compiled to a Polars
        // expression before the mutation runs.
        if let Some(formula) = &p.formula {
            let frame = match self.service.frame(&p.session_id).await {
                Ok(f) => f,
                Err(e) => return Json(err(e)),
            };
            let columns: Vec<String> = frame
                .get_column_names()
                .iter()
                .map(|c| c.to_string())
                .collect();
            let expr =
                match crate::features::csv::engine::expressions::compile_formula(formula, &columns)
                {
                    Ok(e) => e,
                    Err(e) => {
                        return Json(serde_json::json!(ErrorResult {
                            success: false,
                            error: e.to_string(),
                            code: crate::error::codes::UNSUPPORTED_EXPRESSION.to_string(),
                        }));
                    }
                };
            let name = p.name.clone();
            let log = crate::features::csv::history::operation::record(
                "add_column",
                serde_json::json!({"column": name, "formula": formula}),
            );
            return match self
                .service
                .commit_with_log(&p.session_id, "add_column", log, move |df| {
                    tf::add_formula_column(df, &name, expr)
                })
                .await
            {
                Ok(r) => Json(serde_json::json!(MutationResult {
                    success: true,
                    session_id: p.session_id,
                    revision_id: r.revision_id,
                    rows: r.rows,
                    columns: r.columns,
                    save: save_info(r.save),
                })),
                Err(e) => Json(err(e)),
            };
        }

        let name = p.name.clone();
        let value = p.value.clone().unwrap_or(serde_json::Value::Null);
        let log = crate::features::csv::history::operation::record(
            "add_column",
            serde_json::json!({"column": name, "value": value}),
        );
        match self
            .service
            .commit_with_log(&p.session_id, "add_column", log, move |df| {
                tf::add_constant_column(df, &name, &value)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Group by and aggregate.
    #[tool(description = "Group data and apply aggregation functions.")]
    async fn group_by_aggregate(
        &self,
        Parameters(p): Parameters<GroupByParams>,
    ) -> Json<serde_json::Value> {
        let group_by = p.group_by.clone();
        let aggs = p.aggregations.clone();
        let log = crate::features::csv::history::operation::record(
            "group_by",
            serde_json::json!({"group_by": group_by, "aggregations": aggs}),
        );
        match self
            .service
            .commit_with_log(&p.session_id, "group_by", log, move |df| {
                tf::group_by_aggregate(df, &group_by, &aggs)
            })
            .await
        {
            Ok(r) => {
                let frame = match self.service.frame(&p.session_id).await {
                    Ok(f) => f,
                    Err(e) => return Json(err(e)),
                };
                Json(serde_json::json!(GroupResult {
                    success: true,
                    session_id: p.session_id,
                    revision_id: r.revision_id,
                    rows: r.rows,
                    columns: frame
                        .get_column_names()
                        .iter()
                        .map(|c| c.to_string())
                        .collect(),
                    data: tf::preview(&frame, 100),
                    save: save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Change a column's data type.
    #[tool(description = "Change the data type of a column.")]
    async fn change_column_type(
        &self,
        Parameters(p): Parameters<ChangeColumnTypeParams>,
    ) -> Json<serde_json::Value> {
        let column = p.column.clone();
        let dtype = p.dtype.clone();
        let errors = p.errors.clone();
        let log = crate::features::csv::history::operation::record(
            "change_type",
            serde_json::json!({"column": column, "dtype": dtype, "errors": errors}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .service
            .commit_with_log(&p.session_id, "change_type", log, move |df| {
                let (out, change) = tf::change_column_type(df, &column, &dtype, &errors)?;
                *info_c.lock().unwrap() = Some(change);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let change = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("change info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "column": p.column,
                    "original_type": change.original_type,
                    "new_type": change.new_type,
                    "null_count_before": change.null_count_before,
                    "null_count_after": change.null_count_after,
                    "conversion_errors": change.conversion_errors,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Fill or remove missing values.
    #[tool(description = "Fill or remove missing values in a session.")]
    async fn fill_missing_values(
        &self,
        Parameters(p): Parameters<FillMissingParams>,
    ) -> Json<serde_json::Value> {
        let strategy = p.strategy.clone();
        let value = p.value.clone();
        let columns = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "fill_missing",
            serde_json::json!({"strategy": strategy, "value": value, "columns": columns}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .service
            .commit_with_log(&p.session_id, "fill_missing", log, move |df| {
                let (out, fill) =
                    tf::fill_missing_values(df, &strategy, value.as_ref(), columns.as_deref())?;
                *info_c.lock().unwrap() = Some(fill);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let fill = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("fill info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "strategy": p.strategy,
                    "rows_before": fill.rows_before,
                    "rows_after": fill.rows_after,
                    "null_counts_before": fill.null_counts_before,
                    "null_counts_after": fill.null_counts_after,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Remove duplicate rows.
    #[tool(description = "Remove duplicate rows from a session.")]
    async fn remove_duplicates(
        &self,
        Parameters(p): Parameters<RemoveDuplicatesParams>,
    ) -> Json<serde_json::Value> {
        let subset = p.subset.clone();
        let keep = p.keep.clone();
        let log = crate::features::csv::history::operation::record(
            "remove_duplicates",
            serde_json::json!({"subset": subset, "keep": keep}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .service
            .commit_with_log(&p.session_id, "remove_duplicates", log, move |df| {
                let (out, dedup) = tf::remove_duplicates(df, subset.as_deref(), &keep)?;
                *info_c.lock().unwrap() = Some(dedup);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let dedup = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("dedup info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "rows_before": dedup.rows_before,
                    "rows_after": dedup.rows_after,
                    "duplicates_removed": dedup.rows_before.saturating_sub(dedup.rows_after),
                    "subset": p.subset,
                    "keep": p.keep,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Update values in a column.
    #[tool(description = "Update values in a specific column.")]
    async fn update_column(
        &self,
        Parameters(p): Parameters<UpdateColumnParams>,
    ) -> Json<serde_json::Value> {
        let column = p.column.clone();
        let operation = p.operation.clone();
        let value = p.value.clone();
        let pattern = p.pattern.clone();
        let replacement = p.replacement.clone();
        let log = crate::features::csv::history::operation::record(
            "update_column",
            serde_json::json!({"column": column, "operation": operation, "value": value, "pattern": pattern, "replacement": replacement}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .service
            .commit_with_log(&p.session_id, "update_column", log, move |df| {
                let (out, update) = tf::update_column(
                    df,
                    &column,
                    &operation,
                    value.as_ref(),
                    pattern.as_deref(),
                    replacement.as_deref(),
                )?;
                *info_c.lock().unwrap() = Some(update);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let update = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("update info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "column": p.column,
                    "operation": p.operation,
                    "original_sample": update.original_sample,
                    "updated_sample": update.updated_sample,
                    "rows_updated": update.rows_updated,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Undo one operation.
    #[tool(description = "Undo the last operation in a session.")]
    async fn undo(&self, Parameters(p): Parameters<SessionIdParams>) -> Json<serde_json::Value> {
        match self.service.undo(&p.session_id).await {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Redo one operation.
    #[tool(description = "Redo a previously undone operation.")]
    async fn redo(&self, Parameters(p): Parameters<SessionIdParams>) -> Json<serde_json::Value> {
        match self.service.redo(&p.session_id).await {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Revision history of a session.
    #[tool(description = "Get operation history for a session.")]
    async fn get_history(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        Json(serde_json::json!(HistoryResult {
            success: true,
            session_id: p.session_id,
            revisions: s.history.list(None),
        }))
    }

    /// Restore the session to a specific revision.
    #[tool(description = "Restore the session to the state after a specific revision.")]
    async fn restore_to_operation(
        &self,
        Parameters(p): Parameters<RestoreParams>,
    ) -> Json<serde_json::Value> {
        match self
            .service
            .restore_to_operation(&p.session_id, &p.operation_id)
            .await
        {
            Ok(r) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "revision_id": r.revision_id,
                "rows": r.rows,
                "columns": r.columns,
                "save": save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Clear undo/redo while keeping the current frame.
    #[tool(description = "Clear undo/redo history while keeping the current data.")]
    async fn clear_history(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        match self.service.clear_history(&p.session_id).await {
            Ok(r) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "revision_id": r.revision_id,
                "rows": r.rows,
                "columns": r.columns,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Export the session history to JSON or CSV.
    #[tool(description = "Export the session history to a JSON or CSV file.")]
    async fn export_history(
        &self,
        Parameters(p): Parameters<ExportHistoryParams>,
    ) -> Json<serde_json::Value> {
        let path = std::path::PathBuf::from(&p.file_path);
        match self
            .service
            .export_history(&p.session_id, &path, &p.format)
            .await
        {
            Ok(key) => Json(serde_json::json!({
                "success": true,
                "session_id": p.session_id,
                "file_path": key.to_string_lossy(),
                "format": p.format,
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Writes the frame to CSV.
    #[tool(description = "Save session data to a CSV file.")]
    async fn save_csv(&self, Parameters(p): Parameters<SaveCsvParams>) -> Json<serde_json::Value> {
        let path = match p.file_path {
            Some(f) => std::path::PathBuf::from(f),
            None => {
                let handle = match self.sessions.get(&p.session_id).await {
                    Ok(h) => h,
                    Err(e) => return Json(err(ServiceError::Session(e))),
                };
                let s = handle.read().await;
                match &s.state.file_path {
                    Some(f) => std::path::PathBuf::from(f),
                    None => {
                        return Json(serde_json::json!(ErrorResult {
                            success: false,
                            error: "session không có file nguồn; cần file_path".to_string(),
                            code: "no_target".to_string(),
                        }));
                    }
                }
            }
        };

        match self.service.save(&p.session_id, &path).await {
            Ok(key) => {
                let bytes = std::fs::metadata(&key).map(|m| m.len()).unwrap_or(0);
                Json(serde_json::json!(SaveResult {
                    success: true,
                    session_id: p.session_id,
                    file_path: key.to_string_lossy().to_string(),
                    bytes,
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Exports the session data to CSV, TSV, JSON, Excel, HTML, Markdown or Parquet.
    #[tool(
        description = "Export session data to CSV, TSV, JSON, Excel, HTML, Markdown or Parquet. CSV/TSV support utf-8, utf-16, utf-16-le and utf-16-be encoding."
    )]
    async fn export_csv(
        &self,
        Parameters(p): Parameters<ExportCsvParams>,
    ) -> Json<serde_json::Value> {
        let path = std::path::PathBuf::from(&p.file_path);
        match self
            .service
            .export_with_encoding(&p.session_id, &path, &p.format, &p.encoding)
            .await
        {
            Ok(key) => {
                let bytes = std::fs::metadata(&key).map(|m| m.len()).unwrap_or(0);
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "file_path": key.to_string_lossy(),
                    "format": p.format,
                    "encoding": p.encoding,
                    "bytes": bytes,
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Accesses the coordinator so other features share the same instance.
    pub fn coordinator(&self) -> &Arc<WriteCoordinator> {
        &self.coordinator
    }

    /// Enables/disables and configures auto-save for a session.
    #[tool(description = "Configure auto-save settings for a session.")]
    async fn configure_auto_save(
        &self,
        Parameters(p): Parameters<ConfigureAutoSaveParams>,
    ) -> Json<serde_json::Value> {
        use crate::features::csv::autosave::{AutoSaveMode, AutoSaveStrategy};

        let handle = match self.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };

        let mode = match p.mode.as_deref() {
            None => None,
            Some("disabled") => Some(AutoSaveMode::Disabled),
            Some("after_operation") => Some(AutoSaveMode::AfterOperation),
            Some("periodic") => Some(AutoSaveMode::Periodic),
            Some("hybrid") => Some(AutoSaveMode::Hybrid),
            Some(other) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: format!("unsupported_mode: {other}"),
                    code: "unsupported_mode".to_string(),
                }));
            }
        };
        let strategy = match p.strategy.as_deref() {
            None => None,
            Some("overwrite") => Some(AutoSaveStrategy::Overwrite),
            Some("backup") => Some(AutoSaveStrategy::Backup),
            Some("versioned") => Some(AutoSaveStrategy::Versioned),
            Some("custom") => Some(AutoSaveStrategy::Custom),
            Some(other) => {
                return Json(serde_json::json!(ErrorResult {
                    success: false,
                    error: format!("unsupported_strategy: {other}"),
                    code: "unsupported_strategy".to_string(),
                }));
            }
        };

        let (interval, scheduler, session_id) = {
            let mut s = handle.write().await;
            s.state.autosave.enabled = p.enabled;
            if let Some(m) = mode {
                s.state.autosave.mode = m;
            }
            if let Some(st) = strategy {
                s.state.autosave.strategy = st;
            }
            if let Some(i) = p.interval_seconds {
                s.state.autosave.interval_seconds = i.max(1);
            }
            if let Some(mb) = p.max_backups {
                s.state.autosave.max_backups = mb;
            }
            if let Some(d) = p.backup_dir {
                s.state.autosave.backup_dir = d.into();
            }
            if let Some(c) = p.custom_path {
                s.state.autosave.custom_path = Some(c.into());
            }
            (
                s.state.autosave.interval_seconds,
                s.state.scheduler.clone(),
                s.state.session_id.clone(),
            )
        };

        // Timer: stop the old one first, only run when the mode needs a period.
        let needs_timer = {
            let s = handle.read().await;
            s.state.autosave.saves_periodically()
        };
        if needs_timer {
            let svc = self.service.clone();
            let sid = session_id.clone();
            scheduler
                .start(
                    std::time::Duration::from_secs(interval),
                    move || {
                        let svc = svc.clone();
                        let sid = sid.clone();
                        async move {
                            // Stop the timer if the session is already closed.
                            if svc.sessions().get(&sid).await.is_err() {
                                return crate::features::csv::autosave::scheduler::futures_tick::Tick::Break;
                            }
                            let _ = svc.periodic_save(&sid).await;
                            crate::features::csv::autosave::scheduler::futures_tick::Tick::Continue
                        }
                    },
                )
                .await;
        } else {
            scheduler.stop().await;
        }

        self.autosave_status(&p.session_id).await
    }

    /// Auto-save status of a session.
    #[tool(description = "Get auto-save status for a session.")]
    async fn get_auto_save_status(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        self.autosave_status(&p.session_id).await
    }

    async fn autosave_status(&self, session_id: &str) -> Json<serde_json::Value> {
        let handle = match self.sessions.get(session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let s = handle.read().await;
        let timer_running = s.state.scheduler.is_running().await;
        Json(serde_json::json!(AutoSaveStatusResult {
            success: true,
            session_id: session_id.to_string(),
            enabled: s.state.autosave.enabled,
            mode: format!("{:?}", s.state.autosave.mode).to_lowercase(),
            strategy: format!("{:?}", s.state.autosave.strategy).to_lowercase(),
            interval_seconds: s.state.autosave.interval_seconds,
            max_backups: s.state.autosave.max_backups,
            backup_dir: s.state.autosave.backup_dir.to_string_lossy().to_string(),
            custom_path: s
                .state
                .autosave
                .custom_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            timer_running,
            dirty_revision: s.state.dirty_revision,
        }))
    }

    /// Disables auto-save and stops the periodic timer.
    #[tool(description = "Disable auto-save for a session and stop its timer.")]
    async fn disable_auto_save(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        let handle = match self.sessions.get(&p.session_id).await {
            Ok(h) => h,
            Err(e) => return Json(err(ServiceError::Session(e))),
        };
        let scheduler = {
            let mut s = handle.write().await;
            s.state.autosave.enabled = false;
            s.state.autosave.mode = crate::features::csv::autosave::AutoSaveMode::Disabled;
            s.state.scheduler.clone()
        };
        // Stop the timer so it produces no further writes (contract §7.9).
        scheduler.stop().await;
        self.autosave_status(&p.session_id).await
    }

    /// Triggers a manual save using the configured strategy target.
    #[tool(description = "Trigger a manual save for a session.")]
    async fn trigger_manual_save(
        &self,
        Parameters(p): Parameters<SessionIdParams>,
    ) -> Json<serde_json::Value> {
        match self.service.manual_save(&p.session_id).await {
            Ok((path, status)) => Json(serde_json::json!({
                "success": status.success,
                "session_id": p.session_id,
                "save_path": path.to_string_lossy(),
                "trigger": "manual",
                "dirty": status.dirty,
                "error": status.error,
                "code": status.code,
            })),
            Err(e) => Json(err(e)),
        }
    }
    #[tool(description = "Read a cell value and its formula and format metadata.")]
    async fn read_cell(
        &self,
        Parameters(p): Parameters<ReadCellParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .read_cell(&p.workbook_id, &p.sheet_name, &p.cell)
                .await,
        )
    }
    #[tool(description = "Write a value or formula to a worksheet cell.")]
    async fn write_cell(
        &self,
        Parameters(p): Parameters<WriteCellParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .write_cell(&p.workbook_id, &p.sheet_name, &p.cell, p.value, p.formula)
                .await,
        )
    }
    #[tool(description = "Read a bounded A1-style worksheet range.")]
    async fn read_range(
        &self,
        Parameters(p): Parameters<ReadRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .read_range(&p.workbook_id, &p.sheet_name, &p.range)
                .await,
        )
    }
    #[tool(
        description = "Write a rectangular matrix beginning at the supplied A1-style range start."
    )]
    async fn write_range(
        &self,
        Parameters(p): Parameters<WriteRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .write_range(&p.workbook_id, &p.sheet_name, &p.range, p.values)
                .await,
        )
    }
    #[tool(
        description = "Clear cell values and formulas in a bounded worksheet range; optionally clear format metadata."
    )]
    async fn clear_range(
        &self,
        Parameters(p): Parameters<ClearRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .clear_range(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.range,
                    p.clear_values.unwrap_or(true),
                    p.clear_formulas.unwrap_or(true),
                    p.clear_formatting.unwrap_or(false),
                )
                .await,
        )
    }
    #[tool(description = "Copy a worksheet range to another A1-style cell.")]
    async fn copy_range(
        &self,
        Parameters(p): Parameters<CopyRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .copy_range(&p.workbook_id, &p.sheet_name, &p.range, &p.destination_cell)
                .await,
        )
    }
    #[tool(description = "Move a worksheet range to another A1-style cell.")]
    async fn move_range(
        &self,
        Parameters(p): Parameters<MoveRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .move_range(&p.workbook_id, &p.sheet_name, &p.range, &p.destination_cell)
                .await,
        )
    }
    #[tool(
        description = "Find values or formulas in a worksheet; regex search is optional and results are capped."
    )]
    async fn find_cells(
        &self,
        Parameters(p): Parameters<FindCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .find_cells(
                    &p.workbook_id,
                    &p.sheet_name,
                    p.range.as_deref(),
                    &p.search,
                    p.regex.unwrap_or(false),
                    p.case_sensitive.unwrap_or(false),
                    p.include_formulas.unwrap_or(false),
                )
                .await,
        )
    }
    #[tool(description = "Replace matching values in a worksheet, optionally using regex.")]
    async fn replace_cells(
        &self,
        Parameters(p): Parameters<ReplaceCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .replace_cells(
                    &p.workbook_id,
                    &p.sheet_name,
                    p.range.as_deref(),
                    &p.search,
                    &p.replacement,
                    p.regex.unwrap_or(false),
                    p.case_sensitive.unwrap_or(false),
                    p.include_formulas.unwrap_or(false),
                )
                .await,
        )
    }
    #[tool(description = "Merge a worksheet range.")]
    async fn merge_cells(
        &self,
        Parameters(p): Parameters<MergeCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .merge_cells(&p.workbook_id, &p.sheet_name, &p.range)
                .await,
        )
    }
    #[tool(description = "Unmerge a worksheet range.")]
    async fn unmerge_cells(
        &self,
        Parameters(p): Parameters<UnmergeCellsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .unmerge_cells(&p.workbook_id, &p.sheet_name, &p.range)
                .await,
        )
    }
    #[tool(description = "Get the worksheet's used cell range.")]
    async fn get_used_range(
        &self,
        Parameters(p): Parameters<GetUsedRangeParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_used_range(&p.workbook_id, &p.sheet_name)
                .await,
        )
    }
    #[tool(
        description = "Apply font, fill, border, alignment, and wrapping options to a bounded A1 range."
    )]
    async fn format_range(
        &self,
        Parameters(p): Parameters<FormatRangeParams>,
    ) -> Json<serde_json::Value> {
        let patch = crate::features::excel::CellFormatPatch {
            bold: p.bold,
            italic: p.italic,
            font_name: p.font_name,
            font_size: p.font_size,
            font_color: p.font_color,
            background_color: p.background_color,
            border: p.border,
            border_color: p.border_color,
            alignment: p.alignment,
            wrap_text: p.wrap_text,
        };
        cell_tool_response(
            self.workbooks
                .format_range(&p.workbook_id, &p.sheet_name, &p.range, patch)
                .await,
        )
    }
    #[tool(description = "Read the stored formatting metadata for a worksheet cell.")]
    async fn get_cell_format(
        &self,
        Parameters(p): Parameters<GetCellFormatParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_cell_format(&p.workbook_id, &p.sheet_name, &p.cell)
                .await,
        )
    }
    #[tool(
        description = "Set an Excel custom number format on an A1 range, such as currency, percentage, or date."
    )]
    async fn set_number_format(
        &self,
        Parameters(p): Parameters<SetNumberFormatParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_number_format(&p.workbook_id, &p.sheet_name, &p.range, p.number_format)
                .await,
        )
    }
    #[tool(
        description = "Estimate and persist widths for columns in the used sheet or an optional A1 range."
    )]
    async fn auto_fit_columns(
        &self,
        Parameters(p): Parameters<AutoFitColumnsParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .auto_fit_columns(&p.workbook_id, &p.sheet_name, p.range.as_deref())
                .await,
        )
    }
    #[tool(description = "Add a numeric conditional formatting rule to an A1 range.")]
    async fn set_conditional_formatting(
        &self,
        Parameters(p): Parameters<ConditionalFormattingParams>,
    ) -> Json<serde_json::Value> {
        let format = crate::features::excel::CellFormat {
            bold: p.bold.unwrap_or(false),
            font_color: p.font_color,
            background_color: p.background_color,
            ..Default::default()
        };
        cell_tool_response(
            self.workbooks
                .set_conditional_formatting(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.range,
                    &p.operator,
                    p.value,
                    p.second_value,
                    format,
                )
                .await,
        )
    }
    #[tool(
        description = "Freeze the specified number of leading rows and columns; use zero for either axis to leave it unfrozen."
    )]
    async fn set_freeze_panes(
        &self,
        Parameters(p): Parameters<FreezePanesParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_freeze_panes(&p.workbook_id, &p.sheet_name, p.rows, p.columns)
                .await,
        )
    }
    #[tool(description = "Set paper size, page orientation, and page margins in inches.")]
    async fn set_page_layout(
        &self,
        Parameters(p): Parameters<PageLayoutParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_page_layout(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.paper_size,
                    &p.orientation,
                    [
                        p.left_margin.unwrap_or(0.7),
                        p.right_margin.unwrap_or(0.7),
                        p.top_margin.unwrap_or(0.75),
                        p.bottom_margin.unwrap_or(0.75),
                    ],
                )
                .await,
        )
    }
    #[tool(description = "Set or clear the worksheet print area using an A1 range.")]
    async fn set_print_area(
        &self,
        Parameters(p): Parameters<SetPrintAreaParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_print_area(&p.workbook_id, &p.sheet_name, p.range.as_deref())
                .await,
        )
    }
    #[tool(
        description = "Write a formula into a cell or range, translating relative references across the range."
    )]
    async fn set_formula(
        &self,
        Parameters(p): Parameters<SetFormulaParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_formula(&p.workbook_id, &p.sheet_name, &p.range, &p.formula)
                .await,
        )
    }
    #[tool(description = "List formulas, optionally filtered by worksheet and A1 range.")]
    async fn get_formulas(
        &self,
        Parameters(p): Parameters<GetFormulasParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_formulas(&p.workbook_id, p.sheet_name.as_deref(), p.range.as_deref())
                .await,
        )
    }
    #[tool(description = "Validate stored formula syntax and identify circular references.")]
    async fn validate_formulas(
        &self,
        Parameters(p): Parameters<ValidateFormulasParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .validate_formulas(&p.workbook_id, p.sheet_name.as_deref())
                .await,
        )
    }
    #[tool(
        description = "Calculate formulas using arithmetic and the supported SUM, AVERAGE, MIN, MAX, COUNT, ABS, and ROUND functions."
    )]
    async fn calculate_workbook(
        &self,
        Parameters(p): Parameters<CalculateWorkbookParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .calculate_workbook(&p.workbook_id, p.sheet_name.as_deref())
                .await,
        )
    }
    #[tool(
        description = "Show direct cell references and formulas that depend on the selected cell."
    )]
    async fn get_formula_dependencies(
        &self,
        Parameters(p): Parameters<FormulaDependenciesParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .get_formula_dependencies(&p.workbook_id, &p.sheet_name, &p.cell)
                .await,
        )
    }
    #[tool(
        description = "Fill a formula from a source cell into an A1 range, adjusting relative references."
    )]
    async fn fill_formula(
        &self,
        Parameters(p): Parameters<FillFormulaParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .fill_formula(
                    &p.workbook_id,
                    &p.sheet_name,
                    &p.source_cell,
                    &p.destination_range,
                )
                .await,
        )
    }
    #[tool(
        description = "Insert one or more rows at a one-based worksheet row index; shifts cells and metadata down."
    )]
    async fn insert_excel_rows(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_rows(&p.workbook_id, &p.sheet_name, p.start, p.count, true)
                .await,
        )
    }
    #[tool(
        description = "Delete rows at a one-based worksheet row index; shifts following cells and metadata up."
    )]
    async fn delete_excel_rows(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_rows(&p.workbook_id, &p.sheet_name, p.start, p.count, false)
                .await,
        )
    }
    #[tool(
        description = "Insert one or more columns at a one-based worksheet column index; shifts cells and metadata right."
    )]
    async fn insert_excel_columns(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_columns(&p.workbook_id, &p.sheet_name, p.start, p.count, true)
                .await,
        )
    }
    #[tool(
        description = "Delete columns at a one-based worksheet column index; shifts following cells and metadata left."
    )]
    async fn delete_excel_columns(
        &self,
        Parameters(p): Parameters<EditExcelDimensionParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .edit_excel_columns(&p.workbook_id, &p.sheet_name, p.start, p.count, false)
                .await,
        )
    }
    #[tool(description = "Set a worksheet row height in points (0 to 409).")]
    async fn set_row_height(
        &self,
        Parameters(p): Parameters<SetRowHeightParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_row_height(&p.workbook_id, &p.sheet_name, p.row, p.height)
                .await,
        )
    }
    #[tool(description = "Set a worksheet column width in Excel character units (0 to 255).")]
    async fn set_column_width(
        &self,
        Parameters(p): Parameters<SetColumnWidthParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_column_width(&p.workbook_id, &p.sheet_name, p.column, p.width)
                .await,
        )
    }
    #[tool(description = "Hide or show a one-based worksheet row.")]
    async fn set_row_visibility(
        &self,
        Parameters(p): Parameters<SetRowVisibilityParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_row_visibility(&p.workbook_id, &p.sheet_name, p.row, p.hidden)
                .await,
        )
    }
    #[tool(description = "Hide or show a one-based worksheet column.")]
    async fn set_column_visibility(
        &self,
        Parameters(p): Parameters<SetColumnVisibilityParams>,
    ) -> Json<serde_json::Value> {
        cell_tool_response(
            self.workbooks
                .set_column_visibility(&p.workbook_id, &p.sheet_name, p.column, p.hidden)
                .await,
        )
    }
}

fn cell_tool_response(result: Result<serde_json::Value, String>) -> Json<serde_json::Value> {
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
